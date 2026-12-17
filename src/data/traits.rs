use async_trait::async_trait;

use super::change_event::{ChangeEvent, ChangeSource};
use super::error::RepositoryError;
use crate::models::todo::Todo;

/// Persistence boundary for TODO records. The only interface controllers use.
#[async_trait]
pub trait TodoRepository: Send + Sync {
    /// Kept for tests and future callers (015-02): edit handlers find the row
    /// in the day list they already loaded instead of calling it.
    #[allow(dead_code)]
    async fn get(&self, date: &str, priority: u32) -> Option<Todo>;
    async fn list_for_date(&self, date: &str) -> Vec<Todo>;
    async fn save(&self, todo: &Todo) -> Result<(), String>;
    /// Write many TODOs in as few round trips as possible (015-05).
    ///
    /// An empty slice is a no-op. On the first failing batch the method
    /// returns `Err`; a pipeline is not atomic, so a failed batch may have
    /// written part of its keys. Callers keep their abort-on-first-error
    /// behaviour and must not assume the batch was all-or-nothing.
    async fn save_many(&self, todos: &[Todo]) -> Result<(), String>;
    /// Tagged bulk write carrying intent that diffing cannot see (018-03):
    /// clone and import pass their source and clone links; all other callers
    /// keep using `save_many`. Only the CDC decorator changes the behaviour.
    async fn save_many_tagged(
        &self,
        todos: &[Todo],
        _source: ChangeSource,
        _cloned_from: &[(u64, u64)],
    ) -> Result<(), String> {
        self.save_many(todos).await
    }
    /// Remove every recorded TODO for one date. Other dates are untouched.
    async fn delete_for_date(&self, date: &str) -> Result<(), String>;
    async fn set_done(&self, date: &str, priority: u32, done: bool) -> Result<(), String>;
    async fn allocate_added_priority(&self, date: &str) -> u32;
    /// Kept for tests and future callers (015-01): day renders derive the
    /// recorded state from the TODOs they already loaded instead of calling it.
    #[allow(dead_code)]
    async fn has_recorded(&self, date: &str) -> bool;

    /// Read every recorded TODO in the store.
    ///
    /// Implementations must not panic. Backend/read failures are returned as
    /// `RepositoryError` (never as an empty list). The returned list is not
    /// filtered by date; callers own windowing and ordering.
    async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError>;

    /// Allocate `count` contiguous stable TODO ids from the store-scoped
    /// counter (`todo:id:seq`). Bulk callers allocate a whole block in one
    /// counter operation (018-01).
    async fn allocate_ids(&self, _count: usize) -> Result<Vec<u64>, String> {
        Err("id allocation is not supported by this repository".to_string())
    }

    /// One-time startup migration: write `time_minutes = 0` onto every stored
    /// TODO hash that lacks the field, then set the marker key
    /// `todo:time_minutes:backfill`. Existing values are never overwritten.
    ///
    /// The default is a no-op for repositories that cannot represent a missing
    /// field (tests, caches); the Redis repository overrides it.
    async fn backfill_minutes(&self) -> Result<(), String> {
        Ok(())
    }

    /// One-time CDC baseline migration (018-04): assign `id`/`version=1` to
    /// legacy TODOs and emit one `baseline` event per TODO, guarded by
    /// `todo:changes:baseline`. No-op for repositories without CDC.
    async fn backfill_baseline(&self) -> Result<(), String> {
        Ok(())
    }

    /// Read every CDC event in stream order, validating each strictly.
    async fn list_changes(&self) -> Result<Vec<ChangeEvent>, RepositoryError> {
        Ok(Vec::new())
    }

    /// Raw key/field pairs for every stored TODO hash. Used by the baseline
    /// migration to validate `time_minutes` before any event is written.
    async fn list_all_raw(&self) -> Result<Vec<(String, Vec<(String, String)>)>, RepositoryError> {
        Err(RepositoryError::Backend(
            "raw scan is not supported by this repository".to_string(),
        ))
    }
}

/// Persistence boundary for the shared, unique category catalog.
#[async_trait]
pub trait CategoryRepository: Send + Sync {
    async fn list(&self) -> Vec<String>;
    async fn contains(&self, name: &str) -> bool;
    async fn add(&self, name: &str) -> Result<(), String>;
    async fn remove(&self, name: &str) -> Result<(), String>;
}
