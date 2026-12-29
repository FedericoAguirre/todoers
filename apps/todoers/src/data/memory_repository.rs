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
    backfilled: Arc<Mutex<bool>>,
    /// Stable-id counter mirroring Redis `todo:id:seq` (018-01).
    id_sequence: Arc<Mutex<u64>>,
}

impl MemoryTodoRepository {
    /// Test hook: store a TODO exactly as given, without id allocation, to
    /// simulate a legacy hash written before identity existed.
    #[cfg(test)]
    pub fn insert_legacy(&self, todo: Todo) {
        self.rows.lock().unwrap().insert(todo.key(), todo);
    }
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
        // Mirror the Redis repository (018-01): a TODO entering the store
        // without an id gets the next stable id; version is stamped 1.
        // `time_minutes` is preserved exactly, including 0.
        let mut stored = todo.clone();
        if stored.id.is_none() {
            let mut sequence = self.id_sequence.lock().unwrap();
            *sequence += 1;
            stored.id = Some(*sequence);
        }
        stored.version = 1;
        self.rows.lock().unwrap().insert(stored.key(), stored);
        Ok(())
    }

    /// Loops over `save` so tests behave identically to the one-by-one path.
    async fn save_many(&self, todos: &[Todo]) -> Result<(), String> {
        for todo in todos {
            self.save(todo).await?;
        }
        Ok(())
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

        // Stored TODOs gain stable ids in allocation order (018-01); every
        // other field, including `time_minutes`, round-trips unchanged.
        let stored = repository.list_for_date("2026-12-01").await;
        assert_eq!(
            stored.iter().map(|todo| todo.id).collect::<Vec<_>>(),
            vec![Some(1), Some(2), Some(3)]
        );
        for (stored, original) in stored.iter().zip(&todos) {
            assert_eq!(stored.todo, original.todo);
            assert_eq!(stored.time_minutes, original.time_minutes);
            assert_eq!(stored.version, 1);
        }
    }

    /// 018-01: editing preserves the id; a fresh copy gets a new one.
    #[tokio::test]
    async fn identity_is_stable_across_edits_and_fresh_for_copies() {
        let repository = MemoryTodoRepository::default();
        repository
            .save(&Todo::new("2026-12-01", "Task", 1, false, "Work").unwrap())
            .await
            .unwrap();
        let mut edited = repository.list_for_date("2026-12-01").await.remove(0);
        let id = edited.id;
        assert!(id.is_some());
        edited.todo = "Task edited".to_string();
        edited.time_minutes = 45;
        repository.save(&edited).await.unwrap();
        let stored = repository.list_for_date("2026-12-01").await.remove(0);
        assert_eq!(stored.id, id);
        assert_eq!(stored.time_minutes, 45);

        // A clone-style copy (fresh TODO, zero minutes) gets a new id.
        repository
            .save(&Todo::new("2026-12-02", "Task edited", 1, false, "Work").unwrap())
            .await
            .unwrap();
        let copy = repository.list_for_date("2026-12-02").await.remove(0);
        assert_ne!(copy.id, id);
        assert_eq!(copy.time_minutes, 0);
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
