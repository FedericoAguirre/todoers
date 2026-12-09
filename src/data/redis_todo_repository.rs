use std::collections::HashSet;

use async_trait::async_trait;
use redis::aio::ConnectionManager;

use super::error::RepositoryError;
use super::traits::TodoRepository;
use crate::models::todo::Todo;

const DAY_SCAN_COUNT: usize = 100;
const ALL_SCAN_COUNT: usize = 500;
const FETCH_BATCH: usize = 256;

/// Redis-backed TODO repository. The only place TODO hashes are read or written.
#[derive(Clone)]
pub struct RedisTodoRepository {
    connection: ConnectionManager,
}

impl RedisTodoRepository {
    pub fn new(connection: ConnectionManager) -> Self {
        Self { connection }
    }

    /// Single-hash read kept for `get` (015-02: edit handlers no longer call it).
    #[allow(dead_code)]
    async fn fields_for(&self, key: &str) -> Vec<(String, String)> {
        let mut connection = self.connection.clone();
        redis::cmd("HGETALL")
            .arg(key)
            .query_async(&mut connection)
            .await
            .unwrap_or_default()
    }

    /// Fetch many hashes with one pipelined `HGETALL` round trip per batch.
    ///
    /// Shared by `list_for_date` and `list_all` so every multi-hash read keeps
    /// the same idiom; callers decide how to handle a failed batch.
    async fn fetch_hashes(
        &self,
        keys: &[String],
    ) -> Result<Vec<Vec<(String, String)>>, redis::RedisError> {
        let mut hashes = Vec::with_capacity(keys.len());
        let mut connection = self.connection.clone();
        for chunk in keys.chunks(FETCH_BATCH) {
            let batch: Vec<Vec<(String, String)>> =
                hgetall_pipeline(chunk).query_async(&mut connection).await?;
            hashes.extend(batch);
        }
        Ok(hashes)
    }

