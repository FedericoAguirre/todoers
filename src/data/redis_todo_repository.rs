use std::collections::HashSet;

use async_trait::async_trait;
use redis::aio::MultiplexedConnection;

use super::error::RepositoryError;
use super::traits::TodoRepository;
use crate::models::todo::Todo;

/// Redis-backed TODO repository. The only place TODO hashes are read or written.
#[derive(Clone)]
pub struct RedisTodoRepository {
    connection: MultiplexedConnection,
}

impl RedisTodoRepository {
    pub fn new(connection: MultiplexedConnection) -> Self {
        Self { connection }
    }

    async fn fields_for(&self, key: &str) -> Vec<(String, String)> {
        let mut connection = self.connection.clone();
        redis::cmd("HGETALL")
            .arg(key)
            .query_async(&mut connection)
            .await
            .unwrap_or_default()
    }
}

#[async_trait]
impl TodoRepository for RedisTodoRepository {
    async fn get(&self, date: &str, priority: u32) -> Option<Todo> {
        let fields = self.fields_for(&Todo::key_for(date, priority)).await;
        Todo::from_fields(date, priority, &fields)
    }

    async fn list_for_date(&self, date: &str) -> Vec<Todo> {
        let pattern = format!("todo:{}:priority:*", date.replace('-', ""));
        let mut keys = Vec::new();
        let mut cursor = 0_u64;
        loop {
            let mut connection = self.connection.clone();
            let (next, found): (u64, Vec<String>) = redis::cmd("SCAN")
                .arg(cursor)
                .arg("MATCH")
                .arg(&pattern)
                .arg("COUNT")
                .arg(100)
                .query_async(&mut connection)
                .await
                .unwrap_or((0, Vec::new()));
            keys.extend(found);
            cursor = next;
            if cursor == 0 {
                break;
            }
        }

        let mut rows = Vec::new();
        for key in keys {
            let fields = self.fields_for(&key).await;
            if let Some(todo) = Todo::from_fields(date, 0, &fields) {
                rows.push(todo);
            }
        }
        rows.sort_by_key(|todo| todo.priority);
        rows
    }

    async fn save(&self, todo: &Todo) -> Result<(), String> {
        let mut command = redis::cmd("HSET");
        command.arg(todo.key());
        for (field, value) in todo.to_fields() {
            command.arg(field).arg(value);
        }
        let mut connection = self.connection.clone();
        command
            .query_async::<()>(&mut connection)
            .await
            .map_err(|error| format!("failed to save TODO: {error}"))
    }

    async fn delete_for_date(&self, date: &str) -> Result<(), String> {
        let compact = date.replace('-', "");
        let pattern = format!("todo:{compact}:priority:*");
        let mut keys = Vec::new();
        let mut cursor = 0_u64;
        loop {
            let mut connection = self.connection.clone();
            let (next, found): (u64, Vec<String>) = redis::cmd("SCAN")
                .arg(cursor)
                .arg("MATCH")
                .arg(&pattern)
                .arg("COUNT")
                .arg(100)
                .query_async(&mut connection)
                .await
                .map_err(|error| format!("failed to list TODOs for deletion: {error}"))?;
            for key in found {
                if is_valid_todo_key(&key) {
                    keys.push(key);
                }
            }
            cursor = next;
            if cursor == 0 {
                break;
            }
        }

        // Reset the added-row counter so the overwritten day starts clean.
        keys.push(format!("todo:{compact}:next"));

        if !keys.is_empty() {
            let mut connection = self.connection.clone();
            let mut command = redis::cmd("DEL");
            for key in &keys {
                command.arg(key);
            }
            command
                .query_async::<()>(&mut connection)
                .await
                .map_err(|error| format!("failed to delete TODOs for {date}: {error}"))?;
        }
        Ok(())
    }

    async fn set_done(&self, date: &str, priority: u32, done: bool) -> Result<(), String> {
        let mut connection = self.connection.clone();
        redis::cmd("HSET")
            .arg(Todo::key_for(date, priority))
            .arg("is_done")
            .arg(done.to_string())
            .query_async::<()>(&mut connection)
            .await
            .map_err(|error| format!("failed to update done state: {error}"))
    }

