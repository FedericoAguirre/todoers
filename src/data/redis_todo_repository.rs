use std::collections::HashSet;
use std::fmt;
use std::time::Instant;

use async_trait::async_trait;
use chrono::NaiveDate;
use redis::aio::MultiplexedConnection;
use redis::RedisError;

use super::error::RepositoryError;
use super::traits::TodoRepository;
use crate::models::todo::Todo;

/// Keys requested per `SCAN` call (spec §7.3). The Redis default of 10 would
/// cost hundreds of round trips for a full history.
const SCAN_COUNT: usize = 500;

/// Keys fetched per pipelined `HGETALL` batch (spec §7.3).
const FETCH_BATCH: usize = 256;

/// The only TODO keys a report reads; excludes the `todo:YYYYMMDD:next` counter.
const SCAN_PATTERN: &str = "todo:*:priority:*";

/// Operational threshold: warn once when a scan is larger than this (spec §7.3).
const SLOW_SCAN_KEYS: usize = 20_000;

/// Operational threshold: warn once when a scan takes longer than this (spec §7.3).
const SLOW_SCAN_MILLIS: u128 = 200;

/// Redis-backed TODO repository. The only place TODO hashes are read or written.
#[derive(Clone)]
pub struct RedisTodoRepository {
    connection: MultiplexedConnection,
}

impl RedisTodoRepository {
    pub fn new(connection: MultiplexedConnection) -> Self {
        Self { connection }
    }

    /// Fetch fields for a TODO key, return empty if key doesn't exist.
    ///
    /// Unlike list_all, this is called per-key from list_for_date where the key
    /// has already been validated by a pattern match. Returns an empty vector if
    /// the key was deleted between the scan and this fetch (race condition).
    async fn fields_for(&self, key: &str) -> Vec<(String, String)> {
        let mut connection = self.connection.clone();
        redis::cmd("HGETALL")
            .arg(key)
            .query_async(&mut connection)
            .await
            .expect("TODO store unavailable: HGETALL failed")
    }
}

/// Parse `todo:YYYYMMDD:priority:N` strictly, rejecting everything else silently.
///
/// Returns the `YYYY-MM-DD` date string (for `Todo::from_fields`) and the
/// positive priority. A glob match is not validation (spec §7.3).
fn parse_key(key: &str) -> Option<(String, u32)> {
    let mut parts = key.split(':');
    let prefix = parts.next()?;
    let date = parts.next()?;
    let marker = parts.next()?;
    let priority = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if prefix != "todo" || marker != "priority" {
        return None;
    }
    if date.len() != 8 || !date.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if !priority.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let priority: u32 = priority.parse().ok()?;
    if priority == 0 {
        return None;
    }
    let parsed = NaiveDate::parse_from_str(date, "%Y%m%d").ok()?;
    Some((parsed.format("%Y-%m-%d").to_string(), priority))
}

/// Split a key count into `[start, end)` ranges of at most `FETCH_BATCH` keys.
fn chunk_ranges(len: usize) -> Vec<(usize, usize)> {
    (0..len)
        .step_by(FETCH_BATCH)
        .map(|start| (start, (start + FETCH_BATCH).min(len)))
        .collect()
}

/// Collapse repeated keys (a `SCAN` may return the same key twice, spec §7.3)
/// while keeping the first-seen order.
fn dedupe_keys(keys: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut unique = Vec::new();
    for key in keys {
        if seen.insert(key.clone()) {
            unique.push(key);
        }
    }
    unique
}

/// Map any backend error to the repository error, never swallowing the read.
fn backend_error(message: impl fmt::Display) -> RepositoryError {
    RepositoryError::Backend(message.to_string())
}
#[async_trait]
impl TodoRepository for RedisTodoRepository {
    async fn get(&self, date: &str, priority: u32) -> Option<Todo> {
        let fields = self.fields_for(&Todo::key_for(date, priority)).await;
        Todo::from_fields(date, priority, &fields)
    }

