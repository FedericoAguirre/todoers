//! Handler seam between the reliable read loop and the SQLite analytical sink.
//!
//! Feature 021-02 changes the 020 handler contract from per-event ACK to
//! per-batch ACK. The handler buffers parsed events and malformed dead letters;
//! a checkpoint writes the whole buffer in one SQLite transaction and returns
//! the stream IDs that may now be ACKed. The read loop ACKs exactly those IDs
//! and never ACKs anything still buffered.
//!
//! The 10-second checkpoint interval bounds analytical freshness, not
//! correctness: correctness comes from commit-before-ACK plus idempotent
//! `INSERT OR IGNORE`. Do not "optimize" the ACK earlier.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use todo_domain::ChangeEvent;

use crate::store::{InsertStats, SqliteStore};

/// Hard buffer cap as a multiple of `CDC_BATCH_MAX`. When the buffer reaches
/// this size the read loop pauses `XREADGROUP` until a checkpoint succeeds;
/// pending entries in Redis are the durable buffer.
pub const BACKPRESSURE_MULTIPLIER: usize = 10;

/// Wall clock used for `ingested_at_ms` and the checkpoint timer. Injected so
/// unit tests can advance time deterministically.
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> i64;
}

impl<T: Clock + ?Sized> Clock for Arc<T> {
    fn now_ms(&self) -> i64 {
        (**self).now_ms()
    }
}

/// Production clock: Unix epoch milliseconds UTC.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0)
    }
}

/// Result of one successful checkpoint: the stream IDs committed (valid and
/// dead-letter entries, in stream order) and the insert statistics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheckpointOutcome {
    /// Entries written by this checkpoint, in buffer/stream order. Only these
    /// may be ACKed, and only after `checkpoint` returned `Ok`.
    pub acked_ids: Vec<String>,
    /// Total entries in the batch (valid events + dead letters).
    pub batch_size: usize,
    pub events: InsertStats,
    pub dead_letters: InsertStats,
    /// Wall time spent in the blocking SQLite transaction.
    pub duration_ms: u64,
}

/// The sink seam. The read loop feeds entries and asks when to checkpoint;
/// the handler owns the buffer and decides how to persist it.
#[allow(async_fn_in_trait)]
pub trait ChangeHandler {
    /// Buffer one successfully parsed event with its Redis stream entry ID.
    fn handle(&mut self, entry_id: &str, event: &ChangeEvent);

    /// Buffer one malformed entry for `todos_log_dead_letter`. It is committed
    /// in the same checkpoint transaction as valid events and ACKed with them.
    fn record_malformed(&mut self, entry_id: &str, raw_fields: String, reason: &str);

    /// Number of entries currently waiting in the buffer.
    fn buffered_len(&self) -> usize;

    /// True when the buffer reached `batch_max`, the checkpoint interval
    /// elapsed since the first buffered entry, or a shutdown flush is wanted.
    fn checkpoint_due(&self) -> bool;

    /// Milliseconds until the timer trigger fires; `None` when the buffer is
    /// empty, `Some(0)` when a checkpoint is already due.
    fn millis_until_checkpoint(&self) -> Option<u64>;

    /// How many more entries the handler can accept before backpressure kicks
    /// in. `0` means stop reading new entries from Redis.
    fn remaining_capacity(&self) -> usize;

    /// Commit the buffer in one transaction. On `Err` the buffer is retained
    /// intact and nothing may be ACKed; the caller retries later. An empty
    /// buffer performs no transaction and returns an empty outcome.
    async fn checkpoint(&mut self) -> Result<CheckpointOutcome, String>;
}

/// Structured log for a stream entry that failed schema validation (020
/// line kept). The entry is written to `todos_log_dead_letter` and ACKed with
/// the next committed checkpoint batch.
pub fn log_malformed(entry_id: &str, reason: &str) {
    println!("malformed_entry stream_id={entry_id} reason={reason:?} acked=true");
}

enum PendingEntry {
    Event {
        stream_id: String,
        event: ChangeEvent,
    },
    Malformed {
        stream_id: String,
        raw_fields: String,
        reason: String,
    },
}

impl PendingEntry {
    fn stream_id(&self) -> &str {
        match self {
            Self::Event { stream_id, .. } | Self::Malformed { stream_id, .. } => stream_id,
        }
    }
}

