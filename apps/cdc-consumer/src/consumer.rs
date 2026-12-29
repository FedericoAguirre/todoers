//! Reliable consumer-group read loop for `todo:changes`.
//!
//! Contract (features 020 + 021-02): at-least-once delivery with **batch ACK**.
//! The consumer never modifies TODO data or appends stream entries; its only
//! Redis writes are consumer group bookkeeping (`XGROUP` on startup and
//! `XACK` after a checkpoint commits). Order follows Redis stream IDs; event
//! timestamps are for duration analysis.
//!
//! Correctness rule: a checkpoint commits the batch in one SQLite transaction
//! and only then are exactly those stream IDs ACKed. The 10-second checkpoint
//! bounds analytical freshness, not correctness: correctness comes from
//! commit-before-ACK plus idempotent `INSERT OR IGNORE`. Never move the ACK
//! before the commit.

use std::collections::VecDeque;
use std::time::Duration;

use redis::aio::{ConnectionManager, ConnectionManagerConfig};
use redis::streams::{StreamId, StreamReadReply};
use todo_domain::ChangeEvent;
use tokio::sync::watch;

use crate::config::{CONSUMER_GROUP, Config};
use crate::handler::{ChangeHandler, CheckpointOutcome, log_malformed};

/// Longest a single Redis connection attempt may take before failing. Same
/// bounded reconnect posture as the web app.
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(2);

/// Short pause after a failed checkpoint or a transient read error, so the
/// loop does not spin. Buffered entries stay pending in Redis.
const ERROR_BACKOFF: Duration = Duration::from_millis(500);

/// Counters returned when the read loop stops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConsumerCounters {
    /// Valid entries committed and ACKed in a batch checkpoint.
    pub processed: usize,
    /// Malformed entries dead-lettered and ACKed in a batch checkpoint.
    pub malformed: usize,
    /// Failed checkpoint attempts; buffered entries stay pending and retained.
    pub failed: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CommitResult {
    Committed,
    Failed,
}

/// Parse result for one stream entry, kept separate so poison-entry
/// classification is unit-testable without Redis.
pub fn classify_entry(fields: &[(String, String)]) -> Result<ChangeEvent, String> {
    ChangeEvent::from_fields(fields).map_err(|error| error.to_string())
}

/// Consumer-group reader. `connect` validates Redis reachability at startup,
/// mirroring the web app; the loop then relies on `ConnectionManager` to
/// reconnect after transient failures.
pub struct Consumer {
    config: Config,
    connection: ConnectionManager,
}

