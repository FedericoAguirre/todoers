//! CDC decorator at the `TodoRepository` boundary (018-03/018-04).
//!
//! `ChangeLogRepository` wraps the Redis repository the same way
//! `CachedTodoRepository` does (015-06). Production stack order in `main.rs`:
//! `CachedTodoRepository` -> `ChangeLogRepository` -> `RedisTodoRepository`.
//! A failed CDC write returns `Err` before the cache wrapper invalidates, so
//! the reports cache only observes successful, recorded writes.
//!
//! Op classification is a before/after state diff: no prior TODO -> `created`;
//! `is_done` false -> true -> `completed`; true -> false -> `reopened`; any
//! other state change (including a `time_minutes`-only edit) -> `updated`;
//! removal -> `deleted`. A save whose after-state equals the before-state
//! emits no event, so autosave no-ops and re-saving the same minutes do not
//! flood `todo:changes`.
//!
//! The read-before-write is a deliberate one-extra-read trade for full
//! after-state events. todoers is single-user and single-process, so there is
//! no concurrent writer racing this read; do not turn it into a transaction
//! script. Bulk paths read the day once per date (never per TODO) and commit
//! one atomic unit per 256-TODO chunk, preserving 015-05's round-trip budget.
//!
//! `time_minutes` (feature 017) is validated here and in `ChangeEvent`: only a
//! whole integer `0..=10080` is accepted. Invalid values abort before any data
//! or event write; nothing is clamped or defaulted. Clone/import zero minutes
//! in their services, so their events carry `0`; a minutes-only edit emits an
//! `updated` event with the new value.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;

use super::change_event::{ChangeEvent, ChangeOp, ChangeSource, parse_strict_minutes};
use super::change_log::{ChangeLogWriter, DataMutation};
use super::error::RepositoryError;
use super::traits::TodoRepository;
use crate::models::todo::{MAX_TIME_MINUTES, Todo};

/// Marker guarding the one-time baseline migration (018-04).
pub const BASELINE_MARKER: &str = "todo:changes:baseline";
/// Matches the Redis repository's pipelined write batch (015-05).
const CDC_BATCH: usize = 256;

pub struct ChangeLogRepository {
    inner: Arc<dyn TodoRepository>,
    writer: Arc<dyn ChangeLogWriter>,
}

impl ChangeLogRepository {
    pub fn new(inner: Arc<dyn TodoRepository>, writer: Arc<dyn ChangeLogWriter>) -> Self {
        Self { inner, writer }
    }

    fn validate_minutes(todo: &Todo) -> Result<(), String> {
        if todo.time_minutes > MAX_TIME_MINUTES {
            return Err(format!(
                "invalid time_minutes '{}'; expected 0..={MAX_TIME_MINUTES}",
                todo.time_minutes
            ));
        }
        Ok(())
    }

    /// Semantic state comparison used for no-op suppression. `version` is
    /// schema plumbing and does not make a write a user-visible change.
    fn same_state(before: &Todo, after: &Todo) -> bool {
        before.id == after.id
            && before.date == after.date
            && before.priority == after.priority
            && before.todo == after.todo
            && before.category == after.category
            && before.weekday == after.weekday
            && before.is_done == after.is_done
            && before.time_minutes == after.time_minutes
    }

    /// Op classification by state diff. `None` means the write changed
    /// nothing and must not emit an event.
    fn classify(before: Option<&Todo>, after: &Todo) -> Option<ChangeOp> {
        match before {
            None => Some(ChangeOp::Created),
            Some(previous) if Self::same_state(previous, after) => None,
            Some(previous) if !previous.is_done && after.is_done => Some(ChangeOp::Completed),
            Some(previous) if previous.is_done && !after.is_done => Some(ChangeOp::Reopened),
            Some(_) => Some(ChangeOp::Updated),
        }
    }

    fn event_for(
        ts: i64,
        op: ChangeOp,
        after: &Todo,
        source: ChangeSource,
        cloned_from: Option<u64>,
    ) -> Result<ChangeEvent, String> {
        let todo_id = after
            .id
            .ok_or_else(|| "TODO has no stable id for its change event".to_string())?;
        ChangeEvent::new(
            ts,
            op,
            todo_id,
            &after.date,
            after.priority,
            &after.todo,
            &after.category,
            after.is_done,
            after.time_minutes,
            cloned_from,
            source,
        )
    }