/// Batch checkpoint handler backed by [`SqliteStore`].
///
/// The store is shared behind a `Mutex` and only ever touched inside
/// `tokio::task::spawn_blocking`, so blocking SQLite work never occupies a
/// tokio worker thread and the read loop's `BLOCK`/signal handling stays
/// responsive.
pub struct SqliteHandler {
    store: Arc<Mutex<SqliteStore>>,
    clock: Box<dyn Clock>,
    checkpoint_interval_ms: u64,
    batch_max: usize,
    hard_cap: usize,
    entries: Vec<PendingEntry>,
    /// Timer starts when the first entry enters an empty buffer, not on a
    /// fixed wall-clock grid (an idle Pi must not checkpoint empty batches).
    buffer_started_at_ms: Option<i64>,
}

impl SqliteHandler {
    pub fn new<C: Clock + 'static>(
        store: SqliteStore,
        checkpoint_interval: Duration,
        batch_max: usize,
        clock: C,
    ) -> Self {
        assert!(batch_max > 0, "batch_max must be positive");
        Self {
            store: Arc::new(Mutex::new(store)),
            clock: Box::new(clock),
            checkpoint_interval_ms: checkpoint_interval.as_millis() as u64,
            batch_max,
            hard_cap: batch_max.saturating_mul(BACKPRESSURE_MULTIPLIER),
            entries: Vec::new(),
            buffer_started_at_ms: None,
        }
    }

    pub fn batch_max(&self) -> usize {
        self.batch_max
    }

    pub fn hard_cap(&self) -> usize {
        self.hard_cap
    }

    pub fn is_backpressured(&self) -> bool {
        self.remaining_capacity() == 0
    }

    fn push(&mut self, entry: PendingEntry) {
        if self.entries.is_empty() {
            self.buffer_started_at_ms = Some(self.clock.now_ms());
        }
        self.entries.push(entry);
    }
}

impl ChangeHandler for SqliteHandler {
    fn handle(&mut self, entry_id: &str, event: &ChangeEvent) {
        self.push(PendingEntry::Event {
            stream_id: entry_id.to_string(),
            event: event.clone(),
        });
    }

    fn record_malformed(&mut self, entry_id: &str, raw_fields: String, reason: &str) {
        self.push(PendingEntry::Malformed {
            stream_id: entry_id.to_string(),
            raw_fields,
            reason: reason.to_string(),
        });
    }

    fn buffered_len(&self) -> usize {
        self.entries.len()
    }

