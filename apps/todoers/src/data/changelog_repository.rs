//! `ChangeLogRepository` decorator (018-03): turns CDC capture on.
//!
//! Wraps the Redis repository the same way `CachedTodoRepository` does
//! (015-06). Decorator order in `main.rs` is binding: `CachedTodoRepository`
//! wraps `ChangeLogRepository`, which wraps the Redis repository, so a
//! failed CDC write does not invalidate the reports cache (nothing changed)
//! and cache invalidation observes only successful, recorded writes.
//!
//! Each write reads the before-state, classifies the op by state diff, and
//! appends the event atomically with the data write (see `change_log` for
//! the atomicity contract). The read-before-write is a deliberate trade: one
//! extra read per write buys full after-state events and correct
//! classification. The app is single-user and single-process, so the
//! read/write race that would matter in a multi-writer system does not
//! exist here; do not "fix" it into a transaction script.
//!
//! `time_minutes` validation happens at this boundary (and in `ChangeEvent`
//! construction): a missing/invalid value aborts the write with no data
//! change, no event, and no cache invalidation. A minutes-only edit is an
//! `updated` event carrying the new value; re-saving the same minutes is a
//! no-op and emits nothing. Clone/import TODOs are constructed with
//! `time_minutes = 0` (017), so their `created` events carry `0`.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;

use super::change_event::{
    ChangeEvent, ChangeLogError, ChangeOp, ChangeSource, validate_time_minutes,
};
use super::change_log::{ChangeLogSink, execute_atomic, queue_event, run_redis_baseline};
use super::error::RepositoryError;
use super::traits::TodoRepository;
use crate::models::todo::Todo;

pub struct ChangeLogRepository {
    inner: Arc<dyn TodoRepository>,
    sink: ChangeLogSink,
}

/// A classified write unit: TODOs to store and events to append, already
/// validated. Empty writes + empty events means the write was a no-op.
struct Prepared {
    writes: Vec<Todo>,
    events: Vec<ChangeEvent>,
}

impl ChangeLogRepository {
    pub fn new(inner: Arc<dyn TodoRepository>, sink: ChangeLogSink) -> Self {
        Self { inner, sink }
    }

    fn now_ms() -> i64 {
        chrono::Utc::now().timestamp_millis()
    }

    /// Classify a batch of saves against current state.
    ///
    /// Before-states are read one `list_for_date` per distinct date, never
    /// one round trip per TODO (015-05 discipline). Ids for TODOs entering
    /// the store are allocated in one counter operation.
    async fn prepare(
        &self,
        todos: &[Todo],
        source: ChangeSource,
        cloned_from: &[Option<u64>],
    ) -> Result<Prepared, String> {
        // Defense in depth: the minutes handler already rejects invalid user
        // input, but no caller may bypass the guarantee. Validation precedes
        // any read or write, so a failure changes nothing.
        for todo in todos {
            validate_time_minutes(todo.time_minutes)?;
        }

        let mut dates: Vec<&str> = todos.iter().map(|todo| todo.date.as_str()).collect();
        dates.sort_unstable();
        dates.dedup();
        let mut before: HashMap<(String, u32), Todo> = HashMap::new();
        for date in dates {
            for existing in self.inner.list_for_date(date).await {
                before.insert((existing.date.clone(), existing.priority), existing);
            }
        }

        // First pass: resolve identity. An existing TODO keeps its id
        // whatever the caller passed; a TODO entering the store (or a legacy
        // TODO first touched before baseline) gets a fresh one.
        let mut afters: Vec<Todo> = todos.to_vec();
        let mut needs_id: Vec<usize> = Vec::new();
        for (index, after) in afters.iter_mut().enumerate() {
            after.version = 1;
            match before.get(&(after.date.clone(), after.priority)) {
                Some(existing) => match existing.id {
                    Some(id) => after.id = Some(id),
                    None => needs_id.push(index),
                },
                None => {
                    if after.id.is_none() {
                        needs_id.push(index);
                    }
                }
            }
        }
        let allocated = self.sink.allocate_ids(needs_id.len()).await?;
        for (index, id) in needs_id.into_iter().zip(allocated) {
            afters[index].id = Some(id);
        }

        // Second pass: classify by state diff. A save whose after-state
        // equals the before-state emits no event and writes nothing —
        // autosave keystrokes that change nothing must not flood history.
        let ts_ms = Self::now_ms();
        let mut prepared = Prepared {
            writes: Vec::new(),
            events: Vec::new(),
        };
        for (index, after) in afters.into_iter().enumerate() {
            let existing = before.get(&(after.date.clone(), after.priority));
            let Some(op) = classify(existing, &after) else {
                continue;
            };
            let cloned = if op == ChangeOp::Created && source == ChangeSource::Clone {
                cloned_from.get(index).copied().flatten()
            } else {
                None
            };
            prepared
                .events
                .push(ChangeEvent::from_todo(op, &after, ts_ms, source, cloned)?);
            prepared.writes.push(after);
        }
        Ok(prepared)
    }

