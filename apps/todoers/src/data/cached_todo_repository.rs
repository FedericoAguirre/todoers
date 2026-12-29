use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use super::change_event::{ChangeEvent, ChangeLogError, ChangeSource};
use super::error::RepositoryError;
use super::traits::TodoRepository;
use crate::models::todo::Todo;

/// In-process cache of the full TODO history, shared by the reports page,
/// the trend SVG and the CSV export (015-06 decision).
///
/// Holds at most one `list_all()` result. Every successful write through the
/// trait — `save`, `save_many`, `set_done`, `delete_for_date`, and every
/// operation built on them (clone, import) — clears it, so a read after a write always sees
/// fresh data. There is no TTL: correctness comes from invalidation, and a
/// failed write leaves the cache untouched because nothing changed. The app
/// is single-user and single-process, so an in-process cache is sound.
///
/// Day reads (`get`, `list_for_date`, …) are never cached; they delegate.
pub struct CachedTodoRepository {
    inner: Arc<dyn TodoRepository>,
    cached: Mutex<Option<Vec<Todo>>>,
}

impl CachedTodoRepository {
    pub fn new(inner: Arc<dyn TodoRepository>) -> Self {
        Self {
            inner,
            cached: Mutex::new(None),
        }
    }

    fn invalidate(&self) {
        *self.cached.lock().unwrap() = None;
    }
}

#[async_trait]
impl TodoRepository for CachedTodoRepository {
    async fn get(&self, date: &str, priority: u32) -> Option<Todo> {
        self.inner.get(date, priority).await
    }

    async fn list_for_date(&self, date: &str) -> Vec<Todo> {
        self.inner.list_for_date(date).await
    }

    async fn save(&self, todo: &Todo) -> Result<(), String> {
        let result = self.inner.save(todo).await;
        if result.is_ok() {
            self.invalidate();
        }
        result
    }

    async fn save_many(&self, todos: &[Todo]) -> Result<(), String> {
        let result = self.inner.save_many(todos).await;
        if result.is_ok() {
            self.invalidate();
        }
        result
    }

    async fn delete_for_date(&self, date: &str) -> Result<(), String> {
        let result = self.inner.delete_for_date(date).await;
        if result.is_ok() {
            self.invalidate();
        }
        result
    }

    /// Tagged bulk write (clone/import) delegates with its CDC intent
    /// intact; the trait default would drop the tagging. A failed write
    /// leaves the cache untouched because nothing changed.
    async fn save_many_tagged(
        &self,
        todos: &[Todo],
        source: ChangeSource,
        cloned_from: &[Option<u64>],
    ) -> Result<(), String> {
        let result = self
            .inner
            .save_many_tagged(todos, source, cloned_from)
            .await;
        if result.is_ok() {
            self.invalidate();
        }
        result
    }

    /// The change log is never cached; it delegates to the CDC decorator.
    async fn list_changes(&self) -> Result<Vec<ChangeEvent>, ChangeLogError> {
        self.inner.list_changes().await
    }

    /// Startup baseline delegates; a successful run may have written
    /// hashes, so the shared history cache is dropped.
    async fn cdc_baseline(&self) -> Result<(), String> {
        let result = self.inner.cdc_baseline().await;
        if result.is_ok() {
            self.invalidate();
        }
        result
    }

    async fn set_done(&self, date: &str, priority: u32, done: bool) -> Result<(), String> {
        let result = self.inner.set_done(date, priority, done).await;
        if result.is_ok() {
            self.invalidate();
        }
        result
    }

    async fn allocate_added_priority(&self, date: &str) -> u32 {
        self.inner.allocate_added_priority(date).await
    }

    async fn has_recorded(&self, date: &str) -> bool {
        self.inner.has_recorded(date).await
    }

    /// Startup migration delegates to the wrapped store; a successful run may
    /// have written hashes, so the shared history cache is dropped.
    async fn backfill_minutes(&self) -> Result<(), String> {
        let result = self.inner.backfill_minutes().await;
        if result.is_ok() {
            self.invalidate();
        }
        result
    }

