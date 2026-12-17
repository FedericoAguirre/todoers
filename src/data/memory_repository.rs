use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use super::error::RepositoryError;
use super::traits::{CategoryRepository, TodoRepository};
use crate::models::todo::{MAX_TIME_MINUTES, Todo};

/// In-memory TODO repository used by tests without a live Redis server.
#[allow(dead_code)]
#[derive(Clone, Default)]
pub struct MemoryTodoRepository {
    rows: Arc<Mutex<HashMap<String, Todo>>>,
    added_sequence: Arc<Mutex<HashMap<String, u32>>>,
    id_sequence: Arc<Mutex<u64>>,
    backfilled: Arc<Mutex<bool>>,
}

impl MemoryTodoRepository {
    /// Apply a low-level data mutation (used by the CDC decorator's in-memory
    /// event writer in tests) with no CDC logic of its own.
    #[cfg(test)]
    pub fn apply_mutation(&self, mutation: &super::change_log::DataMutation) {
        let mut rows = self.rows.lock().unwrap();
        for key in &mutation.deletes {
            rows.remove(key);
        }
        for (key, fields) in &mutation.hsets {
            let Some((date, priority)) = parse_memory_key(key) else {
                continue;
            };
            if let Some(todo) = Todo::from_fields(&date, priority, fields) {
                rows.insert(key.clone(), todo);
            }
        }
    }
}

