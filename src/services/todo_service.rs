use chrono::NaiveDate;

use crate::data::traits::TodoRepository;
use crate::models::todo::Todo;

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

    let mut cloned = 0;
    for source_todo in source_todos {
        let priority = if target_has_todos {
            highest_target_priority += 1;
            highest_target_priority
        } else {
            source_todo.priority
        };
        let copy = Todo::new(
            target,
            &source_todo.todo,
            priority,
            false,
            &source_todo.category,
        )
        .map_err(|_| CloneError::InvalidDate)?;
        repository.save(&copy).await.map_err(CloneError::Storage)?;
        cloned += 1;
    }

    Ok(CloneOutcome {
        cloned,
        target: target.to_string(),
    })
}

fn valid_date(date: &str) -> bool {
    NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::memory_repository::MemoryTodoRepository;

    async fn seed(repository: &MemoryTodoRepository, todo: Todo) {
        repository.save(&todo).await.unwrap();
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
