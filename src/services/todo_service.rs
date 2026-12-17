use chrono::NaiveDate;

use crate::data::change_event::ChangeSource;
use crate::data::traits::TodoRepository;
use crate::models::todo::Todo;

/// Server-side progress counts for one day's TODOs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub total: usize,
    pub completed: usize,
    pub pending: usize,
}

impl Progress {
    /// Count only recorded TODOs; empty placeholder rows are not tasks.
    pub fn from_todos(todos: &[Todo]) -> Self {
        let recorded: Vec<&Todo> = todos.iter().filter(|todo| todo.has_description()).collect();
        let total = recorded.len();
        let completed = recorded.iter().filter(|todo| todo.is_done).count();
        Self {
            total,
            completed,
            pending: total - completed,
        }
    }

    /// Whole-number completion percentage. A day with no TODOs is 0%.
    ///
    /// The value is floored so the ring only reads 100% once every TODO is done.
    pub fn percent(&self) -> u32 {
        (self.completed * 100).checked_div(self.total).unwrap_or(0) as u32
    }
}

/// Result of cloning one day's TODOs onto another day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloneOutcome {
    pub cloned: usize,
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloneError {
    InvalidDate,
    NothingToClone,
    Storage(String),
}

/// Copy every recorded TODO from `source` onto `target`.
///
/// Copies keep the description and category, receive the target date's weekday,
/// and are always stored as not done. Source priorities are preserved when the
/// target day is empty; otherwise the copies continue after the target day's
/// highest existing priority so no stored TODO is overwritten.
pub async fn clone_day(
    repository: &dyn TodoRepository,
    source: &str,
    target: &str,
) -> Result<CloneOutcome, CloneError> {
    if !valid_date(source) || !valid_date(target) {
        return Err(CloneError::InvalidDate);
    }

    let source_todos: Vec<Todo> = repository
        .list_for_date(source)
        .await
        .into_iter()
        .filter(Todo::has_description)
        .collect();
    if source_todos.is_empty() {
        return Err(CloneError::NothingToClone);
    }

    let target_todos = repository.list_for_date(target).await;
    let target_has_todos = !target_todos.is_empty();
    let mut highest_target_priority = target_todos
        .iter()
        .map(|todo| todo.priority)
        .max()
        .unwrap_or(0);

    // Allocate the whole block of new ids up front (one INCRBY) so the CDC
    // layer can record `cloned_from` pairs while keeping the source ids intact.
    let new_ids = repository
        .allocate_ids(source_todos.len())
        .await
        .map_err(CloneError::Storage)?;
    let mut copies = Vec::with_capacity(source_todos.len());
    let mut cloned_from: Vec<(u64, u64)> = Vec::new();
    for (source_todo, new_id) in source_todos.into_iter().zip(new_ids) {
        let priority = if target_has_todos {
            highest_target_priority += 1;
            highest_target_priority
        } else {
            source_todo.priority
        };
        let mut copy = Todo::new(
            target,
            &source_todo.todo,
            priority,
            false,
            &source_todo.category,
        )
        .map_err(|_| CloneError::InvalidDate)?;
        copy.id = Some(new_id);
        if let Some(source_id) = source_todo.id {
            cloned_from.push((new_id, source_id));
        }
        copies.push(copy);
    }
    // One bulk write for the whole clone (015-05); tagged so CDC knows the
    // source is `clone` and which new id came from which source id. A storage
    // failure aborts the operation exactly as the one-by-one path did.
    repository
        .save_many_tagged(&copies, ChangeSource::Clone, &cloned_from)
        .await
        .map_err(CloneError::Storage)?;

    Ok(CloneOutcome {
        cloned: copies.len(),
        target: target.to_string(),
    })
}