    /// Fill the cache on a miss; serve a clone of it on a hit. A failed scan
    /// is never cached as an empty list — the error propagates untouched.
    async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError> {
        if let Some(cached) = self.cached.lock().unwrap().as_ref() {
            return Ok(cached.clone());
        }
        let todos = self.inner.list_all().await?;
        *self.cached.lock().unwrap() = Some(todos.clone());
        Ok(todos)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;
    use crate::data::memory_repository::MemoryTodoRepository;

    /// Memory repository that counts full-history scans and can fail reads
    /// or writes on demand, so the cache rules can be proven in isolation.
    #[derive(Default)]
    struct ScriptedRepo {
        inner: MemoryTodoRepository,
        list_all_calls: AtomicUsize,
        list_for_date_calls: AtomicUsize,
        fail_reads: AtomicBool,
        fail_writes: AtomicBool,
    }

    #[async_trait]
    impl TodoRepository for ScriptedRepo {
        async fn get(&self, date: &str, priority: u32) -> Option<Todo> {
            self.inner.get(date, priority).await
        }

        async fn list_for_date(&self, date: &str) -> Vec<Todo> {
            self.list_for_date_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.list_for_date(date).await
        }

        async fn save(&self, todo: &Todo) -> Result<(), String> {
            if self.fail_writes.load(Ordering::SeqCst) {
                return Err("write failed".to_string());
            }
            self.inner.save(todo).await
        }

        async fn save_many(&self, todos: &[Todo]) -> Result<(), String> {
            if self.fail_writes.load(Ordering::SeqCst) {
                return Err("write failed".to_string());
            }
            self.inner.save_many(todos).await
        }

        async fn delete_for_date(&self, date: &str) -> Result<(), String> {
            if self.fail_writes.load(Ordering::SeqCst) {
                return Err("write failed".to_string());
            }
            self.inner.delete_for_date(date).await
        }

        async fn set_done(&self, date: &str, priority: u32, done: bool) -> Result<(), String> {
            if self.fail_writes.load(Ordering::SeqCst) {
                return Err("write failed".to_string());
            }
            self.inner.set_done(date, priority, done).await
        }

        async fn allocate_added_priority(&self, date: &str) -> u32 {
            self.inner.allocate_added_priority(date).await
        }

        async fn has_recorded(&self, date: &str) -> bool {
            self.inner.has_recorded(date).await
        }

        async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError> {
            self.list_all_calls.fetch_add(1, Ordering::SeqCst);
            if self.fail_reads.load(Ordering::SeqCst) {
                return Err(RepositoryError::Backend("scan failed".to_string()));
            }
            self.inner.list_all().await
        }
    }

    fn cached(inner: Arc<ScriptedRepo>) -> CachedTodoRepository {
        CachedTodoRepository::new(inner)
    }

    async fn seed(inner: &MemoryTodoRepository) {
        inner
            .save(&Todo::new("2026-12-03", "First", 1, false, "Work").unwrap())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn second_list_all_is_served_from_cache_without_a_second_scan() {
        let inner = Arc::new(ScriptedRepo::default());
        seed(&inner.inner).await;
        let repository = cached(inner.clone());

        let first = repository.list_all().await.unwrap();
        let second = repository.list_all().await.unwrap();

        assert_eq!(first, second);
        assert_eq!(first.len(), 1);
        assert_eq!(inner.list_all_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn save_invalidates_so_the_next_list_all_re_reads() {
        let inner = Arc::new(ScriptedRepo::default());
        seed(&inner.inner).await;
        let repository = cached(inner.clone());

        repository.list_all().await.unwrap();
        repository
            .save(&Todo::new("2026-12-03", "Second", 2, false, "").unwrap())
            .await
            .unwrap();
        let fresh = repository.list_all().await.unwrap();

        assert_eq!(fresh.len(), 2);
        assert_eq!(inner.list_all_calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn save_many_invalidates_so_the_next_list_all_re_reads() {
        let inner = Arc::new(ScriptedRepo::default());
        seed(&inner.inner).await;
        let repository = cached(inner.clone());

        repository.list_all().await.unwrap();
        repository
            .save_many(&[Todo::new("2026-12-03", "Bulk", 2, false, "").unwrap()])
            .await
            .unwrap();
        let fresh = repository.list_all().await.unwrap();

        assert_eq!(fresh.len(), 2);
        assert_eq!(inner.list_all_calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn set_done_invalidates_so_the_next_list_all_re_reads() {
        let inner = Arc::new(ScriptedRepo::default());
        seed(&inner.inner).await;
        let repository = cached(inner.clone());

        let before = repository.list_all().await.unwrap();
        assert!(!before[0].is_done);
        repository.set_done("2026-12-03", 1, true).await.unwrap();
        let after = repository.list_all().await.unwrap();

        assert!(after[0].is_done);
        assert_eq!(inner.list_all_calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn delete_for_date_invalidates_so_the_next_list_all_re_reads() {
        let inner = Arc::new(ScriptedRepo::default());
        seed(&inner.inner).await;
        let repository = cached(inner.clone());

        repository.list_all().await.unwrap();
        repository.delete_for_date("2026-12-03").await.unwrap();
        let fresh = repository.list_all().await.unwrap();

        assert!(fresh.is_empty());
        assert_eq!(inner.list_all_calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_failed_write_does_not_invalidate_the_cache() {
        let inner = Arc::new(ScriptedRepo::default());
        seed(&inner.inner).await;
        let repository = cached(inner.clone());

        repository.list_all().await.unwrap();
        inner.fail_writes.store(true, Ordering::SeqCst);
        assert!(
            repository
                .save(&Todo::new("2026-12-03", "Never stored", 2, false, "").unwrap())
                .await
                .is_err()
        );
        assert!(repository.set_done("2026-12-03", 1, true).await.is_err());
        assert!(repository.delete_for_date("2026-12-03").await.is_err());
        assert!(
            repository
                .save_many(&[Todo::new("2026-12-03", "Bulk", 2, false, "").unwrap()])
                .await
                .is_err()
        );
        let still_cached = repository.list_all().await.unwrap();

        assert_eq!(still_cached.len(), 1);
        assert!(!still_cached[0].is_done);
        assert_eq!(inner.list_all_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_failed_list_all_is_not_cached() {
        let inner = Arc::new(ScriptedRepo::default());
        seed(&inner.inner).await;
        let repository = cached(inner.clone());

        inner.fail_reads.store(true, Ordering::SeqCst);
        assert!(repository.list_all().await.is_err());
        inner.fail_reads.store(false, Ordering::SeqCst);
        let fresh = repository.list_all().await.unwrap();
        let again = repository.list_all().await.unwrap();

        assert_eq!(fresh.len(), 1);
        assert_eq!(fresh, again);
        assert_eq!(inner.list_all_calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn day_reads_delegate_without_touching_the_cache() {
        let inner = Arc::new(ScriptedRepo::default());
        seed(&inner.inner).await;
        let repository = cached(inner.clone());

        repository.list_all().await.unwrap();
        assert_eq!(repository.list_for_date("2026-12-03").await.len(), 1);
        assert_eq!(repository.list_for_date("2026-12-03").await.len(), 1);

        assert_eq!(inner.list_for_date_calls.load(Ordering::SeqCst), 2);
        assert_eq!(inner.list_all_calls.load(Ordering::SeqCst), 1);
        assert!(repository.has_recorded("2026-12-03").await);
    }

    /// 018-03: through the full decorator stack, a failed CDC write (invalid
    /// `time_minutes`) leaves the reports cache untouched; a successful
    /// recorded write invalidates it.
    #[tokio::test]
    async fn failed_cdc_write_does_not_invalidate_the_cache() {
        use crate::data::change_log::{ChangeLogSink, MemoryChangeLog};
        use crate::data::changelog_repository::ChangeLogRepository;
        use crate::models::todo::MAX_TIME_MINUTES;

        let inner = MemoryTodoRepository::default();
        let repository = CachedTodoRepository::new(Arc::new(ChangeLogRepository::new(
            Arc::new(inner.clone()),
            ChangeLogSink::Memory(MemoryChangeLog::default()),
        )));
        repository
            .save(&Todo::new("2026-12-01", "Task", 1, false, "Work").unwrap())
            .await
            .unwrap();
        assert_eq!(repository.list_all().await.unwrap().len(), 1);

        // Mutate behind the cache, then fail a CDC write: the cached list
        // must still be served, proving no invalidation happened.
        inner
            .save(&Todo::new("2026-12-01", "Sneaky", 2, false, "Work").unwrap())
            .await
            .unwrap();
        let mut bad = Todo::new("2026-12-01", "Bad", 3, false, "Work").unwrap();
        bad.time_minutes = MAX_TIME_MINUTES + 1;
        assert!(repository.save(&bad).await.is_err());
        assert_eq!(repository.list_all().await.unwrap().len(), 1);

        // A successful recorded write invalidates: both TODOs now visible.
        repository
            .save(&Todo::new("2026-12-01", "Good", 3, false, "Work").unwrap())
            .await
            .unwrap();
        assert_eq!(repository.list_all().await.unwrap().len(), 3);
    }
}