    async fn ensure_id(&self, todo: &mut Todo) -> Result<(), String> {
        if todo.id.is_none() {
            let ids = self.inner.allocate_ids(1).await?;
            todo.id = ids.first().copied();
        }
        Ok(())
    }

    async fn save_many_with(
        &self,
        todos: &[Todo],
        source: ChangeSource,
        cloned_from: &[(u64, u64)],
    ) -> Result<(), String> {
        if todos.is_empty() {
            return Ok(());
        }
        // Validate the whole batch before any id allocation or write.
        for todo in todos {
            Self::validate_minutes(todo)?;
        }

        // Read each distinct day once (never one read per TODO) so bulk
        // clone/import keep the existing round-trip discipline.
        let mut dates: Vec<String> = todos.iter().map(|todo| todo.date.clone()).collect();
        dates.sort();
        dates.dedup();
        let mut before_by_date: HashMap<String, HashMap<u32, Todo>> = HashMap::new();
        for date in &dates {
            let day = self
                .inner
                .list_for_date(date)
                .await
                .into_iter()
                .map(|todo| (todo.priority, todo))
                .collect();
            before_by_date.insert(date.clone(), day);
        }

        let mut afters: Vec<Todo> = Vec::with_capacity(todos.len());
        let mut missing_indices: Vec<usize> = Vec::new();
        for todo in todos {
            let mut after = todo.clone();
            after.version = 1;
            let before = before_by_date
                .get(&after.date)
                .and_then(|day| day.get(&after.priority));
            if let Some(previous) = before {
                if let Some(previous_id) = previous.id {
                    // An existing TODO never changes identity.
                    after.id = Some(previous_id);
                } else if after.id.is_none() {
                    after.id = previous.id;
                }
            }
            if after.id.is_none() {
                missing_indices.push(afters.len());
            }
            afters.push(after);
        }
        if !missing_indices.is_empty() {
            let ids = self.inner.allocate_ids(missing_indices.len()).await?;
            for (index, id) in missing_indices.into_iter().zip(ids) {
                afters[index].id = Some(id);
            }
        }

        let ts = Utc::now().timestamp_millis();
        let mut entries: Vec<(Todo, Option<ChangeEvent>)> = Vec::with_capacity(afters.len());
        for after in afters {
            let before = before_by_date
                .get(&after.date)
                .and_then(|day| day.get(&after.priority));
            let op = Self::classify(before, &after);
            let event = match op {
                Some(op) => {
                    let clone_source = if op == ChangeOp::Created && source == ChangeSource::Clone {
                        after.id.and_then(|new_id| {
                            cloned_from
                                .iter()
                                .find(|(created_id, _)| *created_id == new_id)
                                .map(|(_, source_id)| *source_id)
                        })
                    } else {
                        None
                    };
                    Some(Self::event_for(ts, op, &after, source, clone_source)?)
                }
                None => None,
            };
            entries.push((after, event));
        }

        for chunk in entries.chunks(CDC_BATCH) {
            let mutation = DataMutation {
                hsets: chunk
                    .iter()
                    .map(|(todo, _)| (todo.key(), todo.to_fields()))
                    .collect(),
                deletes: Vec::new(),
            };
            let events: Vec<ChangeEvent> = chunk
                .iter()
                .filter_map(|(_, event)| event.clone())
                .collect();
            self.writer.commit(mutation, events).await?;
        }
        Ok(())
    }

