//! Redis Stream writer and change-log sinks for feature 018 (CDC).
//!
//! The writer's core contract is **atomic append-with-write**: the data
//! change and its `XADD` execute in one `MULTI`/`EXEC`
//! (`pipe().atomic()`), so there is no path where data changes without its
//! event or vice versa. This is the opposite contract from the non-atomic
//! `save_many` pipeline (015-05); where the two meet in the decorator, CDC
//! units are atomic.
//!
//! One honest limit of Redis `MULTI`: it guarantees isolation and
//! all-or-nothing queueing (a command that fails to queue aborts the whole
//! `EXEC`), but a runtime error mid-`EXEC` does not roll back earlier
//! commands. The writer therefore only queues commands that cannot fail at
//! runtime once inputs are validated (`HSET`/`DEL`/`XADD` on keys of known
//! type), and validation — including the strict `time_minutes` rule —
//! happens before anything is queued.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use redis::aio::ConnectionManager;

use super::change_event::{
    ChangeEvent, ChangeLogError, ChangeOp, ChangeSource, parse_time_minutes_strict,
};
use crate::models::todo::Todo;

/// The CDC event log stream.
pub const CHANGES_STREAM: &str = "todo:changes";
/// Stable-id allocator counter (`INCR`/`INCRBY`).
pub const ID_SEQUENCE: &str = "todo:id:seq";
/// Baseline migration done flag (018-04).
pub const BASELINE_MARKER: &str = "todo:changes:baseline";

/// Approximate trimming safety cap on `XADD` (retention decision, feature
/// index): bounds pathological growth, not a retention policy. At personal
/// volume this is years of history.
const STREAM_MAXLEN: usize = 100_000;
const SCAN_COUNT: usize = 500;
const BATCH: usize = 256;

/// In-memory change log for tests: the same event/id/baseline semantics as
/// the Redis sink, without a server. Dead code in the production binary,
/// where only the Redis sink is constructed.
#[allow(dead_code)]
#[derive(Clone, Default)]
pub struct MemoryChangeLog {
    events: Arc<Mutex<Vec<ChangeEvent>>>,
    next_id: Arc<Mutex<u64>>,
    baseline_done: Arc<Mutex<bool>>,
}

impl MemoryChangeLog {
    /// Snapshot of every recorded event, in append order.
    pub fn events(&self) -> Vec<ChangeEvent> {
        self.events.lock().unwrap().clone()
    }

    /// Test hook: inject an event bypassing construction validation, so
    /// read-path rejection of malformed stream entries can be proven.
    #[cfg(test)]
    pub fn inject(&self, event: ChangeEvent) {
        self.events.lock().unwrap().push(event);
    }
}

/// Where change events go. Production is Redis; tests use the memory sink
/// over `MemoryTodoRepository`, mirroring how `CachedTodoRepository` is
/// tested.
#[derive(Clone)]
pub enum ChangeLogSink {
    Redis(ConnectionManager),
    /// Test sink; never constructed by `main`.
    #[allow(dead_code)]
    Memory(MemoryChangeLog),
}

impl ChangeLogSink {
    /// Allocate `count` fresh stable ids in one counter operation
    /// (`INCRBY` on Redis), returning them in allocation order.
    pub async fn allocate_ids(&self, count: usize) -> Result<Vec<u64>, String> {
        if count == 0 {
            return Ok(Vec::new());
        }
        match self {
            Self::Redis(connection) => {
                let mut connection = connection.clone();
                let last: u64 = redis::cmd("INCRBY")
                    .arg(ID_SEQUENCE)
                    .arg(count)
                    .query_async(&mut connection)
                    .await
                    .map_err(|error| format!("failed to allocate TODO id: {error}"))?;
                let first = last + 1 - count as u64;
                Ok((first..=last).collect())
            }
            Self::Memory(memory) => {
                let mut next = memory.next_id.lock().unwrap();
                let first = *next + 1;
                *next += count as u64;
                Ok((first..=*next).collect())
            }
        }
    }

    /// Append events to the memory sink. Redis appends go through the
    /// atomic unit instead (`queue_event` + `execute_atomic`).
    pub fn append_events(&self, events: &[ChangeEvent]) {
        if let Self::Memory(memory) = self {
            memory.events.lock().unwrap().extend(events.iter().cloned());
        }
    }

