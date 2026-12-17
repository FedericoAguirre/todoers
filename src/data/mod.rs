use std::sync::Arc;

pub mod cached_todo_repository;
pub mod change_event;
pub mod change_log;
pub mod change_log_repository;
pub mod error;
pub mod memory_repository;
pub mod redis_category_repository;
pub mod redis_client;
pub mod redis_todo_repository;
pub mod traits;

use traits::{CategoryRepository, TodoRepository};

/// Shared application state handed to every controller.
#[derive(Clone)]
pub struct AppState {
    pub todos: Arc<dyn TodoRepository>,
    pub categories: Arc<dyn CategoryRepository>,
}