fn valid_date(date: &str) -> bool {
    NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::data::error::RepositoryError;
    use crate::data::memory_repository::MemoryTodoRepository;

    async fn seed(repository: &MemoryTodoRepository, todo: Todo) {
        repository.save(&todo).await.unwrap();
    }

    /// Counts bulk vs single writes so tests can prove clone uses one
    /// `save_many` call for the whole operation (015-05).
    #[derive(Clone, Default)]
    struct CountingTodoRepository {
        inner: MemoryTodoRepository,
        save_calls: Arc<AtomicUsize>,
        save_many_calls: Arc<AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl TodoRepository for CountingTodoRepository {
        async fn get(&self, date: &str, priority: u32) -> Option<Todo> {
            self.inner.get(date, priority).await
        }

        async fn list_for_date(&self, date: &str) -> Vec<Todo> {
            self.inner.list_for_date(date).await
        }

        async fn save(&self, todo: &Todo) -> Result<(), String> {
            self.save_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.save(todo).await
        }

        async fn save_many(&self, todos: &[Todo]) -> Result<(), String> {
            self.save_many_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.save_many(todos).await
        }

        async fn delete_for_date(&self, date: &str) -> Result<(), String> {
            self.inner.delete_for_date(date).await
        }

        async fn set_done(&self, date: &str, priority: u32, done: bool) -> Result<(), String> {
            self.inner.set_done(date, priority, done).await
        }

        async fn allocate_added_priority(&self, date: &str) -> u32 {
            self.inner.allocate_added_priority(date).await
        }

        async fn allocate_ids(&self, count: usize) -> Result<Vec<u64>, String> {
            self.inner.allocate_ids(count).await
        }

        async fn has_recorded(&self, date: &str) -> bool {
            self.inner.has_recorded(date).await
        }

        async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError> {
            self.inner.list_all().await
        }
    }

    /// 015-05: cloning a full 6-TODO day issues a single bulk write.
    #[tokio::test]
    async fn clone_writes_all_copies_in_one_bulk_call() {
        let counting = CountingTodoRepository::default();
        for priority in 1..=6 {
            seed(
                &counting.inner,
                Todo::new(
                    "2026-11-26",
                    &format!("Task {priority}"),
                    priority,
                    true,
                    "Work",
                )
                .unwrap(),
            )
            .await;
        }

        let outcome = clone_day(&counting, "2026-11-26", "2026-12-01")
            .await
            .unwrap();

        assert_eq!(outcome.cloned, 6);
        assert_eq!(counting.save_many_calls.load(Ordering::SeqCst), 1);
        assert_eq!(counting.save_calls.load(Ordering::SeqCst), 0);
        let target = counting.inner.list_for_date("2026-12-01").await;
        assert_eq!(target.len(), 6);
        assert!(target.iter().all(|todo| !todo.is_done));
        assert_eq!(
            target.iter().map(|todo| todo.priority).collect::<Vec<_>>(),
            vec![1, 2, 3, 4, 5, 6]
        );
    }

    #[test]
    fn counts_only_recorded_todos() {
        let todos = vec![
            Todo::new("2026-11-26", "Buy supplies", 1, true, "").unwrap(),
            Todo::new("2026-11-26", "Clean desk", 2, false, "").unwrap(),
            Todo::new("2026-11-26", "", 3, true, "").unwrap(),
            Todo::new("2026-11-26", "   ", 4, false, "").unwrap(),
        ];

        let progress = Progress::from_todos(&todos);
        assert_eq!(
            progress,
            Progress {
                total: 2,
                completed: 1,
                pending: 1,
            }
        );
        assert_eq!(progress.percent(), 50);
    }

    #[test]
    fn a_day_with_only_empty_descriptions_reports_zero_progress() {
        let todos = vec![
            Todo::new("2026-11-26", "", 1, false, "").unwrap(),
            Todo::new("2026-11-26", "   ", 2, true, "").unwrap(),
        ];

        let progress = Progress::from_todos(&todos);
        assert_eq!(
            progress,
            Progress {
                total: 0,
                completed: 0,
                pending: 0,
            }
        );
        assert_eq!(progress.percent(), 0);
    }

    #[test]
    fn empty_day_reports_zero_progress() {
        let progress = Progress::from_todos(&[]);
        assert_eq!(
            progress,
            Progress {
                total: 0,
                completed: 0,
                pending: 0,
            }
        );
        assert_eq!(progress.percent(), 0);
    }

    #[test]
    fn percentage_is_whole_and_reaches_one_hundred_only_when_all_done() {
        let partial = Progress {
            total: 3,
            completed: 2,
            pending: 1,
        };
        assert_eq!(partial.percent(), 66);

        let done = Progress {
            total: 3,
            completed: 3,
            pending: 0,
        };
        assert_eq!(done.percent(), 100);
    }

    #[tokio::test]
    async fn preserves_priorities_and_resets_done_on_an_empty_target() {
        let repository = MemoryTodoRepository::default();
        seed(
            &repository,
            Todo::new("2026-11-26", "First", 1, true, "Shopping").unwrap(),
        )
        .await;
        seed(
            &repository,
            Todo::new("2026-11-26", "Third", 3, true, "Work").unwrap(),
        )
        .await;

        let outcome = clone_day(&repository, "2026-11-26", "2026-12-01")
            .await
            .unwrap();
        assert_eq!(
            outcome,
            CloneOutcome {
                cloned: 2,
                target: "2026-12-01".to_string()
            }
        );

        let target = repository.list_for_date("2026-12-01").await;
        assert_eq!(target.len(), 2);
        assert_eq!(target[0].priority, 1);
        assert_eq!(target[0].todo, "First");
        assert_eq!(target[0].category, "Shopping");
        assert!(!target[0].is_done);
        assert_eq!(target[0].weekday, 2);
        assert_eq!(target[1].priority, 3);
        assert_eq!(target[1].todo, "Third");
        assert!(!target[1].is_done);
    }

    #[tokio::test]
    async fn appends_after_the_highest_target_priority_without_overwriting() {
        let repository = MemoryTodoRepository::default();
        seed(
            &repository,
            Todo::new("2026-11-26", "Source one", 1, true, "Home").unwrap(),
        )
        .await;
        seed(
            &repository,
            Todo::new("2026-11-26", "Source two", 2, false, "").unwrap(),
        )
        .await;
        seed(
            &repository,
            Todo::new("2026-11-27", "Existing", 2, true, "Work").unwrap(),
        )
        .await;

        let outcome = clone_day(&repository, "2026-11-26", "2026-11-27")
            .await
            .unwrap();
        assert_eq!(outcome.cloned, 2);

        let target = repository.list_for_date("2026-11-27").await;
        assert_eq!(target.len(), 3);
        assert_eq!(target[0].priority, 2);
        assert_eq!(target[0].todo, "Existing");
        assert!(target[0].is_done);
        assert_eq!(target[1].priority, 3);
        assert_eq!(target[1].todo, "Source one");
        assert!(!target[1].is_done);
        assert_eq!(target[2].priority, 4);
        assert_eq!(target[2].todo, "Source two");

        let source = repository.list_for_date("2026-11-26").await;
        assert_eq!(source.len(), 2);
        assert!(source[0].is_done);
        assert_eq!(source[0].todo, "Source one");
    }

    #[tokio::test]
    async fn refuses_a_day_with_nothing_to_clone() {
        let repository = MemoryTodoRepository::default();
        assert_eq!(
            clone_day(&repository, "2026-11-26", "2026-11-27").await,
            Err(CloneError::NothingToClone)
        );
        assert!(repository.list_for_date("2026-11-27").await.is_empty());
    }

    /// 017-01: a cloned TODO starts at zero minutes; the source keeps its own.
    #[tokio::test]
    async fn clone_zeroes_minutes_and_leaves_the_source_untouched() {
        let repository = MemoryTodoRepository::default();
        seed(
            &repository,
            Todo::new("2026-11-26", "Timed", 1, false, "Work")
                .unwrap()
                .with_minutes(45),
        )
        .await;

        clone_day(&repository, "2026-11-26", "2026-12-01")
            .await
            .unwrap();

        assert_eq!(
            repository.list_for_date("2026-12-01").await[0].time_minutes,
            0
        );
        assert_eq!(
            repository.list_for_date("2026-11-26").await[0].time_minutes,
            45
        );
    }

    #[tokio::test]
    async fn rejects_invalid_dates() {
        let repository = MemoryTodoRepository::default();
        assert_eq!(
            clone_day(&repository, "2026-11-26", "not-a-date").await,
            Err(CloneError::InvalidDate)
        );
        assert_eq!(
            clone_day(&repository, "2026-02-30", "2026-11-27").await,
            Err(CloneError::InvalidDate)
        );
    }
}