    async fn baseline_impl(&self) -> Result<(), String> {
        if self.writer.marker_exists(BASELINE_MARKER).await? {
            return Ok(());
        }
        let raw = self
            .inner
            .list_all_raw()
            .await
            .map_err(|error| error.to_string())?;

        // Validate every hash before writing anything: the baseline is the
        // first event in history and must never fabricate a missing duration.
        let mut pending: Vec<(String, Todo)> = Vec::with_capacity(raw.len());
        for (key, fields) in raw {
            let Some((date, priority)) = parse_todo_key(&key) else {
                continue;
            };
            let minutes_raw = fields
                .iter()
                .find(|(field, _)| field == "time_minutes")
                .map(|(_, value)| value.as_str())
                .ok_or_else(|| {
                    format!("{key}: missing time_minutes; the 017 minutes backfill must run first")
                })?;
            let minutes =
                parse_strict_minutes(minutes_raw).map_err(|error| format!("{key}: {error}"))?;
            let Some(mut todo) = Todo::from_fields(&date, priority, &fields) else {
                return Err(format!("{key}: cannot parse TODO hash"));
            };
            todo.time_minutes = minutes;
            todo.version = 1;
            pending.push((key, todo));
        }

        // One INCRBY block for the whole legacy backlog (018-01 discipline).
        let missing = pending.iter().filter(|(_, todo)| todo.id.is_none()).count();
        if missing > 0 {
            let ids = self.inner.allocate_ids(missing).await?;
            let mut ids = ids.into_iter();
            for (_, todo) in &mut pending {
                if todo.id.is_none() {
                    todo.id = ids.next();
                }
            }
        }

        let ts = Utc::now().timestamp_millis();
        for chunk in pending.chunks(CDC_BATCH) {
            let mut hsets = Vec::with_capacity(chunk.len());
            let mut events = Vec::with_capacity(chunk.len());
            for (key, todo) in chunk {
                hsets.push((key.clone(), todo.to_fields()));
                // Baseline copies the TODO's current state unchanged,
                // including its recorded time_minutes, and is never a
                // creation timestamp.
                events.push(Self::event_for(
                    ts,
                    ChangeOp::Baseline,
                    todo,
                    ChangeSource::App,
                    None,
                )?);
            }
            self.writer
                .commit(
                    DataMutation {
                        hsets,
                        deletes: Vec::new(),
                    },
                    events,
                )
                .await?;
        }

        // Marker last: a crash before this point safely re-runs the migration.
        self.writer.set_marker(BASELINE_MARKER, "1").await
    }
}

fn parse_todo_key(key: &str) -> Option<(String, u32)> {
    let mut parts = key.split(':');
    if parts.next()? != "todo" {
        return None;
    }
    let compact = parts.next()?;
    if parts.next()? != "priority" {
        return None;
    }
    let priority: u32 = parts.next()?.parse().ok()?;
    if compact.len() != 8 || !compact.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let date = format!("{}-{}-{}", &compact[0..4], &compact[4..6], &compact[6..8]);
    Some((date, priority))
}

#[async_trait]
impl TodoRepository for ChangeLogRepository {
    async fn get(&self, date: &str, priority: u32) -> Option<Todo> {
        self.inner.get(date, priority).await
    }

    async fn list_for_date(&self, date: &str) -> Vec<Todo> {
        self.inner.list_for_date(date).await
    }

    async fn save(&self, todo: &Todo) -> Result<(), String> {
        let mut after = todo.clone();
        Self::validate_minutes(&after)?;
        after.version = 1;
        let before = self.inner.get(&after.date, after.priority).await;
        if let Some(previous) = &before
            && let Some(previous_id) = previous.id
        {
            after.id = Some(previous_id);
        }
        self.ensure_id(&mut after).await?;
        let ts = Utc::now().timestamp_millis();
        let event = match Self::classify(before.as_ref(), &after) {
            Some(op) => Some(Self::event_for(ts, op, &after, ChangeSource::App, None)?),
            None => None,
        };
        let mutation = DataMutation {
            hsets: vec![(after.key(), after.to_fields())],
            deletes: Vec::new(),
        };
        self.writer
            .commit(mutation, event.into_iter().collect())
            .await
    }

    async fn save_many(&self, todos: &[Todo]) -> Result<(), String> {
        self.save_many_with(todos, ChangeSource::App, &[]).await
    }

    async fn save_many_tagged(
        &self,
        todos: &[Todo],
        source: ChangeSource,
        cloned_from: &[(u64, u64)],
    ) -> Result<(), String> {
        self.save_many_with(todos, source, cloned_from).await
    }

