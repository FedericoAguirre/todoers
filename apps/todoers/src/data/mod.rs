use std::sync::Arc;

pub mod cached_todo_repository;
pub mod change_event;
pub mod change_log;
pub mod changelog_repository;
pub mod error;
pub mod memory_repository;
pub mod redis_category_repository;
pub mod redis_client;
pub mod redis_todo_repository;
pub mod traits;

use traits::{CategoryRepository, TodoRepository};

/// Shared serialization for tests that talk to a live Redis.
///
/// Several live tests flush a database, use fixed keys, or kill every normal
/// client connection (`CLIENT KILL`). Running them in parallel against the
/// same server makes unrelated tests fail with "broken pipe", so every live
/// test in the binary holds this one process-wide lock for its whole run.
#[cfg(test)]
pub(crate) mod live_test_support {
    use std::sync::OnceLock;

    use tokio::sync::{Mutex, MutexGuard};

    static LIVE_REDIS_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

    pub(crate) async fn lock_live_redis() -> MutexGuard<'static, ()> {
        LIVE_REDIS_LOCK.get_or_init(|| Mutex::new(())).lock().await
    }
}

/// Shared application state handed to every controller.
#[derive(Clone)]
pub struct AppState {
    pub todos: Arc<dyn TodoRepository>,
    pub categories: Arc<dyn CategoryRepository>,
}