    /// Commit a prepared unit. On Redis the data writes and events execute
    /// in one atomic `MULTI`/`EXEC`, bypassing the inner repository's
    /// non-atomic write methods (the inner repository still serves reads).
    /// On the memory sink the writes delegate first and events append only
    /// after they succeed, so a failed write records nothing.
    async fn commit(&self, prepared: Prepared) -> Result<(), String> {
        if prepared.writes.is_empty() && prepared.events.is_empty() {
            return Ok(());
        }
        match &self.sink {
            ChangeLogSink::Redis(connection) => {
                let mut pipe = redis::pipe();
                pipe.atomic();
                for todo in &prepared.writes {
                    pipe.cmd("HSET").arg(todo.key());
                    for (field, value) in todo.to_fields() {
                        pipe.arg(field).arg(value);
                    }
                }
                for event in &prepared.events {
                    queue_event(&mut pipe, event);
                }
                execute_atomic(connection, pipe).await
            }
            ChangeLogSink::Memory(_) => {
                self.inner.save_many(&prepared.writes).await?;
                self.sink.append_events(&prepared.events);
                Ok(())
            }
        }
    }
}

/// Op classification by state diff (feature index decision 6). A
/// `time_minutes`-only change is `updated`; an identical after-state —
/// including identical minutes — is a no-op (`None`).
fn classify(before: Option<&Todo>, after: &Todo) -> Option<ChangeOp> {
    let Some(before) = before else {
        return Some(ChangeOp::Created);
    };
    if same_state(before, after) {
        None
    } else if !before.is_done && after.is_done {
        Some(ChangeOp::Completed)
    } else if before.is_done && !after.is_done {
        Some(ChangeOp::Reopened)
    } else {
        Some(ChangeOp::Updated)
    }
}