#[cfg(test)]
fn parse_memory_key(key: &str) -> Option<(String, u32)> {
    let mut parts = key.split(':');
    if parts.next()? != "todo" {
        return None;
    }
    let compact = parts.next()?;
    if parts.next()? != "priority" {
        return None;
    }
    let priority: u32 = parts.next()?.parse().ok()?;
    if compact.len() != 8 || !compact.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let date = format!("{}-{}-{}", &compact[0..4], &compact[4..6], &compact[6..8]);
    Some((date, priority))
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
        let mut stored = todo.clone();
        stored.version = 1;
        if stored.id.is_none() {
            let exists = self.rows.lock().unwrap().contains_key(&stored.key());
            if !exists {
                stored.id = self.allocate_ids(1).await?.first().copied();
            }
        }
        self.rows.lock().unwrap().insert(stored.key(), stored);
        Ok(())
    }

    /// Bulk write allocating one contiguous id block for all new TODOs.
    async fn save_many(&self, todos: &[Todo]) -> Result<(), String> {
        if todos.is_empty() {
            return Ok(());
        }
        let missing = todos.iter().filter(|todo| todo.id.is_none()).count();
        let allocated = self.allocate_ids(missing).await?;
        let mut next_id = 0;
        let mut rows = self.rows.lock().unwrap();
        for todo in todos {
            let mut stored = todo.clone();
            stored.version = 1;
            if stored.id.is_none() {
                stored.id = Some(allocated[next_id]);
                next_id += 1;
            }
            rows.insert(stored.key(), stored);
        }
        Ok(())
    }

    /// Mirror of the Redis `todo:id:seq` counter: contiguous, strictly
    /// increasing ids allocated with a single operation per block (018-01).
    async fn allocate_ids(&self, count: usize) -> Result<Vec<u64>, String> {
        if count == 0 {
            return Ok(Vec::new());
        }
        let mut sequence = self.id_sequence.lock().unwrap();
        let first = *sequence + 1;
        *sequence += count as u64;
        Ok((first..first + count as u64).collect())
    }

    async fn delete_for_date(&self, date: &str) -> Result<(), String> {
        self.rows
            .lock()
            .unwrap()
            .retain(|_, todo| todo.date != date);
        self.added_sequence.lock().unwrap().remove(date);
        Ok(())
    }

    async fn set_done(&self, date: &str, priority: u32, done: bool) -> Result<(), String> {
        let mut rows = self.rows.lock().unwrap();
        let key = Todo::key_for(date, priority);
        let todo = rows
            .get_mut(&key)
            .ok_or_else(|| "TODO not found".to_string())?;
        todo.is_done = done;
        todo.version = 1;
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

    async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError> {
        let mut rows: Vec<Todo> = self.rows.lock().unwrap().values().cloned().collect();
        rows.sort_by(|a, b| a.date.cmp(&b.date).then(a.priority.cmp(&b.priority)));
        Ok(rows)
    }

    async fn list_all_raw(&self) -> Result<Vec<(String, Vec<(String, String)>)>, RepositoryError> {
        let mut rows: Vec<Todo> = self.rows.lock().unwrap().values().cloned().collect();
        rows.sort_by(|a, b| a.date.cmp(&b.date).then(a.priority.cmp(&b.priority)));
        Ok(rows
            .into_iter()
            .map(|todo| (todo.key(), todo.to_fields()))
            .collect())
    }

    /// The in-memory model cannot represent a missing field, so this only
    /// clamps impossible values and records that the one-time migration ran.
    async fn backfill_minutes(&self) -> Result<(), String> {
        let mut done = self.backfilled.lock().unwrap();
        if *done {
            return Ok(());
        }
        for todo in self.rows.lock().unwrap().values_mut() {
            if todo.time_minutes > MAX_TIME_MINUTES {
                todo.time_minutes = 0;
            }
        }
        *done = true;
        Ok(())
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

    /// 015-05: the bulk write stores every TODO; an empty slice is a no-op.
    #[tokio::test]
    async fn save_many_stores_every_todo_and_an_empty_slice_is_a_noop() {
        let repository = MemoryTodoRepository::default();
        repository.save_many(&[]).await.unwrap();
        assert!(repository.list_all().await.unwrap().is_empty());

        let todos: Vec<Todo> = (1..=3)
            .map(|priority| {
                Todo::new(
                    "2026-12-01",
                    &format!("Task {priority}"),
                    priority,
                    priority % 2 == 0,
                    "Work",
                )
                .unwrap()
            })
            .collect();
        repository.save_many(&todos).await.unwrap();

        let stored = repository.list_for_date("2026-12-01").await;
        assert_eq!(stored.len(), todos.len());
        for (stored_todo, original) in stored.iter().zip(&todos) {
            assert_eq!(stored_todo.todo, original.todo);
            assert_eq!(stored_todo.priority, original.priority);
            assert_eq!(stored_todo.is_done, original.is_done);
            assert!(stored_todo.id.is_some());
            assert_eq!(stored_todo.version, 1);
        }
        assert_eq!(
            stored
                .iter()
                .map(|todo| todo.id.unwrap())
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
    }

    #[tokio::test]
    async fn list_all_returns_every_todo_sorted() {
        let repository = MemoryTodoRepository::default();
        repository
            .save(&Todo::new("2026-12-01", "Second day", 1, false, "Work").unwrap())
            .await
            .unwrap();
        repository
            .save(&Todo::new("2026-11-30", "Later priority", 2, true, "").unwrap())
            .await
            .unwrap();
        repository
            .save(&Todo::new("2026-11-30", "First priority", 1, false, "Home").unwrap())
            .await
            .unwrap();

        let todos = repository.list_all().await.unwrap();
        let keys: Vec<(String, u32)> = todos
            .into_iter()
            .map(|todo| (todo.date, todo.priority))
            .collect();
        assert_eq!(
            keys,
            vec![
                ("2026-11-30".to_string(), 1),
                ("2026-11-30".to_string(), 2),
                ("2026-12-01".to_string(), 1),
            ]
        );
    }

    #[tokio::test]
    async fn backfill_preserves_valid_minutes_and_is_idempotent() {
        let repository = MemoryTodoRepository::default();
        repository
            .save(
                &Todo::new("2026-12-01", "Keep", 1, false, "")
                    .unwrap()
                    .with_minutes(45),
            )
            .await
            .unwrap();

        repository.backfill_minutes().await.unwrap();
        repository.backfill_minutes().await.unwrap();

        let todos = repository.list_for_date("2026-12-01").await;
        assert_eq!(todos[0].time_minutes, 45);
    }
}