    async fn delete_for_date(&self, date: &str) -> Result<(), String> {
        let mut todos = self.inner.list_for_date(date).await;
        let missing = todos.iter().filter(|todo| todo.id.is_none()).count();
        if missing > 0 {
            let ids = self.inner.allocate_ids(missing).await?;
            let mut ids = ids.into_iter();
            for todo in &mut todos {
                if todo.id.is_none() {
                    todo.id = ids.next();
                }
            }
        }
        let ts = Utc::now().timestamp_millis();
        let mut events = Vec::with_capacity(todos.len());
        for todo in &todos {
            Self::validate_minutes(todo)?;
            // Deleted carries the last known state; the day counter key
            // (`todo:YYYYMMDD:next`) is not a TODO and emits nothing.
            events.push(Self::event_for(
                ts,
                ChangeOp::Deleted,
                todo,
                ChangeSource::App,
                None,
            )?);
        }
        let mut deletes: Vec<String> = todos.iter().map(Todo::key).collect();
        deletes.push(format!("todo:{}:next", date.replace('-', "")));
        self.writer
            .commit(
                DataMutation {
                    hsets: Vec::new(),
                    deletes,
                },
                events,
            )
            .await
    }

    async fn set_done(&self, date: &str, priority: u32, done: bool) -> Result<(), String> {
        let Some(before) = self.inner.get(date, priority).await else {
            return Err("TODO not found".to_string());
        };
        // Toggling to the state it already has emits no event.
        if before.is_done == done {
            return Ok(());
        }
        let mut after = before.clone();
        after.is_done = done;
        after.version = 1;
        self.ensure_id(&mut after).await?;
        let op = if done {
            ChangeOp::Completed
        } else {
            ChangeOp::Reopened
        };
        let ts = Utc::now().timestamp_millis();
        let event = Self::event_for(ts, op, &after, ChangeSource::App, None)?;
        self.writer
            .commit(
                DataMutation {
                    hsets: vec![(after.key(), after.to_fields())],
                    deletes: Vec::new(),
                },
                vec![event],
            )
            .await
    }

    async fn allocate_added_priority(&self, date: &str) -> u32 {
        self.inner.allocate_added_priority(date).await
    }

    async fn has_recorded(&self, date: &str) -> bool {
        self.inner.has_recorded(date).await
    }

    async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError> {
        self.inner.list_all().await
    }

    async fn allocate_ids(&self, count: usize) -> Result<Vec<u64>, String> {
        self.inner.allocate_ids(count).await
    }

    async fn backfill_minutes(&self) -> Result<(), String> {
        self.inner.backfill_minutes().await
    }

    async fn backfill_baseline(&self) -> Result<(), String> {
        self.baseline_impl().await
    }

    async fn list_changes(&self) -> Result<Vec<ChangeEvent>, RepositoryError> {
        self.writer.read_all().await
    }