    /// Read the whole log in stream order. A malformed entry — including a
    /// missing/invalid `time_minutes` — is `InvalidEvent`, never a zero.
    pub async fn list_changes(&self) -> Result<Vec<ChangeEvent>, ChangeLogError> {
        match self {
            Self::Memory(memory) => Ok(memory.events()),
            Self::Redis(connection) => {
                let mut connection = connection.clone();
                let entries: Vec<(String, Vec<(String, String)>)> = redis::cmd("XRANGE")
                    .arg(CHANGES_STREAM)
                    .arg("-")
                    .arg("+")
                    .query_async(&mut connection)
                    .await
                    .map_err(|error| ChangeLogError::Backend(error.to_string()))?;
                entries
                    .iter()
                    .map(|(_, fields)| ChangeEvent::from_fields(fields))
                    .collect()
            }
        }
    }

    /// Whether the baseline migration already ran (memory sink only; the
    /// Redis marker is checked inside `run_redis_baseline`).
    pub fn memory_baseline_done(&self) -> bool {
        match self {
            Self::Memory(memory) => *memory.baseline_done.lock().unwrap(),
            Self::Redis(_) => false,
        }
    }

    pub fn mark_memory_baseline_done(&self) {
        if let Self::Memory(memory) = self {
            *memory.baseline_done.lock().unwrap() = true;
        }
    }
}

/// Queue one `XADD` (with the `MAXLEN ~` safety cap) into an atomic unit.
pub fn queue_event(pipe: &mut redis::Pipeline, event: &ChangeEvent) {
    pipe.cmd("XADD")
        .arg(CHANGES_STREAM)
        .arg("MAXLEN")
        .arg("~")
        .arg(STREAM_MAXLEN)
        .arg("*");
    for (field, value) in event.to_fields() {
        pipe.arg(field).arg(value);
    }
}

/// Execute one atomic unit (data writes + events) on Redis. Any failure
/// leaves the caller with the repository error and no partial event: the
/// unit either queues and executes whole, or not at all.
pub async fn execute_atomic(
    connection: &ConnectionManager,
    pipe: redis::Pipeline,
) -> Result<(), String> {
    let mut connection = connection.clone();
    pipe.query_async::<()>(&mut connection)
        .await
        .map_err(|error| format!("failed to write TODO change: {error}"))
}

/// One-time CDC baseline against Redis (018-04).
///
/// Scans every TODO hash, validates `time_minutes` strictly on the raw
/// fields (the tolerant model parse would hide a malformed value), assigns
/// stable ids to hashes that lack one, stamps `version=1`, and appends one
/// `baseline` event per TODO carrying its current state — including its
/// recorded `time_minutes`. The 017 minutes backfill must run first; a hash
/// still missing a valid `time_minutes` aborts the migration before anything
/// is written. The marker is set only after every TODO is processed, so a
/// crash re-runs safely: ids stay stable and duplicate baseline events are
/// identical in state (consumers deduplicate by first occurrence).
pub async fn run_redis_baseline(connection: &ConnectionManager, ts_ms: i64) -> Result<(), String> {
    let mut connection = connection.clone();
    let marker_exists: i64 = redis::cmd("EXISTS")
        .arg(BASELINE_MARKER)
        .query_async(&mut connection)
        .await
        .map_err(|error| format!("failed to read CDC baseline marker: {error}"))?;
    if marker_exists != 0 {
        return Ok(());
    }

    // Scan every TODO slot key, same discipline as `list_all`.
    let mut seen: HashSet<String> = HashSet::new();
    let mut keys: Vec<String> = Vec::new();
    let mut cursor = 0_u64;
    loop {
        let (next, found): (u64, Vec<String>) = redis::cmd("SCAN")
            .arg(cursor)
            .arg("MATCH")
            .arg("todo:*:priority:*")
            .arg("COUNT")
            .arg(SCAN_COUNT)
            .query_async(&mut connection)
            .await
            .map_err(|error| format!("failed to scan TODOs for CDC baseline: {error}"))?;
        for key in found {
            if seen.insert(key.clone()) {
                keys.push(key);
            }
        }
        cursor = next;
        if cursor == 0 {
            break;
        }
    }
    keys.sort();

    // Fetch raw hashes; strict validation needs the stored fields, not the
    // tolerant model parse.
    let mut hashes: Vec<Vec<(String, String)>> = Vec::with_capacity(keys.len());
    for chunk in keys.chunks(BATCH) {
        let mut pipe = redis::pipe();
        for key in chunk {
            pipe.cmd("HGETALL").arg(key);
        }
        let batch: Vec<Vec<(String, String)>> = pipe
            .query_async(&mut connection)
            .await
            .map_err(|error| format!("failed to read TODOs for CDC baseline: {error}"))?;
        hashes.extend(batch);
    }

    // Validate everything before writing anything: no partial baseline.
    let mut todos: Vec<Todo> = Vec::new();
    for (key, fields) in keys.iter().zip(&hashes) {
        if fields.is_empty() {
            continue;
        }
        let raw_minutes = fields
            .iter()
            .find(|(field, _)| field == "time_minutes")
            .map(|(_, value)| value.as_str());
        let time_minutes = parse_time_minutes_strict(raw_minutes).map_err(|error| {
            format!("CDC baseline aborted, {key} has no valid time_minutes: {error}")
        })?;
        let (date, priority) = parse_slot_key(key)
            .ok_or_else(|| format!("CDC baseline aborted, malformed TODO key: {key}"))?;
        let mut todo = Todo::from_fields(&date, priority, fields)
            .ok_or_else(|| format!("CDC baseline aborted, unreadable TODO hash: {key}"))?;
        todo.time_minutes = time_minutes;
        todos.push(todo);
    }

    // Allocate ids for the backlog in one INCRBY block.
    let missing = todos.iter().filter(|todo| todo.id.is_none()).count();
    if missing > 0 {
        let last: u64 = redis::cmd("INCRBY")
            .arg(ID_SEQUENCE)
            .arg(missing)
            .query_async(&mut connection)
            .await
            .map_err(|error| format!("failed to allocate TODO ids for CDC baseline: {error}"))?;
        let first = last + 1 - missing as u64;
        for (offset, todo) in todos
            .iter_mut()
            .filter(|todo| todo.id.is_none())
            .enumerate()
        {
            todo.id = Some(first + offset as u64);
        }
    }

    // Hash identity stamps + baseline events, atomic per batch chunk.
    // Baseline `ts` is migration time, never presented as creation time.
    for chunk in todos.chunks(BATCH) {
        let mut pipe = redis::pipe();
        pipe.atomic();
        for todo in chunk {
            pipe.cmd("HSET")
                .arg(todo.key())
                .arg("id")
                .arg(todo.id.unwrap_or_default())
                .arg("version")
                .arg(1);
            let event =
                ChangeEvent::from_todo(ChangeOp::Baseline, todo, ts_ms, ChangeSource::App, None)?;
            queue_event(&mut pipe, &event);
        }
        pipe.query_async::<()>(&mut connection)
            .await
            .map_err(|error| format!("failed to write CDC baseline: {error}"))?;
    }

    redis::cmd("SET")
        .arg(BASELINE_MARKER)
        .arg("1")
        .query_async::<()>(&mut connection)
        .await
        .map_err(|error| format!("failed to set CDC baseline marker: {error}"))?;
    Ok(())
}