fn same_state(before: &Todo, after: &Todo) -> bool {
    before.date == after.date
        && before.priority == after.priority
        && before.todo == after.todo
        && before.category == after.category
        && before.is_done == after.is_done
        && before.time_minutes == after.time_minutes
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
        let prepared = self
            .prepare(std::slice::from_ref(todo), ChangeSource::App, &[])
            .await?;
        self.commit(prepared).await
    }

    async fn save_many(&self, todos: &[Todo]) -> Result<(), String> {
        let prepared = self.prepare(todos, ChangeSource::App, &[]).await?;
        self.commit(prepared).await
    }

    async fn save_many_tagged(
        &self,
        todos: &[Todo],
        source: ChangeSource,
        cloned_from: &[Option<u64>],
    ) -> Result<(), String> {
        let prepared = self.prepare(todos, source, cloned_from).await?;
        self.commit(prepared).await
    }

    /// One `deleted` event per removed TODO, carrying its last known state
    /// (including `time_minutes`), in the same atomic unit as the deletions.
    /// The day counter key is not a TODO and emits nothing.
    async fn delete_for_date(&self, date: &str) -> Result<(), String> {
        let existing = self.inner.list_for_date(date).await;
        let mut removed: Vec<Todo> = existing;
        for todo in removed.iter_mut() {
            validate_time_minutes(todo.time_minutes)?;
            todo.version = 1;
        }
        // Legacy TODOs deleted before baseline still get recorded: allocate
        // ids so the deletion has an identity to attach to.
        let needs_id: Vec<usize> = removed
            .iter()
            .enumerate()
            .filter(|(_, todo)| todo.id.is_none())
            .map(|(index, _)| index)
            .collect();
        let allocated = self.sink.allocate_ids(needs_id.len()).await?;
        for (index, id) in needs_id.into_iter().zip(allocated) {
            removed[index].id = Some(id);
        }
        let ts_ms = Self::now_ms();
        let mut events = Vec::with_capacity(removed.len());
        for todo in &removed {
            events.push(ChangeEvent::from_todo(
                ChangeOp::Deleted,
                todo,
                ts_ms,
                ChangeSource::App,
                None,
            )?);
        }

        match &self.sink {
            ChangeLogSink::Redis(connection) => {
                let mut pipe = redis::pipe();
                pipe.atomic();
                pipe.cmd("DEL");
                for todo in &removed {
                    pipe.arg(todo.key());
                }
                // Reset the added-row counter so the overwritten day starts
                // clean, exactly as the undecorated delete does.
                pipe.arg(format!("todo:{}:next", date.replace('-', "")));
                for event in &events {
                    queue_event(&mut pipe, event);
                }
                execute_atomic(connection, pipe).await
            }
            ChangeLogSink::Memory(_) => {
                self.inner.delete_for_date(date).await?;
                self.sink.append_events(&events);
                Ok(())
            }
        }
    }

    async fn set_done(&self, date: &str, priority: u32, done: bool) -> Result<(), String> {
        // Read first so the event carries full after-state and classification
        // sees the transition. Toggling to the current state is a no-op.
        let Some(mut after) = self.inner.get(date, priority).await else {
            // No stored TODO: preserve the inner repository's existing
            // behaviour and error contract; there is no state to record.
            return self.inner.set_done(date, priority, done).await;
        };
        after.is_done = done;
        let prepared = self.prepare(&[after], ChangeSource::App, &[]).await?;
        self.commit(prepared).await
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

    async fn backfill_minutes(&self) -> Result<(), String> {
        self.inner.backfill_minutes().await
    }

    async fn list_changes(&self) -> Result<Vec<ChangeEvent>, ChangeLogError> {
        self.sink.list_changes().await
    }

    /// Baseline (018-04). Redis runs the raw-hash migration in
    /// `change_log`; the memory sink mirrors it over the inner repository.
    /// Either way every TODO present gets exactly one `baseline` event
    /// carrying its recorded `time_minutes`, and a second run does nothing.
    async fn cdc_baseline(&self) -> Result<(), String> {
        match &self.sink {
            ChangeLogSink::Redis(connection) => {
                run_redis_baseline(connection, Self::now_ms()).await
            }
            ChangeLogSink::Memory(_) => {
                if self.sink.memory_baseline_done() {
                    return Ok(());
                }
                let mut todos = self
                    .inner
                    .list_all()
                    .await
                    .map_err(|error| error.to_string())?;
                for todo in &todos {
                    validate_time_minutes(todo.time_minutes).map_err(|error| {
                        format!(
                            "CDC baseline aborted, {} has no valid time_minutes: {error}",
                            todo.key()
                        )
                    })?;
                }
                let needs_id: Vec<usize> = todos
                    .iter()
                    .enumerate()
                    .filter(|(_, todo)| todo.id.is_none())
                    .map(|(index, _)| index)
                    .collect();
                let allocated = self.sink.allocate_ids(needs_id.len()).await?;
                for (index, id) in needs_id.into_iter().zip(allocated) {
                    todos[index].id = Some(id);
                }
                for todo in todos.iter_mut() {
                    todo.version = 1;
                }
                let ts_ms = Self::now_ms();
                let mut events = Vec::with_capacity(todos.len());
                for todo in &todos {
                    events.push(ChangeEvent::from_todo(
                        ChangeOp::Baseline,
                        todo,
                        ts_ms,
                        ChangeSource::App,
                        None,
                    )?);
                }
                self.inner.save_many(&todos).await?;
                self.sink.append_events(&events);
                self.sink.mark_memory_baseline_done();
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::change_log::MemoryChangeLog;
    use crate::data::memory_repository::MemoryTodoRepository;
    use crate::models::todo::MAX_TIME_MINUTES;

    fn stack() -> (MemoryTodoRepository, MemoryChangeLog, ChangeLogRepository) {
        let inner = MemoryTodoRepository::default();
        let log = MemoryChangeLog::default();
        let repository =
            ChangeLogRepository::new(Arc::new(inner.clone()), ChangeLogSink::Memory(log.clone()));
        (inner, log, repository)
    }

    fn todo(priority: u32, description: &str) -> Todo {
        Todo::new("2026-12-16", description, priority, false, "Work").unwrap()
    }

    #[tokio::test]
    async fn lifecycle_classifies_every_op() {
        let (_inner, log, repository) = stack();
        repository.save(&todo(1, "Task")).await.unwrap();

        let mut edited = repository.list_for_date("2026-12-16").await.remove(0);
        edited.todo = "Task edited".to_string();
        repository.save(&edited).await.unwrap();

        repository.set_done("2026-12-16", 1, true).await.unwrap();
        repository.set_done("2026-12-16", 1, false).await.unwrap();
        repository.delete_for_date("2026-12-16").await.unwrap();

        let ops: Vec<ChangeOp> = log.events().iter().map(|event| event.op).collect();
        assert_eq!(
            ops,
            vec![
                ChangeOp::Created,
                ChangeOp::Updated,
                ChangeOp::Completed,
                ChangeOp::Reopened,
                ChangeOp::Deleted,
            ]
        );
        // One stable id across the whole life.
        let id = log.events()[0].todo_id;
        assert!(log.events().iter().all(|event| event.todo_id == id));
        assert!(repository.list_for_date("2026-12-16").await.is_empty());
    }

    #[tokio::test]
    async fn minutes_only_edit_is_updated_and_same_minutes_is_noop() {
        let (_inner, log, repository) = stack();
        repository.save(&todo(1, "Task")).await.unwrap();

        let mut timed = repository.list_for_date("2026-12-16").await.remove(0);
        timed.time_minutes = 45;
        repository.save(&timed).await.unwrap();
        // Re-saving the identical state (same minutes) emits nothing.
        repository.save(&timed).await.unwrap();
        // Redundant toggle emits nothing either.
        repository.set_done("2026-12-16", 1, false).await.unwrap();

        let events = log.events();
        assert_eq!(events.len(), 2);
        assert_eq!(events[1].op, ChangeOp::Updated);
        assert_eq!(events[1].time_minutes, 45);
    }

    #[tokio::test]
    async fn invalid_minutes_aborts_write_and_event() {
        let (inner, log, repository) = stack();
        let mut bad = todo(1, "Task");
        bad.time_minutes = MAX_TIME_MINUTES + 1;
        assert!(repository.save(&bad).await.is_err());
        assert!(inner.list_all().await.unwrap().is_empty());
        assert!(log.events().is_empty());
    }

    #[tokio::test]
    async fn clone_and_import_events_carry_zero_minutes_and_tagging() {
        let (_inner, log, repository) = stack();
        repository.save(&todo(1, "Source")).await.unwrap();
        let source_id = log.events()[0].todo_id;

        // Clone copies are constructed fresh: new slot, minutes 0 (017).
        let copy = Todo::new("2026-12-17", "Source", 1, false, "Work").unwrap();
        repository
            .save_many_tagged(&[copy], ChangeSource::Clone, &[Some(source_id)])
            .await
            .unwrap();
        let imported = Todo::new("2026-12-18", "Imported", 1, true, "").unwrap();
        repository
            .save_many_tagged(&[imported], ChangeSource::Import, &[None])
            .await
            .unwrap();

        let events = log.events();
        assert_eq!(events[1].op, ChangeOp::Created);
        assert_eq!(events[1].source, ChangeSource::Clone);
        assert_eq!(events[1].cloned_from, Some(source_id));
        assert_eq!(events[1].time_minutes, 0);
        assert_ne!(events[1].todo_id, source_id);
        assert_eq!(events[2].source, ChangeSource::Import);
        assert_eq!(events[2].time_minutes, 0);
    }

    #[tokio::test]
    async fn delete_day_fans_out_one_event_per_todo() {
        let (_inner, log, repository) = stack();
        repository
            .save_many(&[todo(1, "One"), todo(2, "Two")])
            .await
            .unwrap();
        repository.delete_for_date("2026-12-16").await.unwrap();
        let deleted = log
            .events()
            .iter()
            .filter(|event| event.op == ChangeOp::Deleted)
            .count();
        assert_eq!(deleted, 2);
    }

    #[tokio::test]
    async fn baseline_assigns_ids_and_runs_once() {
        let (inner, log, repository) = stack();
        // Seed legacy TODOs directly, bypassing capture and allocation.
        inner.insert_legacy(todo(1, "Legacy").with_minutes(45));
        inner.insert_legacy(todo(2, "Also legacy"));

        repository.cdc_baseline().await.unwrap();
        let events = log.events();
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|event| event.op == ChangeOp::Baseline));
        assert_eq!(events[0].time_minutes, 45);
        assert_eq!(events[1].time_minutes, 0);
        let stored = inner.list_for_date("2026-12-16").await;
        assert!(
            stored
                .iter()
                .all(|todo| todo.id.is_some() && todo.version == 1)
        );

        repository.cdc_baseline().await.unwrap();
        assert_eq!(log.events().len(), 2);
    }

    #[tokio::test]
    async fn no_event_contains_a_duplicate_time_field() {
        let (_inner, log, repository) = stack();
        repository
            .save(&todo(1, "Task").with_minutes(45))
            .await
            .unwrap();
        for event in log.events() {
            for (field, _) in event.to_fields() {
                assert!(
                    !matches!(
                        field.as_str(),
                        "hours" | "minutes" | "duration" | "elapsed" | "active_time"
                    ),
                    "duplicate time field {field}"
                );
            }
        }
    }
}