    async fn list_all_raw(&self) -> Result<Vec<(String, Vec<(String, String)>)>, RepositoryError> {
        self.inner.list_all_raw().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::change_log::MemoryChangeLog;
    use crate::data::memory_repository::MemoryCategoryRepository;
    use crate::data::memory_repository::MemoryTodoRepository;
    use crate::services::import_service::{ImportFile, import_files};
    use crate::services::todo_service::clone_day;

    fn setup() -> (
        Arc<MemoryTodoRepository>,
        Arc<MemoryChangeLog>,
        ChangeLogRepository,
    ) {
        let memory = Arc::new(MemoryTodoRepository::default());
        let log = Arc::new(MemoryChangeLog::new(memory.clone()));
        let repository = ChangeLogRepository::new(memory.clone(), log.clone());
        (memory, log, repository)
    }

    fn todo(date: &str, description: &str, priority: u32, done: bool, category: &str) -> Todo {
        Todo::new(date, description, priority, done, category).unwrap()
    }

    #[tokio::test]
    async fn classifies_create_update_minutes_toggle_and_delete_events() {
        let (memory, log, repository) = setup();
        let created = todo("2026-12-16", "Task", 1, false, "Work");
        repository.save(&created).await.unwrap();

        let stored = memory.get("2026-12-16", 1).await.unwrap();
        let stable_id = stored.id.expect("id allocated on create");
        assert_eq!(stored.version, 1);
        assert_eq!(log.events().len(), 1);
        assert_eq!(log.events()[0].op, ChangeOp::Created);
        assert_eq!(log.events()[0].source, ChangeSource::App);
        assert_eq!(log.events()[0].todo_id, stable_id);
        assert_eq!(log.events()[0].time_minutes, 0);

        // Description edit preserves id and emits updated.
        let mut edited = stored.clone();
        edited.todo = "Task renamed".to_string();
        repository.save(&edited).await.unwrap();
        assert_eq!(
            memory.get("2026-12-16", 1).await.unwrap().id,
            Some(stable_id)
        );
        let last = log.events().last().unwrap().clone();
        assert_eq!(last.op, ChangeOp::Updated);
        assert_eq!(last.todo, "Task renamed");

        // Minutes-only edit emits updated with the new value.
        let mut timed = stored.clone();
        timed.todo = "Task renamed".to_string();
        timed.time_minutes = 45;
        repository.save(&timed).await.unwrap();
        let last = log.events().last().unwrap().clone();
        assert_eq!(last.op, ChangeOp::Updated);
        assert_eq!(last.time_minutes, 45);
        assert_eq!(memory.get("2026-12-16", 1).await.unwrap().time_minutes, 45);

        // Toggle done -> completed, untoggle -> reopened.
        repository.set_done("2026-12-16", 1, true).await.unwrap();
        let last = log.events().last().unwrap().clone();
        assert_eq!(last.op, ChangeOp::Completed);
        assert_eq!(last.time_minutes, 45);
        assert!(last.is_done);

        repository.set_done("2026-12-16", 1, false).await.unwrap();
        let last = log.events().last().unwrap().clone();
        assert_eq!(last.op, ChangeOp::Reopened);
        assert_eq!(last.time_minutes, 45);

        let before_count = log.events().len();
        // Redundant toggle and identical save emit no event.
        repository.set_done("2026-12-16", 1, false).await.unwrap();
        let current = memory.get("2026-12-16", 1).await.unwrap();
        repository.save(&current).await.unwrap();
        repository.save(&current).await.unwrap();
        assert_eq!(log.events().len(), before_count);

        // Delete day emits one deleted event with the last known state.
        repository.delete_for_date("2026-12-16").await.unwrap();
        let deleted = log.events().last().unwrap().clone();
        assert_eq!(deleted.op, ChangeOp::Deleted);
        assert_eq!(deleted.todo_id, stable_id);
        assert_eq!(deleted.todo, "Task renamed");
        assert_eq!(deleted.time_minutes, 45);
        assert!(memory.list_for_date("2026-12-16").await.is_empty());
    }

    #[tokio::test]
    async fn no_op_minutes_save_emits_nothing_and_invalid_minutes_abort() {
        let (memory, log, repository) = setup();
        let mut initial = todo("2026-12-16", "Task", 1, false, "");
        initial.time_minutes = 30;
        repository.save(&initial).await.unwrap();
        let count = log.events().len();

        let stored = memory.get("2026-12-16", 1).await.unwrap();
        repository.save(&stored).await.unwrap();
        assert_eq!(log.events().len(), count);

        // Invalid over-cap minutes are rejected before data or event changes.
        let mut invalid = stored.clone();
        invalid.time_minutes = MAX_TIME_MINUTES + 1;
        invalid.todo = "Should not save".to_string();
        assert!(repository.save(&invalid).await.is_err());
        assert_eq!(memory.get("2026-12-16", 1).await.unwrap().todo, "Task");
        assert_eq!(memory.get("2026-12-16", 1).await.unwrap().time_minutes, 30);
        assert_eq!(log.events().len(), count);
    }

    #[tokio::test]
    async fn failed_atomic_unit_leaves_data_and_stream_untouched() {
        let (memory, log, repository) = setup();
        repository
            .save(&todo("2026-12-16", "First", 1, false, ""))
            .await
            .unwrap();
        let events_before = log.events();
        log.fail_next();
        let error = repository
            .save(&todo("2026-12-16", "Second", 2, false, ""))
            .await;
        assert!(error.is_err());
        assert!(memory.get("2026-12-16", 2).await.is_none());
        assert_eq!(log.events(), events_before);
    }

    #[tokio::test]
    async fn clone_and_import_events_carry_source_zero_minutes_and_cloned_from() {
        let (memory, log, repository) = setup();
        let mut source = todo("2026-11-26", "Source", 1, false, "Work");
        source.time_minutes = 45;
        memory.save(&source).await.unwrap();
        let source_id = memory.get("2026-11-26", 1).await.unwrap().id.unwrap();

        clone_day(&repository, "2026-11-26", "2026-12-01")
            .await
            .unwrap();
        let created = log.events().last().unwrap().clone();
        assert_eq!(created.op, ChangeOp::Created);
        assert_eq!(created.source, ChangeSource::Clone);
        assert_eq!(created.cloned_from, Some(source_id));
        assert_eq!(created.time_minutes, 0);
        assert_ne!(created.todo_id, source_id);
        assert_eq!(memory.get("2026-11-26", 1).await.unwrap().time_minutes, 45);
        assert_eq!(memory.get("2026-12-01", 1).await.unwrap().time_minutes, 0);

        // Import tags source=import and zeroes minutes.
        let count_before = log.events().len();
        let categories = MemoryCategoryRepository::default();
        let sample = "# TODOS 202507\n## 20250701 - Martes\n- [ ] 1. Imported | Work\n";
        import_files(
            &repository,
            &categories,
            &[ImportFile {
                name: "july.md".to_string(),
                content: sample.to_string(),
            }],
        )
        .await
        .unwrap();
        let imported = &log.events()[count_before..];
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].op, ChangeOp::Created);
        assert_eq!(imported[0].source, ChangeSource::Import);
        assert_eq!(imported[0].time_minutes, 0);
    }

    #[tokio::test]
    async fn import_overwrite_emits_deleted_then_created() {
        let (memory, log, repository) = setup();
        memory
            .save(&todo("2025-07-01", "Old", 1, false, "").with_minutes(45))
            .await
            .unwrap();
        let categories = MemoryCategoryRepository::default();
        let sample =
            "# TODOS 202507\n## 20250701 - Martes\n- [ ] 1. New | Work\n- [ ] 2. Second | Work\n";
        import_files(
            &repository,
            &categories,
            &[ImportFile {
                name: "july.md".to_string(),
                content: sample.to_string(),
            }],
        )
        .await
        .unwrap();
        let ops: Vec<ChangeOp> = log.events().iter().map(|event| event.op).collect();
        assert_eq!(
            ops,
            vec![ChangeOp::Deleted, ChangeOp::Created, ChangeOp::Created]
        );
        assert_eq!(log.events()[0].time_minutes, 45);
        assert!(
            log.events()[1..]
                .iter()
                .all(|event| event.time_minutes == 0)
        );
    }

    #[tokio::test]
    async fn bulk_save_allocates_a_contiguous_id_block_and_events_have_no_extra_time_fields() {
        let (memory, log, repository) = setup();
        let todos: Vec<Todo> = (1..=3)
            .map(|priority| {
                todo(
                    "2026-12-16",
                    &format!("Task {priority}"),
                    priority,
                    false,
                    "",
                )
            })
            .collect();
        repository.save_many(&todos).await.unwrap();
        let stored = memory.list_for_date("2026-12-16").await;
        let ids: Vec<u64> = stored.iter().map(|todo| todo.id.unwrap()).collect();
        assert_eq!(ids, vec![1, 2, 3]);
        assert_eq!(log.events().len(), 3);
        for event in log.events() {
            for forbidden in ["hours", "minutes", "duration", "elapsed", "active_time"] {
                assert!(
                    !event
                        .to_fields()
                        .iter()
                        .any(|(field, _)| field == forbidden),
                    "{forbidden}"
                );
            }
        }
    }

    #[tokio::test]
    async fn baseline_migrates_legacy_todos_once_and_is_strict_about_minutes() {
        let (memory, log, repository) = setup();
        // Seed legacy-shaped TODOs directly (no id/version, no events).
        memory.apply_mutation(&DataMutation {
            hsets: vec![
                (
                    "todo:20261126:priority:1".to_string(),
                    vec![
                        ("date".to_string(), "2026-11-26".to_string()),
                        ("todo".to_string(), "Legacy".to_string()),
                        ("priority".to_string(), "1".to_string()),
                        ("is_done".to_string(), "false".to_string()),
                        ("weekday".to_string(), "4".to_string()),
                        ("category".to_string(), "Work".to_string()),
                        ("time_minutes".to_string(), "45".to_string()),
                    ],
                ),
                (
                    "todo:20261127:priority:1".to_string(),
                    vec![
                        ("date".to_string(), "2026-11-27".to_string()),
                        ("todo".to_string(), "Legacy zero".to_string()),
                        ("priority".to_string(), "1".to_string()),
                        ("is_done".to_string(), "true".to_string()),
                        ("weekday".to_string(), "5".to_string()),
                        ("category".to_string(), "".to_string()),
                        ("time_minutes".to_string(), "0".to_string()),
                    ],
                ),
            ],
            deletes: Vec::new(),
        });
        assert_eq!(log.events().len(), 0);

        repository.backfill_baseline().await.unwrap();
        let events = log.events();
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|event| event.op == ChangeOp::Baseline));
        assert_eq!(
            events
                .iter()
                .map(|event| event.time_minutes)
                .collect::<Vec<_>>(),
            vec![45, 0]
        );
        let migrated = memory.list_for_date("2026-11-26").await;
        assert_eq!(migrated[0].id, Some(1));
        assert_eq!(migrated[0].version, 1);
        assert_eq!(migrated[0].time_minutes, 45);

        // Second run is a no-op while the marker exists.
        repository.backfill_baseline().await.unwrap();
        assert_eq!(log.events().len(), 2);
        assert_eq!(memory.list_for_date("2026-11-26").await[0].id, Some(1));

        // Deleting the marker re-runs safely: ids stay stable, duplicates are
        // tolerated by the read model, and no data is lost.
        // (MemoryChangeLog keeps its own marker set; simulate crash by clearing
        // it through the writer is not exposed, so this path is covered by the
        // live Redis test and read-model dedupe tests.)
    }

    #[tokio::test]
    async fn baseline_fails_before_writing_when_minutes_would_be_missing() {
        let memory = Arc::new(MemoryTodoRepository::default());
        let log = Arc::new(MemoryChangeLog::new(memory.clone()));
        struct MissingMinutesRepo(Arc<MemoryTodoRepository>);
        #[async_trait]
        impl TodoRepository for MissingMinutesRepo {
            async fn get(&self, date: &str, priority: u32) -> Option<Todo> {
                self.0.get(date, priority).await
            }
            async fn list_for_date(&self, date: &str) -> Vec<Todo> {
                self.0.list_for_date(date).await
            }
            async fn save(&self, _todo: &Todo) -> Result<(), String> {
                Ok(())
            }
            async fn save_many(&self, _todos: &[Todo]) -> Result<(), String> {
                Ok(())
            }
            async fn delete_for_date(&self, _date: &str) -> Result<(), String> {
                Ok(())
            }
            async fn set_done(
                &self,
                _date: &str,
                _priority: u32,
                _done: bool,
            ) -> Result<(), String> {
                Ok(())
            }
            async fn allocate_added_priority(&self, _date: &str) -> u32 {
                1
            }
            async fn has_recorded(&self, _date: &str) -> bool {
                false
            }
            async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError> {
                self.0.list_all().await
            }
            async fn list_all_raw(
                &self,
            ) -> Result<Vec<(String, Vec<(String, String)>)>, RepositoryError> {
                Ok(vec![(
                    "todo:20261126:priority:1".to_string(),
                    vec![
                        ("date".to_string(), "2026-11-26".to_string()),
                        ("todo".to_string(), "Legacy".to_string()),
                        ("priority".to_string(), "1".to_string()),
                        ("is_done".to_string(), "false".to_string()),
                    ],
                )])
            }
        }
        let repository =
            ChangeLogRepository::new(Arc::new(MissingMinutesRepo(memory.clone())), log.clone());
        assert!(repository.backfill_baseline().await.is_err());
        assert!(log.events().is_empty());
        assert!(memory.list_all().await.unwrap().is_empty());
    }
}
