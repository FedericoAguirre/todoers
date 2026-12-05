use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use super::error::RepositoryError;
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

    async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError> {
        let mut rows: Vec<Todo> = self.rows.lock().unwrap().values().cloned().collect();
        rows.sort_by(|left, right| {
            left.date
                .cmp(&right.date)
                .then_with(|| left.priority.cmp(&right.priority))
        });
        Ok(rows)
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

    async fn remove(&self, name: &str) -> Result<(), String> {
        let needle = name.trim().to_lowercase();
        let mut names = self.names.lock().unwrap();
        let index = names
            .iter()
            .position(|existing| existing.to_lowercase() == needle)
            .ok_or_else(|| "category not found".to_string())?;
        names.remove(index);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn list_all_is_empty_for_an_empty_store() {
        let repository = MemoryTodoRepository::default();

        assert_eq!(repository.list_all().await.unwrap(), Vec::new());
    }

    #[tokio::test]
    async fn list_all_returns_every_row_sorted_by_date_then_priority() {
        let repository = MemoryTodoRepository::default();
        for (date, priority, description, done) in [
            ("2026-12-03", 3, "Third", false),
            ("2026-12-01", 2, "Second", true),
            ("2026-12-03", 1, "First", false),
        ] {
            let todo = Todo::new(date, description, priority, done, "Work").unwrap();
            repository.save(&todo).await.unwrap();
        }

        let rows = repository.list_all().await.unwrap();
        let ordered: Vec<(String, u32)> = rows
            .iter()
            .map(|todo| (todo.date.clone(), todo.priority))
            .collect();

        assert_eq!(
            ordered,
            vec![
                ("2026-12-01".to_string(), 2),
                ("2026-12-03".to_string(), 1),
                ("2026-12-03".to_string(), 3),
            ]
        );
        assert_eq!(rows.len(), 3, "nothing is filtered out");
    }

    #[tokio::test]
    async fn categories_can_be_added_listed_and_removed() {
        let repository = MemoryCategoryRepository::default();
        repository.add("Errands").await.unwrap();
        repository.add("Home").await.unwrap();
        assert_eq!(repository.list().await, vec!["Errands", "Home"]);

        // Removal is case-insensitive, matching the catalog's uniqueness rule.
        repository.remove("errands").await.unwrap();
        assert_eq!(repository.list().await, vec!["Home"]);
        assert_eq!(
            repository.remove("errands").await,
            Err("category not found".to_string())
        );
    }
}