    async fn allocate_added_priority(&self, date: &str) -> u32 {
        let key = format!("todo:{}:next", date.replace('-', ""));
        let mut connection = self.connection.clone();
        let value: u32 = redis::cmd("INCR")
            .arg(&key)
            .query_async(&mut connection)
            .await
            .unwrap_or(6);
        if value <= 6 {
            let highest = self
                .list_for_date(date)
                .await
                .iter()
                .map(|todo| todo.priority)
                .max()
                .unwrap_or(0)
                .max(6);
            let _: () = redis::cmd("SET")
                .arg(&key)
                .arg(highest)
                .query_async(&mut connection)
                .await
                .unwrap_or(());
            redis::cmd("INCR")
                .arg(&key)
                .query_async(&mut connection)
                .await
                .unwrap_or(highest + 1)
        } else {
            value
        }
    }

    async fn has_recorded(&self, date: &str) -> bool {
        self.list_for_date(date)
            .await
            .iter()
            .any(|todo| todo.has_description())
    }

    async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError> {
        const SCAN_COUNT: usize = 500;
        const FETCH_BATCH: usize = 256;

        let pattern = "todo:*:priority:*";
        let mut seen: HashSet<String> = HashSet::new();
        let mut keys: Vec<String> = Vec::new();
        let mut cursor = 0_u64;

        loop {
            let mut connection = self.connection.clone();
            let (next, found): (u64, Vec<String>) = redis::cmd("SCAN")
                .arg(cursor)
                .arg("MATCH")
                .arg(pattern)
                .arg("COUNT")
                .arg(SCAN_COUNT)
                .query_async(&mut connection)
                .await
                .map_err(|error| RepositoryError::Backend(error.to_string()))?;
            for key in found {
                if is_valid_todo_key(&key) && seen.insert(key.clone()) {
                    keys.push(key);
                }
            }
            cursor = next;
            if cursor == 0 {
                break;
            }
        }

        let mut rows = Vec::new();
        for chunk in keys.chunks(FETCH_BATCH) {
            let mut pipe = redis::pipe();
            for key in chunk {
                pipe.cmd("HGETALL").arg(key);
            }
            let mut connection = self.connection.clone();
            let batch: Vec<Vec<(String, String)>> = pipe
                .query_async(&mut connection)
                .await
                .map_err(|error| RepositoryError::Backend(error.to_string()))?;

            for (key, fields) in chunk.iter().zip(batch) {
                if fields.is_empty() {
                    continue;
                }
                let Some((date, priority)) = parse_key(key) else {
                    continue;
                };
                if let Some(todo) = Todo::from_fields(&date, priority, &fields) {
                    rows.push(todo);
                }
            }
        }

        rows.sort_by(|a, b| a.date.cmp(&b.date).then(a.priority.cmp(&b.priority)));
        Ok(rows)
    }
}

fn is_valid_todo_key(key: &str) -> bool {
    parse_key(key).is_some()
}

fn parse_key(key: &str) -> Option<(String, u32)> {
    let mut parts = key.split(':');
    let prefix = parts.next()?;
    let date_compact = parts.next()?;
    let priority_label = parts.next()?;
    let priority_raw = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if prefix != "todo" || priority_label != "priority" {
        return None;
    }
    if date_compact.len() != 8 || !date_compact.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let priority: u32 = priority_raw.parse().ok()?;
    if priority == 0 {
        return None;
    }
    let year = &date_compact[0..4];
    let month = &date_compact[4..6];
    let day = &date_compact[6..8];
    let date = format!("{year}-{month}-{day}");
    if chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").is_err() {
        return None;
    }
    Some((date, priority))
}

#[cfg(test)]
mod tests {
    use super::parse_key;

    #[test]
    fn parses_a_valid_todo_key() {
        assert_eq!(
            parse_key("todo:20261126:priority:3"),
            Some(("2026-11-26".to_string(), 3))
        );
    }

    #[test]
    fn rejects_malformed_keys() {
        assert_eq!(parse_key("todo:20261126:next"), None);
        assert_eq!(parse_key("todo:20261126:priority:0"), None);
        assert_eq!(parse_key("todo:2026-11-26:priority:1"), None);
        assert_eq!(parse_key("todo:20261340:priority:1"), None);
        assert_eq!(parse_key("category:list"), None);
        assert_eq!(parse_key("todo:20261126:priority:1:extra"), None);
    }
}
