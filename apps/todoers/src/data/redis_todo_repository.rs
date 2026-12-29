use std::collections::HashSet;

use async_trait::async_trait;
use redis::aio::ConnectionManager;

use super::change_log::ID_SEQUENCE;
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
        // Stable identity (018-01): a TODO entering the store without an id
        // is allocated one from `todo:id:seq` on an internal clone; the
        // caller's value is not mutated through the trait signature.
        // `time_minutes` is preserved exactly, including 0.
        let mut stored = todo.clone();
        if stored.id.is_none() {
            let mut connection = self.connection.clone();
            let id: u64 = redis::cmd("INCR")
                .arg(ID_SEQUENCE)
                .query_async(&mut connection)
                .await
                .map_err(|error| format!("failed to allocate TODO id: {error}"))?;
            stored.id = Some(id);
        }
        stored.version = 1;
        let mut command = redis::cmd("HSET");
        command.arg(stored.key());
        for (field, value) in stored.to_fields() {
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
        // One INCRBY block for every TODO entering the store without an id
        // (018-01), never one round trip per TODO.
        let mut stored: Vec<Todo> = todos.to_vec();
        let missing: Vec<usize> = stored
            .iter()
            .enumerate()
            .filter(|(_, todo)| todo.id.is_none())
            .map(|(index, _)| index)
            .collect();
        let mut connection = self.connection.clone();
        if !missing.is_empty() {
            let last: u64 = redis::cmd("INCRBY")
                .arg(ID_SEQUENCE)
                .arg(missing.len())
                .query_async(&mut connection)
                .await
                .map_err(|error| format!("failed to allocate TODO ids: {error}"))?;
            let first = last + 1 - missing.len() as u64;
            for (offset, index) in missing.into_iter().enumerate() {
                stored[index].id = Some(first + offset as u64);
            }
        }
        for todo in stored.iter_mut() {
            todo.version = 1;
        }
        for chunk in stored.chunks(FETCH_BATCH) {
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

    /// One-time startup migration (017-01): write `time_minutes = 0` onto every
    /// TODO hash that lacks the field, then set the marker key. Existing values
    /// are never overwritten, so a crash before the marker only re-runs a
    /// migration that is safe to repeat.
    async fn backfill_minutes(&self) -> Result<(), String> {
        const MARKER: &str = "todo:time_minutes:backfill";

        let mut connection = self.connection.clone();
        let marker_exists: i64 = redis::cmd("EXISTS")
            .arg(MARKER)
            .query_async(&mut connection)
            .await
            .map_err(|error| format!("failed to read time_minutes marker: {error}"))?;
        if marker_exists != 0 {
            return Ok(());
        }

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
                .map_err(|error| {
                    format!("failed to scan TODOs for time_minutes backfill: {error}")
                })?;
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
            .map_err(|error| format!("failed to read TODOs for time_minutes backfill: {error}"))?;

        let mut missing: Vec<String> = Vec::new();
        for (key, fields) in keys.iter().zip(hashes) {
            let has_time = fields
                .iter()
                .any(|(field, value)| field == "time_minutes" && !value.trim().is_empty());
            if !has_time {
                missing.push(key.clone());
            }
        }

        for chunk in missing.chunks(FETCH_BATCH) {
            let mut pipe = redis::pipe();
            for key in chunk {
                pipe.cmd("HSET").arg(key).arg("time_minutes").arg("0");
            }
            pipe.query_async::<()>(&mut connection)
                .await
                .map_err(|error| format!("failed to backfill time_minutes: {error}"))?;
        }

        redis::cmd("SET")
            .arg(MARKER)
            .arg("1")
            .query_async::<()>(&mut connection)
            .await
            .map_err(|error| format!("failed to set time_minutes marker: {error}"))?;
        Ok(())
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
    /// so the development data in Database 1 is never touched. Holds the
    /// process-wide live-Redis lock until the returned guard is dropped.
    async fn live_repository() -> (tokio::sync::MutexGuard<'static, ()>, RedisTodoRepository) {
        let guard = crate::data::live_test_support::lock_live_redis().await;
        let config = crate::config::Config {
            redis_url: std::env::var("REDIS_TEST_URL")
                .unwrap_or_else(|_| "redis://127.0.0.1:6379".to_string()),
            redis_db: 15,
        };
        let connection = crate::data::redis_client::connect(&config)
            .await
            .expect("ignored live test requires a reachable Redis");
        (guard, RedisTodoRepository::new(connection))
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
        let (_guard, repository) = live_repository().await;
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
        let (_guard, repository) = live_repository().await;
        let date = "2099-01-02";
        repository.delete_for_date(date).await.unwrap();

        assert!(repository.list_for_date(date).await.is_empty());
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn live_pipelined_read_matches_sequential_read() {
        let (_guard, repository) = live_repository().await;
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
        let (_guard, repository) = live_repository().await;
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
        // Field for field identical except identity: overwritten TODOs' ids
        // are retired and never reused (018-01), so the bulk rewrite carries
        // fresh ids, all present and contiguous in allocation order.
        for (bulk_todo, single_todo) in bulk.iter().zip(&one_by_one) {
            assert_eq!(bulk_todo.date, single_todo.date);
            assert_eq!(bulk_todo.todo, single_todo.todo);
            assert_eq!(bulk_todo.priority, single_todo.priority);
            assert_eq!(bulk_todo.is_done, single_todo.is_done);
            assert_eq!(bulk_todo.time_minutes, single_todo.time_minutes);
            assert_ne!(bulk_todo.id, single_todo.id);
        }
        let ids: Vec<u64> = bulk.iter().filter_map(|todo| todo.id).collect();
        assert_eq!(ids.len(), bulk.len());
        assert!(ids.windows(2).all(|pair| pair[1] == pair[0] + 1));

        repository.delete_for_date(date).await.unwrap();
    }

    /// 015-05: an empty slice is a no-op that stores nothing.
    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn live_save_many_with_an_empty_slice_is_a_noop() {
        let (_guard, repository) = live_repository().await;
        let date = "2099-01-05";
        repository.delete_for_date(date).await.unwrap();

        repository.save_many(&[]).await.unwrap();

        assert!(repository.list_for_date(date).await.is_empty());
    }

    /// 017-01: `save` writes `time_minutes` and `list_for_date` reads it back;
    /// missing fields still parse as zero.
    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn live_time_minutes_round_trip_and_missing_field() {
        let (_guard, repository) = live_repository().await;
        let date = "2099-01-07";
        repository.delete_for_date(date).await.unwrap();

        let todo = Todo::new(date, "Timed", 1, false, "Work")
            .unwrap()
            .with_minutes(45);
        repository.save(&todo).await.unwrap();
        assert_eq!(repository.list_for_date(date).await[0].time_minutes, 45);

        // A legacy-shaped hash without the field reads as 0.
        let legacy = Todo::key_for(date, 2);
        let mut connection = repository.connection.clone();
        let _: () = redis::cmd("HSET")
            .arg(&legacy)
            .arg("date")
            .arg(date)
            .arg("todo")
            .arg("Legacy")
            .arg("priority")
            .arg("2")
            .arg("is_done")
            .arg("false")
            .arg("weekday")
            .arg("3")
            .arg("category")
            .arg("Work")
            .query_async(&mut connection)
            .await
            .unwrap();
        let rows = repository.list_for_date(date).await;
        let legacy_row = rows.iter().find(|row| row.priority == 2).unwrap();
        assert_eq!(legacy_row.time_minutes, 0);

        repository.delete_for_date(date).await.unwrap();
    }

    /// 017-01: legacy hashes gain `time_minutes=0`, an existing value is kept,
    /// the marker is set, and a second run does not touch the store.
    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn live_backfill_minutes_backfills_legacy_hashes_once() {
        let (_guard, repository) = live_repository().await;
        let mut connection = repository.connection.clone();
        let marker = "todo:time_minutes:backfill";
        let _: () = redis::cmd("DEL")
            .arg(marker)
            .query_async(&mut connection)
            .await
            .unwrap();

        let date = "2099-01-06";
        repository.delete_for_date(date).await.unwrap();

        // Legacy hash: no time_minutes field at all.
        let legacy = Todo::key_for(date, 1);
        let _: () = redis::cmd("HSET")
            .arg(&legacy)
            .arg("date")
            .arg(date)
            .arg("todo")
            .arg("Legacy")
            .arg("priority")
            .arg("1")
            .arg("is_done")
            .arg("false")
            .arg("weekday")
            .arg("3")
            .arg("category")
            .arg("Work")
            .query_async(&mut connection)
            .await
            .unwrap();
        // Already-migrated hash: a non-zero value must survive.
        let kept = Todo::key_for(date, 2);
        let _: () = redis::cmd("HSET")
            .arg(&kept)
            .arg("date")
            .arg(date)
            .arg("todo")
            .arg("Kept")
            .arg("priority")
            .arg("2")
            .arg("is_done")
            .arg("false")
            .arg("weekday")
            .arg("3")
            .arg("category")
            .arg("Work")
            .arg("time_minutes")
            .arg("45")
            .query_async(&mut connection)
            .await
            .unwrap();

        repository.backfill_minutes().await.unwrap();

        let legacy_fields: Vec<(String, String)> = redis::cmd("HGETALL")
            .arg(&legacy)
            .query_async(&mut connection)
            .await
            .unwrap();
        let legacy_minutes = legacy_fields
            .iter()
            .find(|(field, _)| field == "time_minutes")
            .map(|(_, value)| value.as_str());
        assert_eq!(legacy_minutes, Some("0"));

        let kept_fields: Vec<(String, String)> = redis::cmd("HGETALL")
            .arg(&kept)
            .query_async(&mut connection)
            .await
            .unwrap();
        let kept_minutes = kept_fields
            .iter()
            .find(|(field, _)| field == "time_minutes")
            .map(|(_, value)| value.as_str());
        assert_eq!(kept_minutes, Some("45"));

        let marker_exists: i64 = redis::cmd("EXISTS")
            .arg(marker)
            .query_async(&mut connection)
            .await
            .unwrap();
        assert_eq!(marker_exists, 1);

        // Second run is a no-op even if a new legacy-shaped hash appears.
        let late = Todo::key_for(date, 3);
        let _: () = redis::cmd("HSET")
            .arg(&late)
            .arg("date")
            .arg(date)
            .arg("todo")
            .arg("Late")
            .arg("priority")
            .arg("3")
            .arg("is_done")
            .arg("false")
            .arg("weekday")
            .arg("3")
            .arg("category")
            .arg("Work")
            .query_async(&mut connection)
            .await
            .unwrap();
        repository.backfill_minutes().await.unwrap();
        let late_fields: Vec<(String, String)> = redis::cmd("HGETALL")
            .arg(&late)
            .query_async(&mut connection)
            .await
            .unwrap();
        assert!(!late_fields.iter().any(|(field, _)| field == "time_minutes"));

        repository.delete_for_date(date).await.unwrap();
        let _: () = redis::cmd("DEL")
            .arg(marker)
            .query_async(&mut connection)
            .await
            .unwrap();
    }
}
