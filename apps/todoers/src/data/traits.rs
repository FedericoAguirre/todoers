use async_trait::async_trait;

use super::change_event::{ChangeEvent, ChangeLogError, ChangeSource};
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

    /// One-time startup migration: write `time_minutes = 0` onto every stored
    /// TODO hash that lacks the field, then set the marker key
    /// `todo:time_minutes:backfill`. Existing values are never overwritten.
    ///
    /// The default is a no-op for repositories that cannot represent a missing
    /// field (tests, caches); the Redis repository overrides it.
    async fn backfill_minutes(&self) -> Result<(), String> {
        Ok(())
    }

    /// Bulk write with CDC intent attached (018-03). Clone and import are
    /// the only callers: a state diff cannot tell a clone from a plain
    /// create, so the source — and, for clone, the source TODO id of each
    /// copy — travels with the write. `cloned_from` is parallel to `todos`
    /// (one entry per TODO, `None` when not cloned); it is parallel rather
    /// than `(new_id, source_id)` pairs because new ids are allocated inside
    /// the repository, after this call is made.
    ///
    /// The default ignores the tagging and behaves exactly like
    /// `save_many`; only `ChangeLogRepository` overrides it.
    async fn save_many_tagged(
        &self,
        todos: &[Todo],
        source: ChangeSource,
        cloned_from: &[Option<u64>],
    ) -> Result<(), String> {
        let _ = (source, cloned_from);
        self.save_many(todos).await
    }

    /// Read the whole CDC change log in stream order (018-05).
    ///
    /// The default reports the log as unavailable rather than returning an
    /// empty history that would masquerade as data; `ChangeLogRepository`
    /// overrides it. An entry with a missing/invalid `time_minutes` (or any
    /// other schema violation) surfaces as `ChangeLogError::InvalidEvent`,
    /// never as a fabricated zero.
    async fn list_changes(&self) -> Result<Vec<ChangeEvent>, ChangeLogError> {
        Err(ChangeLogError::Backend(
            "change log is not available on this repository".to_string(),
        ))
    }

    /// One-time CDC baseline migration (018-04): assign stable ids to
    /// pre-existing TODOs and append one honest `baseline` event per TODO,
    /// guarded by the `todo:changes:baseline` marker. Runs at startup after
    /// `backfill_minutes`; failure aborts startup.
    ///
    /// The default is a no-op for repositories without a change log;
    /// `ChangeLogRepository` overrides it.
    async fn cdc_baseline(&self) -> Result<(), String> {
        Ok(())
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
