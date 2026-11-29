use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use super::traits::{CategoryRepository, TodoRepository};
use crate::models::todo::Todo;

/// In-memory TODO repository used by tests without a live Redis server.
#[allow(dead_code)]
#[derive(Clone, Default)]
pub struct MemoryTodoRepository {
    rows: Arc<Mutex<HashMap<String, Todo>>>,
    added_sequence: Arc<Mutex<HashMap<String, u32>>>,
}

#[async_trait]
impl TodoRepository for MemoryTodoRepository {
    async fn get(&self, date: &str, priority: u32) -> Option<Todo> {
        self.rows
            .lock()
            .unwrap()
            .get(&Todo::key_for(date, priority))
            .cloned()
    }

    async fn list_for_date(&self, date: &str) -> Vec<Todo> {
        let mut rows: Vec<Todo> = self
            .rows
            .lock()
            .unwrap()
            .values()
            .filter(|todo| todo.date == date)
            .cloned()
            .collect();
        rows.sort_by_key(|todo| todo.priority);
        rows
    }

    async fn save(&self, todo: &Todo) -> Result<(), String> {
        self.rows.lock().unwrap().insert(todo.key(), todo.clone());
        Ok(())
    }

    async fn set_done(&self, date: &str, priority: u32, done: bool) -> Result<(), String> {
        let mut rows = self.rows.lock().unwrap();
        let key = Todo::key_for(date, priority);
        let todo = rows
            .get_mut(&key)
            .ok_or_else(|| "TODO not found".to_string())?;
        todo.is_done = done;
        Ok(())
    }

    async fn allocate_added_priority(&self, date: &str) -> u32 {
        let mut sequence = self.added_sequence.lock().unwrap();
        let entry = sequence.entry(date.to_string()).or_insert(6);
        *entry += 1;
        *entry
    }

    async fn has_recorded(&self, date: &str) -> bool {
        self.rows
            .lock()
            .unwrap()
            .values()
            .any(|todo| todo.date == date && todo.has_description())
    }
}

/// In-memory category repository used by tests without a live Redis server.
#[allow(dead_code)]
#[derive(Clone, Default)]
pub struct MemoryCategoryRepository {
    names: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl CategoryRepository for MemoryCategoryRepository {
    async fn list(&self) -> Vec<String> {
        let mut names = self.names.lock().unwrap().clone();
        names.sort();
        names
    }

    async fn contains(&self, name: &str) -> bool {
        let needle = name.trim().to_lowercase();
        self.names
            .lock()
            .unwrap()
            .iter()
            .any(|existing| existing.to_lowercase() == needle)
    }

    async fn add(&self, name: &str) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("category name must not be blank".to_string());
        }
        if self.contains(name).await {
            return Err("duplicate category".to_string());
        }
        self.names.lock().unwrap().push(name.trim().to_string());
        Ok(())
    }
}