    fn checkpoint_due(&self) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        if self.entries.len() >= self.batch_max {
            return true;
        }
        self.millis_until_checkpoint() == Some(0)
    }

    fn millis_until_checkpoint(&self) -> Option<u64> {
        if self.entries.is_empty() {
            return None;
        }
        if self.entries.len() >= self.batch_max {
            return Some(0);
        }
        let started = self.buffer_started_at_ms?;
        let deadline = started.saturating_add(self.checkpoint_interval_ms as i64);
        let now = self.clock.now_ms();
        Some((deadline - now).max(0) as u64)
    }

    fn remaining_capacity(&self) -> usize {
        self.hard_cap.saturating_sub(self.entries.len())
    }

    async fn checkpoint(&mut self) -> Result<CheckpointOutcome, String> {
        if self.entries.is_empty() {
            return Ok(CheckpointOutcome::default());
        }

        // Snapshot the buffer; only clear it after the transaction commits so
        // a failed checkpoint leaves the buffer intact for retry.
        let mut events = Vec::new();
        let mut dead_letters = Vec::new();
        let mut acked_ids = Vec::with_capacity(self.entries.len());
        for entry in &self.entries {
            acked_ids.push(entry.stream_id().to_string());
            match entry {
                PendingEntry::Event { stream_id, event } => {
                    events.push((stream_id.clone(), event.clone()));
                }
                PendingEntry::Malformed {
                    stream_id,
                    raw_fields,
                    reason,
                } => {
                    dead_letters.push((stream_id.clone(), raw_fields.clone(), reason.clone()));
                }
            }
        }
        let batch_size = self.entries.len();
        let ingested_at_ms = self.clock.now_ms();
        let store = Arc::clone(&self.store);
        let started = Instant::now();

        let result = tokio::task::spawn_blocking(move || {
            let mut guard = store
                .lock()
                .map_err(|_| "SQLite store lock poisoned".to_string())?;
            guard
                .insert_checkpoint(&events, &dead_letters, ingested_at_ms)
                .map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| format!("SQLite checkpoint task failed: {error}"))?;

        let duration_ms = started.elapsed().as_millis() as u64;
        match result {
            Ok(stats) => {
                self.entries.clear();
                self.buffer_started_at_ms = None;
                Ok(CheckpointOutcome {
                    acked_ids,
                    batch_size,
                    events: stats.events,
                    dead_letters: stats.dead_letters,
                    duration_ms,
                })
            }
            Err(error) => Err(format!(
                "SQLite checkpoint failed with {batch_size} entries buffered: {error}"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

    use rusqlite::Connection;
    use todo_domain::{ChangeOp, ChangeSource};

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    struct TempDb {
        dir: PathBuf,
        path: PathBuf,
    }

    impl TempDb {
        fn new(label: &str) -> Self {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "todoers-cdc-handler-{label}-{}-{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let path = dir.join("todos_log.db");
            Self { dir, path }
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    struct FakeClock {
        now_ms: AtomicI64,
    }

    impl FakeClock {
        fn new(now_ms: i64) -> Arc<Self> {
            Arc::new(Self {
                now_ms: AtomicI64::new(now_ms),
            })
        }

        fn advance(&self, ms: i64) {
            self.now_ms.fetch_add(ms, Ordering::SeqCst);
        }
    }

    impl Clock for FakeClock {
        fn now_ms(&self) -> i64 {
            self.now_ms.load(Ordering::SeqCst)
        }
    }

    fn event(todo_id: u64, ts_ms: i64) -> ChangeEvent {
        ChangeEvent {
            ts_ms,
            op: ChangeOp::Updated,
            todo_id,
            date: "2026-12-29".to_string(),
            priority: 1,
            todo: format!("Task {todo_id}"),
            category: "Work".to_string(),
            is_done: false,
            time_minutes: 15,
            cloned_from: None,
            source: ChangeSource::App,
        }
    }

    fn handler(
        temp: &TempDb,
        interval_ms: u64,
        batch_max: usize,
        clock: Arc<FakeClock>,
    ) -> SqliteHandler {
        let store = SqliteStore::open(&temp.path).unwrap();
        SqliteHandler::new(store, Duration::from_millis(interval_ms), batch_max, clock)
    }

    fn count(path: &std::path::Path, table: &str) -> i64 {
        Connection::open(path)
            .unwrap()
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    }

    #[tokio::test]
    async fn checkpoint_triggers_at_batch_max_and_commits_in_stream_order() {
        let temp = TempDb::new("count");
        let clock = FakeClock::new(5_000);
        let mut handler = handler(&temp, 10_000, 2, Arc::clone(&clock));

        assert!(!handler.checkpoint_due());
        assert_eq!(handler.millis_until_checkpoint(), None);
        assert_eq!(handler.buffered_len(), 0);

        handler.handle("100-0", &event(1, 100));
        assert!(!handler.checkpoint_due());
        assert_eq!(handler.buffered_len(), 1);

        handler.handle("101-0", &event(2, 200));
        assert!(handler.checkpoint_due());
        assert_eq!(handler.millis_until_checkpoint(), Some(0));

        let outcome = handler.checkpoint().await.unwrap();
        assert_eq!(outcome.acked_ids, vec!["100-0", "101-0"]);
        assert_eq!(outcome.batch_size, 2);
        assert_eq!(
            outcome.events,
            InsertStats {
                inserted: 2,
                ignored: 0
            }
        );
        assert_eq!(outcome.dead_letters, InsertStats::default());
        assert_eq!(handler.buffered_len(), 0);
        assert!(!handler.checkpoint_due());

        let conn = Connection::open(&temp.path).unwrap();
        let ordered: Vec<(String, i64, i64)> = conn
            .prepare("SELECT stream_id, todo_id, ingested_at_ms FROM todos_log ORDER BY rowid")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            ordered,
            vec![
                ("100-0".to_string(), 1, 5_000),
                ("101-0".to_string(), 2, 5_000)
            ]
        );
    }

    #[tokio::test]
    async fn timer_starts_with_first_buffered_entry_and_resets_after_checkpoint() {
        let temp = TempDb::new("timer");
        let clock = FakeClock::new(1_000);
        let mut handler = handler(&temp, 10_000, 100, Arc::clone(&clock));

        handler.handle("100-0", &event(1, 100));
        assert_eq!(handler.millis_until_checkpoint(), Some(10_000));
        assert!(!handler.checkpoint_due());

        clock.advance(9_999);
        assert_eq!(handler.millis_until_checkpoint(), Some(1));
        assert!(!handler.checkpoint_due());

        clock.advance(1);
        assert_eq!(handler.millis_until_checkpoint(), Some(0));
        assert!(handler.checkpoint_due());

        handler.checkpoint().await.unwrap();
        assert_eq!(handler.millis_until_checkpoint(), None);

        // Not a fixed grid: the next timer starts when the next event arrives.
        clock.advance(5_000);
        handler.handle("101-0", &event(2, 200));
        assert_eq!(handler.millis_until_checkpoint(), Some(10_000));
        assert!(!handler.checkpoint_due());
        clock.advance(10_000);
        assert!(handler.checkpoint_due());
    }

    #[tokio::test]
    async fn batch_max_100_splits_250_events_into_100_100_50() {
        let temp = TempDb::new("sizes");
        let clock = FakeClock::new(1_000);
        let mut handler = handler(&temp, 600_000, 100, Arc::clone(&clock));
        let mut sizes = Vec::new();

        for index in 1..=250u64 {
            handler.handle(&format!("{index}-0"), &event(index, 1_000 + index as i64));
            if handler.checkpoint_due() {
                let outcome = handler.checkpoint().await.unwrap();
                sizes.push(outcome.batch_size);
                assert_eq!(outcome.events.inserted, outcome.batch_size);
            }
        }
        // Remaining partial batch committed by the timer/shutdown trigger.
        if handler.buffered_len() > 0 {
            let outcome = handler.checkpoint().await.unwrap();
            sizes.push(outcome.batch_size);
        }

        assert_eq!(sizes, vec![100, 100, 50]);
        assert_eq!(count(&temp.path, "todos_log"), 250);
    }

    #[tokio::test]
    async fn empty_checkpoint_does_no_write_and_returns_empty_outcome() {
        let temp = TempDb::new("empty");
        let clock = FakeClock::new(1_000);
        let mut handler = handler(&temp, 10_000, 100, Arc::clone(&clock));

        let outcome = handler.checkpoint().await.unwrap();
        assert_eq!(outcome, CheckpointOutcome::default());
        assert_eq!(count(&temp.path, "todos_log"), 0);
        assert_eq!(count(&temp.path, "todos_log_dead_letter"), 0);
    }

    #[tokio::test]
    async fn duplicate_stream_ids_are_absorbed_and_redelivered_ids_are_ackable() {
        let temp = TempDb::new("dup");
        let clock = FakeClock::new(1_000);
        let mut handler = handler(&temp, 10_000, 100, Arc::clone(&clock));

        handler.handle("100-0", &event(1, 100));
        handler.handle("101-0", &event(2, 200));
        let first = handler.checkpoint().await.unwrap();
        assert_eq!(
            first.events,
            InsertStats {
                inserted: 2,
                ignored: 0
            }
        );

        // Crash between commit and ACK: Redis redelivers the same IDs.
        handler.handle("100-0", &event(1, 100));
        handler.handle("101-0", &event(2, 200));
        let replay = handler.checkpoint().await.unwrap();
        assert_eq!(replay.acked_ids, vec!["100-0", "101-0"]);
        assert_eq!(
            replay.events,
            InsertStats {
                inserted: 0,
                ignored: 2
            }
        );
        assert_eq!(count(&temp.path, "todos_log"), 2);
    }

    #[tokio::test]
    async fn malformed_dead_letters_commit_in_the_same_checkpoint_as_valid_events() {
        let temp = TempDb::new("deadletter");
        let clock = FakeClock::new(2_500);
        let mut handler = handler(&temp, 10_000, 100, Arc::clone(&clock));

        handler.handle("100-0", &event(1, 100));
        handler.record_malformed(
            "101-0",
            "op=postponed\nv=1".to_string(),
            "unknown change op: postponed",
        );
        handler.handle("102-0", &event(2, 200));
        let outcome = handler.checkpoint().await.unwrap();

        assert_eq!(outcome.acked_ids, vec!["100-0", "101-0", "102-0"]);
        assert_eq!(outcome.batch_size, 3);
        assert_eq!(
            outcome.events,
            InsertStats {
                inserted: 2,
                ignored: 0
            }
        );
        assert_eq!(
            outcome.dead_letters,
            InsertStats {
                inserted: 1,
                ignored: 0
            }
        );
        assert_eq!(count(&temp.path, "todos_log"), 2);
        assert_eq!(count(&temp.path, "todos_log_dead_letter"), 1);

        let conn = Connection::open(&temp.path).unwrap();
        let row: (String, String, i64) = conn
            .query_row(
                "SELECT raw_fields, reason, ingested_at_ms FROM todos_log_dead_letter WHERE stream_id = '101-0'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            row,
            (
                "op=postponed\nv=1".to_string(),
                "unknown change op: postponed".to_string(),
                2_500
            )
        );

        // Duplicate dead letters are idempotent too.
        handler.record_malformed(
            "101-0",
            "op=postponed\nv=1".to_string(),
            "unknown change op: postponed",
        );
        let replay = handler.checkpoint().await.unwrap();
        assert_eq!(
            replay.dead_letters,
            InsertStats {
                inserted: 0,
                ignored: 1
            }
        );
        assert_eq!(count(&temp.path, "todos_log_dead_letter"), 1);
    }

    #[tokio::test]
    async fn checkpoint_failure_retains_buffer_and_retry_succeeds_without_duplicates() {
        let temp = TempDb::new("failure");
        let clock = FakeClock::new(7_000);
        let mut handler = handler(&temp, 10_000, 2, Arc::clone(&clock));

        handler.handle("100-0", &event(1, 100));
        handler.handle("101-0", &event(2, 200));
        assert!(handler.checkpoint_due());

        let admin = Connection::open(&temp.path).unwrap();
        admin
            .execute_batch(
                "CREATE TRIGGER fail_insert BEFORE INSERT ON todos_log
                 BEGIN SELECT RAISE(ABORT, 'simulated failure'); END;",
            )
            .unwrap();

        let error = handler.checkpoint().await.unwrap_err();
        assert!(error.contains("simulated failure"), "{error}");
        assert_eq!(handler.buffered_len(), 2);
        assert!(handler.checkpoint_due());
        assert_eq!(count(&temp.path, "todos_log"), 0);

        admin.execute_batch("DROP TRIGGER fail_insert;").unwrap();
        let outcome = handler.checkpoint().await.unwrap();
        assert_eq!(outcome.acked_ids, vec!["100-0", "101-0"]);
        assert_eq!(
            outcome.events,
            InsertStats {
                inserted: 2,
                ignored: 0
            }
        );
        assert_eq!(handler.buffered_len(), 0);
        assert_eq!(count(&temp.path, "todos_log"), 2);
    }

    #[tokio::test]
    async fn ingested_at_ms_is_the_clock_at_checkpoint_not_event_arrival() {
        let temp = TempDb::new("clock");
        let clock = FakeClock::new(1_000);
        let mut handler = handler(&temp, 10_000, 100, Arc::clone(&clock));
        handler.handle("100-0", &event(1, 100));
        clock.advance(500);
        handler.checkpoint().await.unwrap();

        let conn = Connection::open(&temp.path).unwrap();
        let ingested: i64 = conn
            .query_row(
                "SELECT ingested_at_ms FROM todos_log WHERE stream_id = '100-0'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(ingested, 1_500);
    }

    #[tokio::test]
    async fn backpressure_reports_remaining_capacity_until_hard_cap() {
        let temp = TempDb::new("backpressure");
        let clock = FakeClock::new(1_000);
        let mut handler = handler(&temp, 600_000, 2, Arc::clone(&clock));
        assert_eq!(handler.hard_cap(), 20);
        assert_eq!(handler.remaining_capacity(), 20);
        assert!(!handler.is_backpressured());

        for index in 1..=19u64 {
            handler.handle(&format!("{index}-0"), &event(index, index as i64));
        }
        assert_eq!(handler.remaining_capacity(), 1);
        assert!(!handler.is_backpressured());

        handler.handle("20-0", &event(20, 20));
        assert_eq!(handler.remaining_capacity(), 0);
        assert!(handler.is_backpressured());

        handler.checkpoint().await.unwrap();
        assert_eq!(handler.remaining_capacity(), 20);
        assert!(!handler.is_backpressured());
    }
}