/// Parse `todo:YYYYMMDD:priority:N` into `(YYYY-MM-DD, N)`.
fn parse_slot_key(key: &str) -> Option<(String, u32)> {
    let mut parts = key.split(':');
    if parts.next()? != "todo" {
        return None;
    }
    let compact = parts.next()?;
    if parts.next()? != "priority" {
        return None;
    }
    let priority: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || compact.len() != 8 || priority == 0 {
        return None;
    }
    Some((
        format!("{}-{}-{}", &compact[0..4], &compact[4..6], &compact[6..8]),
        priority,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(todo_id: u64, time_minutes: u32) -> ChangeEvent {
        ChangeEvent {
            ts_ms: 1_766_000_000_000,
            op: ChangeOp::Created,
            todo_id,
            date: "2026-12-16".to_string(),
            priority: 1,
            todo: "Task".to_string(),
            category: "Work".to_string(),
            is_done: false,
            time_minutes,
            cloned_from: None,
            source: ChangeSource::App,
        }
    }

    #[tokio::test]
    async fn memory_sink_allocates_increasing_ids_and_keeps_order() {
        let sink = ChangeLogSink::Memory(MemoryChangeLog::default());
        assert_eq!(sink.allocate_ids(3).await.unwrap(), vec![1, 2, 3]);
        assert_eq!(sink.allocate_ids(1).await.unwrap(), vec![4]);
        sink.append_events(&[event(1, 0), event(2, 45)]);
        let changes = sink.list_changes().await.unwrap();
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[1].time_minutes, 45);
    }

    /// Uses `REDIS_TEST_URL` (default `redis://127.0.0.1:6379`) on Database 14
    /// — one below the repository tests' Database 15, because baseline scans
    /// the whole store and the stream/marker keys are global. Flushes first.
    /// The CDC live tests share global keys (stream, marker, id sequence)
    /// and flush their database, so they must not run concurrently.
    static LIVE_LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();

    async fn live_sink() -> (
        tokio::sync::MutexGuard<'static, ()>,
        ConnectionManager,
        ChangeLogSink,
    ) {
        let guard = LIVE_LOCK
            .get_or_init(|| tokio::sync::Mutex::new(()))
            .lock()
            .await;
        let config = crate::config::Config {
            redis_url: std::env::var("REDIS_TEST_URL")
                .unwrap_or_else(|_| "redis://127.0.0.1:6379".to_string()),
            redis_db: 14,
        };
        let connection = crate::data::redis_client::connect(&config)
            .await
            .expect("ignored live test requires a reachable Redis");
        let mut flush = connection.clone();
        let _: () = redis::cmd("FLUSHDB").query_async(&mut flush).await.unwrap();
        (guard, connection.clone(), ChangeLogSink::Redis(connection))
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn live_append_reads_back_exact_fields_in_order() {
        let (_guard, connection, sink) = live_sink().await;
        let mut pipe = redis::pipe();
        pipe.atomic();
        queue_event(&mut pipe, &event(1, 0));
        queue_event(&mut pipe, &event(2, 45));
        execute_atomic(&connection, pipe).await.unwrap();

        let changes = sink.list_changes().await.unwrap();
        assert_eq!(changes, vec![event(1, 0), event(2, 45)]);
    }

    /// Atomicity: a unit containing a command that cannot queue aborts the
    /// whole EXEC — neither the data key nor the stream entry is left behind.
    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn live_atomic_unit_with_failing_command_writes_nothing() {
        let (_guard, connection, sink) = live_sink().await;
        let mut pipe = redis::pipe();
        pipe.atomic();
        pipe.cmd("HSET")
            .arg("todo:20990101:priority:1")
            .arg("todo")
            .arg("x");
        queue_event(&mut pipe, &event(1, 0));
        // Wrong arity: fails to queue inside MULTI, aborting the EXEC.
        pipe.cmd("HSET").arg("only-a-key");
        assert!(execute_atomic(&connection, pipe).await.is_err());

        let mut check = connection.clone();
        let exists: i64 = redis::cmd("EXISTS")
            .arg("todo:20990101:priority:1")
            .query_async(&mut check)
            .await
            .unwrap();
        assert_eq!(exists, 0);
        assert!(sink.list_changes().await.unwrap().is_empty());
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn live_baseline_assigns_ids_events_and_marker_once() {
        let (_guard, connection, sink) = live_sink().await;
        let mut seed = connection.clone();
        // Legacy hash: no id/version, minutes present. And one with 0.
        for (key, minutes) in [
            ("todo:20990101:priority:1", "45"),
            ("todo:20990101:priority:2", "0"),
        ] {
            let _: () = redis::cmd("HSET")
                .arg(key)
                .arg("date")
                .arg("2099-01-01")
                .arg("todo")
                .arg("Legacy")
                .arg("priority")
                .arg(key.rsplit(':').next().unwrap())
                .arg("is_done")
                .arg("false")
                .arg("weekday")
                .arg("4")
                .arg("category")
                .arg("Work")
                .arg("time_minutes")
                .arg(minutes)
                .query_async(&mut seed)
                .await
                .unwrap();
        }

        run_redis_baseline(&connection, 1_766_000_000_000)
            .await
            .unwrap();
        let changes = sink.list_changes().await.unwrap();
        assert_eq!(changes.len(), 2);
        assert!(changes.iter().all(|e| e.op == ChangeOp::Baseline));
        assert_eq!(changes[0].time_minutes, 45);
        assert_eq!(changes[1].time_minutes, 0);
        assert_ne!(changes[0].todo_id, changes[1].todo_id);

        // Second run: marker present, nothing new.
        run_redis_baseline(&connection, 1_766_000_100_000)
            .await
            .unwrap();
        assert_eq!(sink.list_changes().await.unwrap().len(), 2);
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn live_baseline_aborts_on_missing_time_minutes() {
        let (_guard, connection, sink) = live_sink().await;
        let mut seed = connection.clone();
        let _: () = redis::cmd("HSET")
            .arg("todo:20990101:priority:1")
            .arg("date")
            .arg("2099-01-01")
            .arg("todo")
            .arg("Legacy")
            .arg("priority")
            .arg("1")
            .arg("is_done")
            .arg("false")
            .arg("weekday")
            .arg("4")
            .arg("category")
            .arg("Work")
            .query_async(&mut seed)
            .await
            .unwrap();

        assert!(run_redis_baseline(&connection, 0).await.is_err());
        assert!(sink.list_changes().await.unwrap().is_empty());
        let marker: i64 = redis::cmd("EXISTS")
            .arg(BASELINE_MARKER)
            .query_async(&mut seed)
            .await
            .unwrap();
        assert_eq!(marker, 0);
    }
}