impl Consumer {
    pub async fn connect(config: Config) -> Result<Self, String> {
        let connection = connect_redis(&config).await?;
        Ok(Self { config, connection })
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Create the group at `CDC_START_ID` if it does not exist yet. An
    /// existing group (`BUSYGROUP`) is success: the group's cursor is kept.
    pub async fn ensure_group(&self) -> Result<(), String> {
        let mut connection = self.connection.clone();
        let result: redis::RedisResult<()> = redis::cmd("XGROUP")
            .arg("CREATE")
            .arg(&self.config.stream_key)
            .arg(CONSUMER_GROUP)
            .arg(&self.config.start_id)
            .arg("MKSTREAM")
            .query_async(&mut connection)
            .await;
        match result {
            Ok(()) => Ok(()),
            Err(error)
                if error.code() == Some("BUSYGROUP") || error.to_string().contains("BUSYGROUP") =>
            {
                Ok(())
            }
            Err(error) => Err(format!(
                "cannot create consumer group {CONSUMER_GROUP} on {}: {error}",
                self.config.stream_key
            )),
        }
    }

    /// Run until shutdown: drain this consumer's pending entries first, then
    /// read new entries (`>`) with `BLOCK`. Entries are buffered by the
    /// handler and persisted in batch checkpoints; every successful checkpoint
    /// ACKs exactly its committed stream IDs. A partial buffer is checkpointed
    /// before returning.
    pub async fn run<H: ChangeHandler>(
        &mut self,
        handler: &mut H,
        mut shutdown: watch::Receiver<bool>,
    ) -> Result<ConsumerCounters, String> {
        self.ensure_group().await?;
        let mut counters = ConsumerCounters::default();
        let mut deferred: VecDeque<StreamId> = VecDeque::new();
        let mut reading_pending = true;
        // Pending entries stay in the PEL until the batch checkpoint ACKs
        // them, so reading ID "0" again would return the entries already
        // buffered in memory. Page through the PEL with an explicit cursor
        // until it is exhausted, then switch to new entries (`>`).
        let mut pending_cursor = "0".to_string();

        while !*shutdown.borrow() {
            // Retry a due checkpoint (size or timer trigger) before consuming
            // anything else. On failure the buffer stays intact and nothing is
            // ACKed; back off and retry until it succeeds.
            if handler.checkpoint_due() {
                match self.commit_checkpoint(handler, &mut counters).await? {
                    CommitResult::Committed => continue,
                    CommitResult::Failed => {
                        sleep_or_shutdown(ERROR_BACKOFF, &mut shutdown).await;
                        continue;
                    }
                }
            }

            // Feed one already-delivered entry into the buffer at a time so a
            // size trigger checkpoints as soon as CDC_BATCH_MAX is reached.
            if let Some(entry) = deferred.pop_front() {
                ingest_entry(&entry, handler);
                continue;
            }

            // Backpressure: at the hard cap, stop reading new entries until a
            // checkpoint succeeds. Pending entries in Redis are the durable
            // buffer. (The cap is a multiple of batch_max, so the due check
            // above normally handles this first.)
            let capacity = handler.remaining_capacity();
            if capacity == 0 {
                sleep_or_shutdown(ERROR_BACKOFF, &mut shutdown).await;
                continue;
            }
            let count = self.config.batch_size.min(capacity);

            if reading_pending {
                // Pending recovery first: XREADGROUP with a history ID returns
                // only this consumer's un-ACKed entries with a larger ID,
                // resuming a crash mid-batch without re-reading buffered ones.
                let entries = match self.read_group(&pending_cursor, None, count).await {
                    Ok(entries) => entries,
                    Err(error) => {
                        eprintln!("cdc-consumer read error: {error}");
                        sleep_or_shutdown(ERROR_BACKOFF, &mut shutdown).await;
                        continue;
                    }
                };
                if entries.is_empty() {
                    reading_pending = false;
                    continue;
                }
                if let Some(last) = entries.last() {
                    pending_cursor = last.id.clone();
                }
                deferred.extend(entries);
                continue;
            }

            // Bound the blocking read by the checkpoint deadline so a trickle
            // of events (or an idle stream with a partial buffer) checkpoints
            // within CDC_CHECKPOINT_SECS of the first buffered entry.
            let block_ms = match handler.millis_until_checkpoint() {
                Some(ms) => {
                    let timer_ms = usize::try_from(ms).unwrap_or(usize::MAX).max(1);
                    self.config.block_ms.min(timer_ms)
                }
                None => self.config.block_ms,
            };

            let entries = tokio::select! {
                biased;
                changed = shutdown.changed() => {
                    if changed.is_err() {
                        // Sender dropped without a signal should not spin.
                        break;
                    }
                    continue;
                }
                result = self.read_group(">", Some(block_ms), count) => {
                    match result {
                        Ok(entries) => entries,
                        Err(error) => {
                            eprintln!("cdc-consumer read error: {error}");
                            sleep_or_shutdown(ERROR_BACKOFF, &mut shutdown).await;
                            continue;
                        }
                    }
                }
            };
            if entries.is_empty() {
                continue;
            }
            deferred.extend(entries);
        }

        // Entries already delivered by XREADGROUP but not yet moved into the
        // handler buffer join the shutdown flush; they are pending in Redis,
        // so this avoids waiting for a restart to persist them.
        while let Some(entry) = deferred.pop_front() {
            ingest_entry(&entry, handler);
        }

        // Graceful shutdown: commit the partial batch (if any) and ACK only
        // after the commit succeeds. A failed flush leaves entries pending in
        // Redis for the next start and is reported as an error.
        if handler.buffered_len() > 0 {
            match self.commit_checkpoint(handler, &mut counters).await? {
                CommitResult::Committed => {}
                CommitResult::Failed => {
                    return Err(format!(
                        "shutdown checkpoint failed with {} buffered entries; entries remain pending",
                        handler.buffered_len()
                    ));
                }
            }
        }

        Ok(counters)
    }

    async fn read_group(
        &self,
        id: &str,
        block_ms: Option<usize>,
        count: usize,
    ) -> Result<Vec<StreamId>, String> {
        let mut connection = self.connection.clone();
        let mut command = redis::cmd("XREADGROUP");
        command
            .arg("GROUP")
            .arg(CONSUMER_GROUP)
            .arg(&self.config.consumer_name)
            .arg("COUNT")
            .arg(count.max(1));
        if let Some(block_ms) = block_ms {
            command.arg("BLOCK").arg(block_ms);
        }
        command.arg("STREAMS").arg(&self.config.stream_key).arg(id);
        let reply: Option<StreamReadReply> =
            command
                .query_async(&mut connection)
                .await
                .map_err(|error| {
                    format!(
                        "XREADGROUP on {} ({id}) failed: {error}",
                        self.config.stream_key
                    )
                })?;
        Ok(reply
            .map(|reply| {
                reply
                    .keys
                    .into_iter()
                    .flat_map(|key| key.ids)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default())
    }

    async fn ack_many(&self, entry_ids: &[String]) -> Result<(), String> {
        if entry_ids.is_empty() {
            return Ok(());
        }
        let mut connection = self.connection.clone();
        let mut command = redis::cmd("XACK");
        command
            .arg(&self.config.stream_key)
            .arg(CONSUMER_GROUP)
            .arg(entry_ids);
        let _: i64 = command
            .query_async(&mut connection)
            .await
            .map_err(|error| format!("XACK {:?} failed: {error}", entry_ids))?;
        Ok(())
    }

    /// Commit the handler buffer and then ACK exactly its stream IDs. A
    /// checkpoint error retains the buffer and ACKs nothing; an ACK error is
    /// fatal because committed entries would otherwise stay pending until a
    /// restart (where idempotent inserts absorb the redelivery).
    async fn commit_checkpoint<H: ChangeHandler>(
        &self,
        handler: &mut H,
        counters: &mut ConsumerCounters,
    ) -> Result<CommitResult, String> {
        let outcome: CheckpointOutcome = match handler.checkpoint().await {
            Ok(outcome) => outcome,
            Err(error) => {
                eprintln!(
                    "checkpoint_failed buffered={} error={:?} acked=false",
                    handler.buffered_len(),
                    error
                );
                counters.failed += 1;
                return Ok(CommitResult::Failed);
            }
        };

        if outcome.batch_size == 0 {
            return Ok(CommitResult::Committed);
        }

        println!(
            "checkpoint batch_size={} inserted={} duplicates={} dead_letters={} dead_letter_duplicates={} duration_ms={}",
            outcome.batch_size,
            outcome.events.inserted,
            outcome.events.ignored,
            outcome.dead_letters.inserted + outcome.dead_letters.ignored,
            outcome.dead_letters.ignored,
            outcome.duration_ms,
        );

        // ACK never precedes the SQLite commit above.
        self.ack_many(&outcome.acked_ids).await?;
        counters.processed += outcome.events.inserted + outcome.events.ignored;
        counters.malformed += outcome.dead_letters.inserted + outcome.dead_letters.ignored;
        Ok(CommitResult::Committed)
    }
}

/// Classify one stream entry and hand it to the handler: valid events buffer
/// normally, malformed entries keep the 020 structured log line and buffer a
/// dead letter (raw fields + reason) committed with the batch.
fn ingest_entry<H: ChangeHandler>(entry: &StreamId, handler: &mut H) {
    match fields_from_entry(entry) {
        Ok(fields) => match classify_entry(&fields) {
            Ok(event) => handler.handle(&entry.id, &event),
            Err(reason) => {
                log_malformed(&entry.id, &reason);
                handler.record_malformed(&entry.id, format_raw_fields(&fields), &reason);
            }
        },
        Err(reason) => {
            log_malformed(&entry.id, &reason);
            handler.record_malformed(&entry.id, raw_fields_from_entry(entry), &reason);
        }
    }
}

fn format_raw_fields(fields: &[(String, String)]) -> String {
    fields
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn raw_fields_from_entry(entry: &StreamId) -> String {
    let mut fields: Vec<(String, String)> = entry
        .map
        .iter()
        .map(|(name, value)| {
            let text =
                redis::from_redis_value::<String>(value).unwrap_or_else(|_| format!("{value:?}"));
            (name.clone(), text)
        })
        .collect();
    fields.sort_by(|left, right| left.0.cmp(&right.0));
    format_raw_fields(&fields)
}

fn fields_from_entry(entry: &StreamId) -> Result<Vec<(String, String)>, String> {
    let mut fields = Vec::with_capacity(entry.map.len());
    for (name, value) in &entry.map {
        let text: String = redis::from_redis_value(value)
            .map_err(|error| format!("field {name:?} is not a string: {error}"))?;
        fields.push((name.clone(), text));
    }
    fields.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(fields)
}

async fn sleep_or_shutdown(duration: Duration, shutdown: &mut watch::Receiver<bool>) {
    if *shutdown.borrow() {
        return;
    }
    tokio::select! {
        _ = tokio::time::sleep(duration) => {}
        _ = shutdown.changed() => {}
    }
}

async fn connect_redis(config: &Config) -> Result<ConnectionManager, String> {
    let client = redis::Client::open(config.redis_url.clone())
        .map_err(|error| format!("invalid Redis URL: {error}"))?;
    let mut connection_info = client.get_connection_info().clone();
    connection_info.redis.db = config.redis_db;
    let client = redis::Client::open(connection_info)
        .map_err(|error| format!("invalid Redis configuration: {error}"))?;

    let manager_config = ConnectionManagerConfig::new()
        .set_number_of_retries(1)
        .set_connection_timeout(CONNECTION_TIMEOUT);
    let mut connection = ConnectionManager::new_with_config(client, manager_config)
        .await
        .map_err(|error| format!("cannot connect to Redis: {error}"))?;
    // Startup must fail fast, not wait lazily for a background reconnect.
    let _: String = redis::cmd("PING")
        .query_async(&mut connection)
        .await
        .map_err(|error| format!("cannot connect to Redis: {error}"))?;
    Ok(connection)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::future::Future;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Mutex as StdMutex, OnceLock};
    use std::time::Instant;

    use rusqlite::Connection;
    use todo_domain::{ChangeOp, ChangeSource};

    use crate::config::Config;
    use crate::handler::{SqliteHandler, SystemClock};
    use crate::store::SqliteStore;

    fn sample_event(todo_id: u64, op: ChangeOp, ts_ms: i64) -> ChangeEvent {
        ChangeEvent {
            ts_ms,
            op,
            todo_id,
            date: "2026-12-20".to_string(),
            priority: 1,
            todo: format!("Task {todo_id}"),
            category: "Work".to_string(),
            is_done: false,
            time_minutes: 15,
            cloned_from: None,
            source: ChangeSource::App,
        }
    }

    #[test]
    fn malformed_entry_classification_rejects_missing_minutes_and_unknown_op() {
        let event = sample_event(1, ChangeOp::Created, 100);
        let valid = event.to_fields();
        assert_eq!(classify_entry(&valid).unwrap(), event);

        let missing_minutes: Vec<(String, String)> = valid
            .iter()
            .filter(|(field, _)| field != "time_minutes")
            .cloned()
            .collect();
        let error = classify_entry(&missing_minutes).unwrap_err();
        assert!(error.contains("time_minutes"), "{error}");

        let mut unknown_op = valid.clone();
        for (field, value) in unknown_op.iter_mut() {
            if field == "op" {
                *value = "postponed".to_string();
            }
        }
        let error = classify_entry(&unknown_op).unwrap_err();
        assert!(error.contains("unknown change op"), "{error}");
    }

    // --- Live Redis tests (ignored unless --include-ignored) -----------------

    static LIVE_REDIS_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    static NEXT_DB_ID: AtomicU64 = AtomicU64::new(0);

    async fn lock_live_redis() -> tokio::sync::MutexGuard<'static, ()> {
        LIVE_REDIS_LOCK
            .get_or_init(|| tokio::sync::Mutex::new(()))
            .lock()
            .await
    }

    fn unique_stream(label: &str) -> String {
        static COUNTER: StdMutex<u64> = StdMutex::new(0);
        let suffix = {
            let mut counter = COUNTER.lock().unwrap();
            *counter += 1;
            *counter
        };
        format!("todoers:test:cdc:{}:{}:{label}", std::process::id(), suffix)
    }

    struct TempDb {
        dir: PathBuf,
        path: PathBuf,
    }

    impl TempDb {
        fn new(label: &str) -> Self {
            let id = NEXT_DB_ID.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "todoers-cdc-consumer-{label}-{}-{id}",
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

    fn live_config(stream_key: String) -> Config {
        Config {
            redis_url: std::env::var("REDIS_TEST_URL")
                .unwrap_or_else(|_| "redis://127.0.0.1:6379".to_string()),
            redis_db: 15,
            stream_key,
            consumer_name: "cdc-consumer-test".to_string(),
            start_id: "0".to_string(),
            batch_size: 100,
            block_ms: 50,
            checkpoint_secs: 10,
            batch_max: 100,
            sqlite_path: PathBuf::from("test-todos-log.db"),
        }
    }

    fn sqlite_handler(path: &Path, interval: Duration, batch_max: usize) -> SqliteHandler {
        let store = SqliteStore::open(path).unwrap();
        SqliteHandler::new(store, interval, batch_max, SystemClock)
    }

    async fn cleanup(connection: &ConnectionManager, stream: &str) {
        let mut connection = connection.clone();
        let _: i64 = redis::cmd("DEL")
            .arg(stream)
            .query_async(&mut connection)
            .await
            .unwrap();
    }

    async fn xadd(
        connection: &ConnectionManager,
        stream: &str,
        fields: &[(String, String)],
    ) -> String {
        let mut connection = connection.clone();
        let mut command = redis::cmd("XADD");
        command.arg(stream).arg("*");
        for (field, value) in fields {
            command.arg(field).arg(value);
        }
        command.query_async(&mut connection).await.unwrap()
    }

    async fn pending_count(connection: &ConnectionManager, stream: &str) -> usize {
        let mut connection = connection.clone();
        let summary: redis::RedisResult<redis::Value> = redis::cmd("XPENDING")
            .arg(stream)
            .arg(CONSUMER_GROUP)
            .query_async(&mut connection)
            .await;
        let summary = match summary {
            Ok(summary) => summary,
            Err(error) if error.to_string().contains("NOGROUP") => return 0,
            Err(error) => panic!("XPENDING failed: {error}"),
        };
        match summary {
            redis::Value::Array(items) => match items.first() {
                Some(redis::Value::Int(count)) => *count as usize,
                Some(redis::Value::BulkString(bytes)) => {
                    String::from_utf8_lossy(bytes).parse().unwrap()
                }
                other => panic!("unexpected XPENDING summary: {other:?}"),
            },
            other => panic!("unexpected XPENDING reply: {other:?}"),
        }
    }

    fn row_count(path: &Path, table: &str) -> i64 {
        Connection::open(path)
            .unwrap()
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    }

    async fn wait_for<F, Fut>(label: &str, timeout: Duration, mut check: F)
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = bool>,
    {
        let deadline = Instant::now() + timeout;
        loop {
            if check().await {
                return;
            }
            if Instant::now() >= deadline {
                panic!("timed out waiting for {label}");
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn fresh_group_replays_history_in_order_acks_and_second_replay_inserts_zero() {
        let _guard = lock_live_redis().await;
        let stream = unique_stream("replay");
        let config = live_config(stream.clone());
        let temp = TempDb::new("replay");
        let admin = connect_redis(&config).await.unwrap();
        cleanup(&admin, &stream).await;

        for index in 1..=3u64 {
            let event = sample_event(index, ChangeOp::Created, 1000 + index as i64);
            xadd(&admin, &stream, &event.to_fields()).await;
        }

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let mut consumer = Consumer::connect(config.clone()).await.unwrap();
        let mut handler = sqlite_handler(&temp.path, Duration::from_millis(50), 100);
        let task = tokio::spawn(async move { consumer.run(&mut handler, shutdown_rx).await });

        wait_for(
            "3 rows committed and ACKed",
            Duration::from_secs(5),
            || async {
                row_count(&temp.path, "todos_log") == 3 && pending_count(&admin, &stream).await == 0
            },
        )
        .await;

        let conn = Connection::open(&temp.path).unwrap();
        let ordered: Vec<i64> = conn
            .prepare("SELECT todo_id FROM todos_log ORDER BY rowid")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(ordered, vec![1, 2, 3]);

        shutdown_tx.send(true).unwrap();
        let counters = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("shutdown must be prompt")
            .unwrap()
            .unwrap();
        assert_eq!(
            counters,
            ConsumerCounters {
                processed: 3,
                malformed: 0,
                failed: 0
            }
        );
        assert_eq!(pending_count(&admin, &stream).await, 0);

        // Second full replay: reset the group to 0 and run again against the
        // same SQLite file. Every entry is absorbed as a duplicate, ACKed,
        // and the row count stays identical.
        let mut admin_conn = admin.clone();
        let _: String = redis::cmd("XGROUP")
            .arg("SETID")
            .arg(&stream)
            .arg(CONSUMER_GROUP)
            .arg("0")
            .query_async(&mut admin_conn)
            .await
            .unwrap();

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let mut consumer2 = Consumer::connect(config.clone()).await.unwrap();
        let mut handler2 = sqlite_handler(&temp.path, Duration::from_secs(60), 100);
        let task2 = tokio::spawn(async move { consumer2.run(&mut handler2, shutdown_rx).await });
        wait_for("redelivery pending", Duration::from_secs(5), || async {
            pending_count(&admin, &stream).await == 3
        })
        .await;
        // Let the read loop buffer all three delivered entries, then flush on
        // shutdown; update replays are all duplicates.
        tokio::time::sleep(Duration::from_millis(100)).await;
        shutdown_tx.send(true).unwrap();
        let counters2 = tokio::time::timeout(Duration::from_secs(2), task2)
            .await
            .expect("shutdown must be prompt")
            .unwrap()
            .unwrap();
        assert_eq!(
            counters2,
            ConsumerCounters {
                processed: 3,
                malformed: 0,
                failed: 0
            }
        );
        assert_eq!(row_count(&temp.path, "todos_log"), 3);
        assert_eq!(pending_count(&admin, &stream).await, 0);

        cleanup(&admin, &stream).await;
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn crash_after_commit_before_ack_redelivers_and_absorbs_duplicates() {
        let _guard = lock_live_redis().await;
        let stream = unique_stream("after_commit");
        let config = live_config(stream.clone());
        let temp = TempDb::new("after_commit");
        let admin = connect_redis(&config).await.unwrap();
        cleanup(&admin, &stream).await;

        for index in 1..=2u64 {
            let event = sample_event(index, ChangeOp::Created, 2000 + index as i64);
            xadd(&admin, &stream, &event.to_fields()).await;
        }

        // Simulate a consumer that reads, commits to SQLite, then dies before
        // XACK: entries stay pending in Redis.
        let consumer0 = Consumer::connect(config.clone()).await.unwrap();
        consumer0.ensure_group().await.unwrap();
        let entries = consumer0.read_group(">", None, 10).await.unwrap();
        assert_eq!(entries.len(), 2);
        let mut handler = sqlite_handler(&temp.path, Duration::from_secs(60), 100);
        for entry in &entries {
            ingest_entry(entry, &mut handler);
        }
        let outcome = handler.checkpoint().await.unwrap();
        assert_eq!(outcome.events.inserted, 2);
        assert_eq!(row_count(&temp.path, "todos_log"), 2);
        assert_eq!(pending_count(&admin, &stream).await, 2);
        drop(handler);
        drop(consumer0);

        // Restart: pending entries redeliver, commit as duplicates, and ACK.
        // batch_size=1 makes the pending drain page through the PEL with its
        // cursor instead of re-reading already-buffered entries.
        let mut restart_config = config.clone();
        restart_config.batch_size = 1;
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let mut consumer = Consumer::connect(restart_config).await.unwrap();
        let mut handler2 = sqlite_handler(&temp.path, Duration::from_secs(60), 100);
        let task = tokio::spawn(async move { consumer.run(&mut handler2, shutdown_rx).await });
        tokio::time::sleep(Duration::from_millis(150)).await;
        shutdown_tx.send(true).unwrap();
        let counters = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("shutdown must be prompt")
            .unwrap()
            .unwrap();
        assert_eq!(
            counters,
            ConsumerCounters {
                processed: 2,
                malformed: 0,
                failed: 0
            }
        );
        assert_eq!(row_count(&temp.path, "todos_log"), 2);
        assert_eq!(pending_count(&admin, &stream).await, 0);

        cleanup(&admin, &stream).await;
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn crash_before_commit_redelivers_and_inserts_exactly_once() {
        let _guard = lock_live_redis().await;
        let stream = unique_stream("before_commit");
        let config = live_config(stream.clone());
        let temp = TempDb::new("before_commit");
        let admin = connect_redis(&config).await.unwrap();
        cleanup(&admin, &stream).await;

        let event = sample_event(1, ChangeOp::Created, 2100);
        xadd(&admin, &stream, &event.to_fields()).await;

        // Open the store first so the schema exists for row-count probes.
        let mut handler = sqlite_handler(&temp.path, Duration::from_secs(60), 1);

        // Read (making the entry pending) then crash without checkpointing.
        let consumer0 = Consumer::connect(config.clone()).await.unwrap();
        consumer0.ensure_group().await.unwrap();
        let entries = consumer0.read_group(">", None, 10).await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(pending_count(&admin, &stream).await, 1);
        assert_eq!(row_count(&temp.path, "todos_log"), 0);
        drop(consumer0);

        // Restart with a size-1 batch trigger; the redelivered entry lands once.
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let mut consumer = Consumer::connect(config.clone()).await.unwrap();
        let task = tokio::spawn(async move { consumer.run(&mut handler, shutdown_rx).await });
        wait_for(
            "row committed and ACKed",
            Duration::from_secs(5),
            || async {
                row_count(&temp.path, "todos_log") == 1 && pending_count(&admin, &stream).await == 0
            },
        )
        .await;
        shutdown_tx.send(true).unwrap();
        let counters = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("shutdown must be prompt")
            .unwrap()
            .unwrap();
        assert_eq!(
            counters,
            ConsumerCounters {
                processed: 1,
                malformed: 0,
                failed: 0
            }
        );
        assert_eq!(row_count(&temp.path, "todos_log"), 1);

        cleanup(&admin, &stream).await;
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn malformed_entries_land_in_dead_letter_without_blocking_valid_ones() {
        let _guard = lock_live_redis().await;
        let stream = unique_stream("deadletter");
        let config = live_config(stream.clone());
        let temp = TempDb::new("deadletter");
        let admin = connect_redis(&config).await.unwrap();
        cleanup(&admin, &stream).await;

        let valid1 = sample_event(1, ChangeOp::Created, 3001);
        xadd(&admin, &stream, &valid1.to_fields()).await;
        let missing_minutes: Vec<(String, String)> = valid1
            .to_fields()
            .into_iter()
            .filter(|(field, _)| field != "time_minutes")
            .collect();
        xadd(&admin, &stream, &missing_minutes).await;
        let mut unknown_op = valid1.to_fields();
        for (field, value) in unknown_op.iter_mut() {
            if field == "op" {
                *value = "postponed".to_string();
            }
        }
        xadd(&admin, &stream, &unknown_op).await;
        let valid2 = sample_event(2, ChangeOp::Updated, 3002);
        xadd(&admin, &stream, &valid2.to_fields()).await;

        // Batch max 4 so the fourth entry triggers one checkpoint containing
        // both valid events and both dead letters.
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let mut consumer = Consumer::connect(config.clone()).await.unwrap();
        let mut handler = sqlite_handler(&temp.path, Duration::from_secs(60), 4);
        let task = tokio::spawn(async move { consumer.run(&mut handler, shutdown_rx).await });

        wait_for(
            "2 valid + 2 dead letters committed",
            Duration::from_secs(5),
            || async {
                row_count(&temp.path, "todos_log") == 2
                    && row_count(&temp.path, "todos_log_dead_letter") == 2
                    && pending_count(&admin, &stream).await == 0
            },
        )
        .await;

        shutdown_tx.send(true).unwrap();
        let counters = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("shutdown must be prompt")
            .unwrap()
            .unwrap();
        assert_eq!(
            counters,
            ConsumerCounters {
                processed: 2,
                malformed: 2,
                failed: 0
            }
        );

        let conn = Connection::open(&temp.path).unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT stream_id, raw_fields, reason FROM todos_log_dead_letter ORDER BY rowid",
            )
            .unwrap();
        let rows: Vec<(String, String, String)> = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].1.contains("op=created"), "{}", rows[0].1);
        assert!(
            rows[0].2.contains("missing field: time_minutes"),
            "{}",
            rows[0].2
        );
        assert!(rows[1].1.contains("op=postponed"), "{}", rows[1].1);
        assert!(
            rows[1].2.contains("unknown change op: postponed"),
            "{}",
            rows[1].2
        );

        cleanup(&admin, &stream).await;
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn graceful_shutdown_flushes_partial_buffer_before_exit() {
        let _guard = lock_live_redis().await;
        let stream = unique_stream("shutdown_flush");
        let config = live_config(stream.clone());
        let temp = TempDb::new("shutdown_flush");
        let admin = connect_redis(&config).await.unwrap();
        cleanup(&admin, &stream).await;

        for index in 1..=2u64 {
            let event = sample_event(index, ChangeOp::Created, 4000 + index as i64);
            xadd(&admin, &stream, &event.to_fields()).await;
        }

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let mut consumer = Consumer::connect(config.clone()).await.unwrap();
        let mut handler = sqlite_handler(&temp.path, Duration::from_secs(60), 100);
        let task = tokio::spawn(async move { consumer.run(&mut handler, shutdown_rx).await });

        wait_for(
            "entries delivered and buffered",
            Duration::from_secs(5),
            || async { pending_count(&admin, &stream).await == 2 },
        )
        .await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(row_count(&temp.path, "todos_log"), 0);

        shutdown_tx.send(true).unwrap();
        let counters = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("shutdown must be prompt")
            .unwrap()
            .unwrap();
        assert_eq!(
            counters,
            ConsumerCounters {
                processed: 2,
                malformed: 0,
                failed: 0
            }
        );
        assert_eq!(row_count(&temp.path, "todos_log"), 2);
        assert_eq!(pending_count(&admin, &stream).await, 0);

        cleanup(&admin, &stream).await;
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn trickle_event_checkpoints_within_interval() {
        let _guard = lock_live_redis().await;
        let stream = unique_stream("trickle");
        let config = live_config(stream.clone());
        let temp = TempDb::new("trickle");
        let admin = connect_redis(&config).await.unwrap();
        cleanup(&admin, &stream).await;

        let event = sample_event(1, ChangeOp::Created, 4500);
        xadd(&admin, &stream, &event.to_fields()).await;

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let mut consumer = Consumer::connect(config.clone()).await.unwrap();
        let mut handler = sqlite_handler(&temp.path, Duration::from_millis(150), 100);
        let task = tokio::spawn(async move { consumer.run(&mut handler, shutdown_rx).await });

        wait_for(
            "timer checkpoint within interval",
            Duration::from_secs(3),
            || async {
                row_count(&temp.path, "todos_log") == 1 && pending_count(&admin, &stream).await == 0
            },
        )
        .await;

        shutdown_tx.send(true).unwrap();
        let counters = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("shutdown must be prompt")
            .unwrap()
            .unwrap();
        assert_eq!(
            counters,
            ConsumerCounters {
                processed: 1,
                malformed: 0,
                failed: 0
            }
        );

        cleanup(&admin, &stream).await;
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn sqlite_failure_leaves_entries_pending_and_retry_recovers_without_loss() {
        let _guard = lock_live_redis().await;
        let stream = unique_stream("failure");
        let config = live_config(stream.clone());
        let temp = TempDb::new("failure");
        let admin = connect_redis(&config).await.unwrap();
        cleanup(&admin, &stream).await;

        for index in 1..=2u64 {
            let event = sample_event(index, ChangeOp::Created, 5000 + index as i64);
            xadd(&admin, &stream, &event.to_fields()).await;
        }

        let mut handler = sqlite_handler(&temp.path, Duration::from_secs(60), 1);
        let admin_db = Connection::open(&temp.path).unwrap();
        admin_db
            .execute_batch(
                "CREATE TRIGGER fail_insert BEFORE INSERT ON todos_log
                 BEGIN SELECT RAISE(ABORT, 'simulated failure'); END;",
            )
            .unwrap();

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let mut consumer = Consumer::connect(config.clone()).await.unwrap();
        let task = tokio::spawn(async move { consumer.run(&mut handler, shutdown_rx).await });

        wait_for("entries pending", Duration::from_secs(5), || async {
            pending_count(&admin, &stream).await == 2
        })
        .await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(row_count(&temp.path, "todos_log"), 0);
        assert_eq!(pending_count(&admin, &stream).await, 2);

        admin_db.execute_batch("DROP TRIGGER fail_insert;").unwrap();
        wait_for("recovery commits both", Duration::from_secs(5), || async {
            row_count(&temp.path, "todos_log") == 2 && pending_count(&admin, &stream).await == 0
        })
        .await;

        shutdown_tx.send(true).unwrap();
        let counters = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("shutdown must be prompt")
            .unwrap()
            .unwrap();
        assert_eq!(counters.processed, 2);
        assert_eq!(counters.malformed, 0);
        assert!(counters.failed >= 1);
        assert_eq!(row_count(&temp.path, "todos_log"), 2);

        cleanup(&admin, &stream).await;
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn start_id_dollar_skips_history_on_a_fresh_group() {
        let _guard = lock_live_redis().await;
        let stream = unique_stream("dollar");
        let mut config = live_config(stream.clone());
        config.start_id = "$".to_string();
        let temp = TempDb::new("dollar");
        let admin = connect_redis(&config).await.unwrap();
        cleanup(&admin, &stream).await;

        for index in 1..=2u64 {
            let event = sample_event(index, ChangeOp::Created, 6000 + index as i64);
            xadd(&admin, &stream, &event.to_fields()).await;
        }

        let consumer = Consumer::connect(config).await.unwrap();
        consumer.ensure_group().await.unwrap();
        assert!(
            consumer
                .read_group(">", Some(20), 10)
                .await
                .unwrap()
                .is_empty()
        );

        let fresh = sample_event(3, ChangeOp::Created, 6010);
        xadd(&admin, &stream, &fresh.to_fields()).await;
        let entries = consumer.read_group(">", Some(20), 10).await.unwrap();
        assert_eq!(entries.len(), 1);
        let mut handler = sqlite_handler(&temp.path, Duration::from_secs(60), 1);
        ingest_entry(&entries[0], &mut handler);
        let outcome = handler.checkpoint().await.unwrap();
        assert_eq!(outcome.events.inserted, 1);
        consumer.ack_many(&outcome.acked_ids).await.unwrap();
        assert_eq!(row_count(&temp.path, "todos_log"), 1);
        assert_eq!(pending_count(&admin, &stream).await, 0);

        cleanup(&admin, &stream).await;
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn graceful_shutdown_during_block_returns_promptly_with_counters() {
        let _guard = lock_live_redis().await;
        let stream = unique_stream("shutdown_block");
        let mut config = live_config(stream.clone());
        config.block_ms = 5000;
        let temp = TempDb::new("shutdown_block");
        let admin = connect_redis(&config).await.unwrap();
        cleanup(&admin, &stream).await;

        let mut consumer = Consumer::connect(config).await.unwrap();
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let mut handler = sqlite_handler(&temp.path, Duration::from_secs(60), 100);
        let task =
            tokio::spawn(async move { consumer.run(&mut handler, shutdown_rx).await.unwrap() });
        tokio::time::sleep(Duration::from_millis(100)).await;
        shutdown_tx.send(true).unwrap();
        let counters = tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .expect("consumer must stop within one block interval")
            .unwrap();
        assert_eq!(counters, ConsumerCounters::default());

        cleanup(&admin, &stream).await;
    }
}