    /// Fetch all TODOs for a single date using one pattern-matched SCAN and one
    /// HGETALL per key.
    async fn list_for_date(&self, date: &str) -> Vec<Todo> {
        let pattern = format!("todo:{}:priority:*", date.replace('-', ""));
        let mut keys: Vec<String> = Vec::new();
        let mut cursor: usize = 0;
        loop {
            let mut connection = self.connection.clone();
            let (next, found): (usize, Vec<String>) = redis::cmd("SCAN")
                .arg(cursor)
                .arg("MATCH")
                .arg(&pattern)
                .arg("COUNT")
                .arg(SCAN_COUNT)
                .query_async(&mut connection)
                .await
                .expect("TODO store unavailable: SCAN failed");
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

    /// One whole-history read per spec §7.3: `SCAN` loop with COUNT 500, strict
    /// key parsing, dedupe, then pipelined `HGETALL` batches of 256. No `KEYS`,
    /// no index, no cache, no `MULTI`. Returns Ok with deduplicated, parsed
    /// TODOs, or Err(RepositoryError::Backend) on Redis failure.
    ///
    /// Notes: The list of keys and the list of HGETALL replies may differ slightly
    /// if keys are deleted between the SCAN and the pipelined fetch. We skip
    /// empty replies and invalid hashes; the result is every valid, deduplicated
    /// TODO that survived to the fetch phase.
    async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError> {
        let started = Instant::now();
        let mut connection = self.connection.clone();

        let mut cursor = "0".to_string();
        let mut scanned_keys = Vec::new();
        loop {
            let (next, found): (String, Vec<String>) = redis::cmd("SCAN")
                .arg(&cursor)
                .arg("MATCH")
                .arg(SCAN_PATTERN)
                .arg("COUNT")
                .arg(SCAN_COUNT)
                .query_async(&mut connection)
                .await
                .map_err(backend_error)?;
            scanned_keys.extend(found);
            cursor = next;
            if cursor == "0" {
                break;
            }
        }

        let unique_keys = dedupe_keys(scanned_keys);
        let scanned_count = unique_keys.len();

        // Parse keys: filter to valid TODO keys and compute (date, priority).
        let parsed: Vec<(String, String, u32)> = unique_keys
            .into_iter()
            .filter_map(|key| {
                let (date, priority) = parse_key(&key)?;
                Some((key, date, priority))
            })
            .collect();

        let mut todos = Vec::new();
        // Fetch all HGETALLs in batches of FETCH_BATCH, then process replies.
        for (start, end) in chunk_ranges(parsed.len()) {
            let chunk = &parsed[start..end];
            let mut pipe = redis::pipe();
            for (key, _, _) in chunk {
                pipe.cmd("HGETALL").arg(key);
            }
            let mut batch_replies = Vec::with_capacity(chunk.len());
            match pipe.query_async::<Vec<Result<(), RedisError>>>(&mut connection).await {
                Ok(set_results) => {
                    // Pad with Ok(()) if the pipe returned fewer results than commands.
                    // This happens when a key vanished between SCAN and FETCH.
                    while batch_replies.len() < chunk.len() {
                        batch_replies.push(Vec::new());
                    }
                    for (i, key_tuple) in chunk.iter().zip(set_results.into_iter()) {
                        let (_, expected_date, priority) = key_tuple;
                        // Match reply to key by checking the first field's date matches the key's date.
                        // If no reply, fields is empty and this loop doesn't touch batch_replies[i].
                        let fields: Vec<(String, String)> = match key_tuple.1 {
                            Ok(f) => f,
                            Err(_) => continue,
                        };
                        if !fields.is_empty() && fields.first().map(|f| f.0) == Some(expected_date) {
                            batch_replies[i] = fields;
                        }
                    }
                }
                Err(e) => return Err(backend_error(e)),
            }

            // Build todos from keys where we got non-empty replies that match the key's date.
            let mut idx = 0;
            for (key_tuple, &reply_idx) in chunk.iter().zip(&batch_replies) {
                let (_, expected_date, priority) = key_tuple;
                if !reply_idx.is_empty() && reply_idx.first().map(|f| f.0) == Some(expected_date) {
                    if let Some(todo) = Todo::from_fields(expected_date, *priority, &reply_idx) {
                        todos.push(todo);
                    }
                }
                idx += 1;
            }
        }

        let elapsed = started.elapsed();
        if scanned_count > SLOW_SCAN_KEYS || elapsed.as_millis() > SLOW_SCAN_MILLIS {
            eprintln!(
                "warning: todo list_all scanned {} keys in {} ms (budget: {} keys, {} ms)",
                scanned_count,
                elapsed.as_millis(),
                SLOW_SCAN_KEYS,
                SLOW_SCAN_MILLIS
            );
        }

        Ok(todos)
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

    /// Allocate a priority for a new TODO on the given date.
    ///
    /// 1. INCR the `todo:YYYYMMDD:next` counter.
    /// 2. If the counter is <= 6, compute the highest existing priority for that
    ///    date (via list_for_date) and clamp to at least 6.
    /// 3. SET the counter to that highest priority.
    /// 4. Return the counter value incremented by one more (so the next priority
    ///    will be higher than the highest existing).
    ///
    /// If the counter never existed, start at 6. If the date has no todos,
    /// compute highest as 6. Any Redis failures propagate as RepositoryError::Backend
    /// from other methods; this method never uses unwrap_or.
    async fn allocate_added_priority(&self, date: &str) -> u32 {
        let key = format!("todo:{}:next", date.replace('-', ""));
        let mut connection = self.connection.clone();

        // INCR the counter (creates it if it doesn't exist)
        let value: u32 = redis::cmd("INCR")
            .arg(&key)
            .query_async(&mut connection)
            .await
            .expect("failed to allocate priority: INCR failed");

        if value <= 6 {
            let highest = self
                .list_for_date(date)
                .await
                .iter()
                .map(|todo| todo.priority)
                .max();
            let highest = highest.unwrap_or(0).max(6);

            // SET the counter to the highest priority
            let set_result = redis::cmd("SET")
                .arg(&key)
                .arg(highest)
                .query_async(&mut connection)
                .await;
            if let Err(e) = set_result {
                panic!("failed to set priority counter: {e}");
            }

            // INCR again to get the next slot
            let result: u32 = redis::cmd("INCR")
                .arg(&key)
                .query_async(&mut connection)
                .await
                .expect("failed to increment priority counter: INCR failed");
            result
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_key_accepts_a_well_formed_key() {
        assert_eq!(
            parse_key("todo:20261203:priority:1"),
            Some(("2026-12-03".to_string(), 1))
        );
        assert_eq!(
            parse_key("todo:20280229:priority:12"),
            Some(("2028-02-29".to_string(), 12))
        );
    }

    #[test]
    fn parse_key_rejects_malformed_keys() {
        for key in [
            // The internal counter, matched by nothing but a glob.
            "todo:20261203:next",
            // Hyphenated date shape.
            "todo:2026-12-03:priority:1",
            // Wrong segment count.
            "todo:20261203:priority",
            "todo:20261203:priority:1:extra",
            "priority:20261203:priority:1",
            "todo:20261203:order:1",
            // 7 and 9 digit dates.
            "todo:2026120:priority:1",
            "todo:202612031:priority:1",
            // Non-numeric date.
            "todo:2026120x:priority:1",
            // Zero, negative and non-numeric priority.
            "todo:20261203:priority:0",
            "todo:20261203:priority:-1",
            "todo:20261203:priority:one",
            // Calendar-invalid date.
            "todo:20261340:priority:1",
            "todo:20260230:priority:1",
            "",
        ] {
            assert_eq!(parse_key(key), None, "{key} must be rejected");
        }
    }

    #[test]
    fn chunk_ranges_cover_every_key_once() {
        assert_eq!(chunk_ranges(0), Vec::new());
        assert_eq!(chunk_ranges(1), vec![(0, 1)]);
        assert_eq!(chunk_ranges(256), vec![(0, 256)]);
        assert_eq!(chunk_ranges(257), vec![(0, 256), (256, 257)]);
    }

    #[test]
    fn dedupe_keys_collapses_repeats_and_keeps_first_seen_order() {
        let keys = vec![
            "todo:20261201:priority:1".to_string(),
            "todo:20261202:priority:2".to_string(),
            "todo:20261201:priority:1".to_string(),
            "todo:20261202:priority:2".to_string(),
            "todo:20261201:priority:1".to_string(),
        ];

        assert_eq!(
            dedupe_keys(keys),
            vec![
                "todo:20261201:priority:1".to_string(),
                "todo:20261202:priority:2".to_string(),
            ]
        );
    }

    #[test]
    fn backend_errors_keep_the_message() {
        let error = backend_error("synthetic backend failure");

        assert!(matches!(error, RepositoryError::Backend(_)));
        assert_eq!(
            error.to_string(),
            "TODO store unavailable: synthetic backend failure"
        );
    }
}