    /// Tolerant variant for day reads: a failed batch is treated as empty hashes.
    async fn fetch_hashes_tolerant(&self, keys: &[String]) -> Vec<Vec<(String, String)>> {
        let mut hashes = Vec::with_capacity(keys.len());
        let mut connection = self.connection.clone();
        for chunk in keys.chunks(FETCH_BATCH) {
            match hgetall_pipeline(chunk)
                .query_async::<Vec<Vec<(String, String)>>>(&mut connection)
                .await
            {
                Ok(batch) => hashes.extend(batch),
                Err(_) => hashes.extend(chunk.iter().map(|_| Vec::new())),
            }
        }
        hashes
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
        let mut seen = HashSet::new();
        let mut keys = Vec::new();
        let mut cursor = 0_u64;
        loop {
            let mut connection = self.connection.clone();
            let (next, found): (u64, Vec<String>) = redis::cmd("SCAN")
                .arg(cursor)
                .arg("MATCH")
                .arg(&pattern)
                .arg("COUNT")
                .arg(DAY_SCAN_COUNT)
                .query_async(&mut connection)
                .await
                .unwrap_or((0, Vec::new()));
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

        // Day reads stay tolerant: a failed hash read counts as an empty hash.
        let hashes = self.fetch_hashes_tolerant(&keys).await;
        todos_from_hashes(date, hashes)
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

    /// Bulk write: one pipelined `HSET` round trip per batch of at most
    /// `FETCH_BATCH` TODOs, mirroring the pipelined reads (015-05).
    ///
    /// A pipeline is not atomic: a failed batch may have written part of its
    /// keys before the error surfaced. The error propagates so callers keep
    /// their abort-on-first-error behaviour.
    async fn save_many(&self, todos: &[Todo]) -> Result<(), String> {
        if todos.is_empty() {
            return Ok(());
        }
        let mut connection = self.connection.clone();
        for chunk in todos.chunks(FETCH_BATCH) {
            let mut pipe = redis::pipe();
            for todo in chunk {
                pipe.cmd("HSET").arg(todo.key());
                for (field, value) in todo.to_fields() {
                    pipe.arg(field).arg(value);
                }
            }
            pipe.query_async::<()>(&mut connection)
                .await
                .map_err(|error| format!("failed to save TODOs: {error}"))?;
        }
        Ok(())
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
                .arg(ALL_SCAN_COUNT)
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

        let hashes = self
            .fetch_hashes(&keys)
            .await
            .map_err(|error| RepositoryError::Backend(error.to_string()))?;

        let mut rows = Vec::new();
        for (key, fields) in keys.iter().zip(hashes) {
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

        rows.sort_by(|a, b| a.date.cmp(&b.date).then(a.priority.cmp(&b.priority)));
        Ok(rows)
    }
}

fn hgetall_pipeline(keys: &[String]) -> redis::Pipeline {
    let mut pipe = redis::pipe();
    for key in keys {
        pipe.cmd("HGETALL").arg(key);
    }
    pipe
}

fn todos_from_hashes(date: &str, hashes: Vec<Vec<(String, String)>>) -> Vec<Todo> {
    let mut rows = Vec::with_capacity(hashes.len());
    for fields in hashes {
        if let Some(todo) = Todo::from_fields(date, 0, &fields) {
            rows.push(todo);
        }
    }
    rows.sort_by_key(|todo| todo.priority);
    rows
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
    use super::*;

    fn hash_for(date: &str, priority: u32, description: &str, done: bool) -> Vec<(String, String)> {
        Todo::new(date, description, priority, done, "Work")
            .unwrap()
            .to_fields()
    }

    fn sequential_transform(date: &str, hashes: &[Vec<(String, String)>]) -> Vec<Todo> {
        let mut rows: Vec<Todo> = hashes
            .iter()
            .filter_map(|fields| Todo::from_fields(date, 0, fields))
            .collect();
        rows.sort_by_key(|todo| todo.priority);
        rows
    }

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

    #[test]
    fn todos_from_hashes_returns_every_todo_in_priority_order() {
        let date = "2026-12-01";
        let hashes = vec![
            hash_for(date, 3, "Third", true),
            hash_for(date, 1, "First", false),
            hash_for(date, 5, "Fifth", false),
            hash_for(date, 2, "Second", true),
        ];

        let todos = todos_from_hashes(date, hashes);

        assert_eq!(
            todos.iter().map(|todo| todo.priority).collect::<Vec<_>>(),
            vec![1, 2, 3, 5]
        );
        assert_eq!(todos[0].todo, "First");
        assert_eq!(todos[3].todo, "Fifth");
        assert_eq!(todos.len(), 4);
    }

    #[test]
    fn todos_from_hashes_returns_empty_for_a_day_without_todos() {
        assert!(todos_from_hashes("2026-12-01", Vec::new()).is_empty());
    }

    #[test]
    fn pipelined_transform_matches_sequential_transform() {
        let date = "2026-12-01";
        let hashes = vec![
            hash_for(date, 7, "Seventh", false),
            hash_for(date, 1, "First", true),
            hash_for(date, 4, "Fourth", false),
        ];

        assert_eq!(
            todos_from_hashes(date, hashes.clone()),
            sequential_transform(date, &hashes)
        );
    }

    /// Uses `REDIS_TEST_URL` (default `redis://127.0.0.1:6379`) on Database 15
    /// so the development data in Database 1 is never touched.
    async fn live_repository() -> RedisTodoRepository {
        let config = crate::config::Config {
            redis_url: std::env::var("REDIS_TEST_URL")
                .unwrap_or_else(|_| "redis://127.0.0.1:6379".to_string()),
            redis_db: 15,
        };
        let connection = crate::data::redis_client::connect(&config)
            .await
            .expect("ignored live test requires a reachable Redis");
        RedisTodoRepository::new(connection)
    }

    /// The read algorithm used before pipelining, kept as the regression oracle.
    async fn sequential_list(repository: &RedisTodoRepository, date: &str) -> Vec<Todo> {
        let pattern = format!("todo:{}:priority:*", date.replace('-', ""));
        let mut connection = repository.connection.clone();
        let mut keys = Vec::new();
        let mut cursor = 0_u64;
        loop {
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
            let fields: Vec<(String, String)> = redis::cmd("HGETALL")
                .arg(&key)
                .query_async(&mut connection)
                .await
                .unwrap_or_default();
            if let Some(todo) = Todo::from_fields(date, 0, &fields) {
                rows.push(todo);
            }
        }
        rows.sort_by_key(|todo| todo.priority);
        rows
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn live_list_for_date_returns_every_todo_in_priority_order() {
        let repository = live_repository().await;
        let date = "2099-01-01";
        repository.delete_for_date(date).await.unwrap();

        for (priority, done) in [(3, true), (1, false), (5, false), (2, true)] {
            let todo =
                Todo::new(date, &format!("Task {priority}"), priority, done, "Work").unwrap();
            repository.save(&todo).await.unwrap();
        }

        let todos = repository.list_for_date(date).await;
        assert_eq!(
            todos.iter().map(|todo| todo.priority).collect::<Vec<_>>(),
            vec![1, 2, 3, 5]
        );
        assert_eq!(todos[0].todo, "Task 1");
        assert!(!todos[0].is_done);
        assert!(todos[1].is_done);

        repository.delete_for_date(date).await.unwrap();
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn live_list_for_date_returns_empty_for_a_day_without_todos() {
        let repository = live_repository().await;
        let date = "2099-01-02";
        repository.delete_for_date(date).await.unwrap();

        assert!(repository.list_for_date(date).await.is_empty());
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn live_pipelined_read_matches_sequential_read() {
        let repository = live_repository().await;
        let date = "2099-01-03";
        repository.delete_for_date(date).await.unwrap();

        // More than FETCH_BATCH so the read crosses a pipeline boundary.
        for priority in 1..=FETCH_BATCH as u32 + 4 {
            let todo = Todo::new(
                date,
                &format!("Task {priority}"),
                priority,
                priority % 2 == 0,
                "Work",
            )
            .unwrap();
            repository.save(&todo).await.unwrap();
        }

        let pipelined = repository.list_for_date(date).await;
        let sequential = sequential_list(&repository, date).await;

        assert_eq!(pipelined.len(), FETCH_BATCH + 4);
        assert_eq!(pipelined, sequential);

        repository.delete_for_date(date).await.unwrap();
    }

    /// 015-05: a bulk write of 257 TODOs crosses the 256 pipeline boundary and
    /// stores exactly what the one-by-one path stores, field for field.
    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn live_save_many_matches_the_one_by_one_path_across_batch_boundaries() {
        let repository = live_repository().await;
        let date = "2099-01-04";
        repository.delete_for_date(date).await.unwrap();

        let todos: Vec<Todo> = (1..=FETCH_BATCH as u32 + 1)
            .map(|priority| {
                Todo::new(
                    date,
                    &format!("Task {priority}"),
                    priority,
                    priority % 2 == 0,
                    "Work",
                )
                .unwrap()
            })
            .collect();

        for todo in &todos {
            repository.save(todo).await.unwrap();
        }
        let one_by_one = repository.list_for_date(date).await;

        repository.delete_for_date(date).await.unwrap();
        repository.save_many(&todos).await.unwrap();
        let bulk = repository.list_for_date(date).await;

        assert_eq!(bulk.len(), FETCH_BATCH + 1);
        assert_eq!(bulk, one_by_one);

        repository.delete_for_date(date).await.unwrap();
    }

    /// 015-05: an empty slice is a no-op that stores nothing.
    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn live_save_many_with_an_empty_slice_is_a_noop() {
        let repository = live_repository().await;
        let date = "2099-01-05";
        repository.delete_for_date(date).await.unwrap();

        repository.save_many(&[]).await.unwrap();

        assert!(repository.list_for_date(date).await.is_empty());
    }
}
