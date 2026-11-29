use async_trait::async_trait;

use crate::models::todo::Todo;

/// Persistence boundary for TODO records. The only interface controllers use.
#[async_trait]
pub trait TodoRepository: Send + Sync {
    async fn get(&self, date: &str, priority: u32) -> Option<Todo>;
    async fn list_for_date(&self, date: &str) -> Vec<Todo>;
    async fn save(&self, todo: &Todo) -> Result<(), String>;
    async fn set_done(&self, date: &str, priority: u32, done: bool) -> Result<(), String>;
    async fn allocate_added_priority(&self, date: &str) -> u32;
    async fn has_recorded(&self, date: &str) -> bool;
}

/// Persistence boundary for the shared, unique category catalog.
#[async_trait]
pub trait CategoryRepository: Send + Sync {
    async fn list(&self) -> Vec<String>;
    async fn contains(&self, name: &str) -> bool;
    async fn add(&self, name: &str) -> Result<(), String>;
    async fn remove(&self, name: &str) -> Result<(), String>;
}
