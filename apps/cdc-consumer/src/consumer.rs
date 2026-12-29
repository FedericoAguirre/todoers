//! Reliable consumer-group read loop for `todo:changes`.
//!
//! Contract (feature 020): at-least-once delivery. The consumer never modifies
//! TODO data or appends stream entries; its only Redis writes are consumer
//! group bookkeeping (`XGROUP` on startup and `XACK` after handling). Order
//! follows Redis stream IDs; event timestamps are for duration analysis.

use std::time::Duration;

use redis::aio::{ConnectionManager, ConnectionManagerConfig};
use redis::streams::{StreamId, StreamReadReply};
use todo_domain::ChangeEvent;
use tokio::sync::watch;

use crate::config::{CONSUMER_GROUP, Config};
use crate::handler::{ChangeHandler, log_malformed};

/// Longest a single Redis connection attempt may take before failing. Same
/// bounded reconnect posture as the web app.
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(2);

/// Short pause after a handler failure or a transient read error, so the
/// loop does not spin. The entry stays pending in the consumer group.
const ERROR_BACKOFF: Duration = Duration::from_millis(500);

/// Counters returned when the read loop stops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConsumerCounters {
    /// Entries parsed and handled successfully, then ACKed.
    pub processed: usize,
    /// Poison entries that failed schema validation, logged and ACKed.
    pub malformed: usize,
    /// Entries whose handler returned an error; left pending (not ACKed).
    pub failed: usize,
}

#[derive(Clone, Copy, Debug, Default)]
struct BatchOutcome {
    failed: usize,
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
    /// read new entries (`>`) with `BLOCK`. The caller owns the shutdown
    /// channel; a `true` value stops reading, finishes the current batch,
    /// and returns the final counters.
    pub async fn run<H: ChangeHandler>(
        &mut self,
        handler: &mut H,
        mut shutdown: watch::Receiver<bool>,
    ) -> Result<ConsumerCounters, String> {
        self.ensure_group().await?;
        let mut counters = ConsumerCounters::default();

        // Pending recovery first: XREADGROUP ID 0 returns only this
        // consumer's un-ACKed entries, resuming a crash mid-batch. A handler
        // failure leaves the entry pending; stop draining so the same failed
        // entry is not retried in a tight loop, back off, then continue with
        // new entries (the pending entry remains for a later pass/restart).
        while !*shutdown.borrow() {
            let entries = self.read_group("0", None).await?;
            if entries.is_empty() {
                break;
            }
            let outcome = self
                .process_entries(entries, handler, &mut counters)
                .await?;
            if outcome.failed > 0 {
                sleep_or_shutdown(ERROR_BACKOFF, &mut shutdown).await;
                break;
            }
        }

        while !*shutdown.borrow() {
            let entries = tokio::select! {
                biased;
                changed = shutdown.changed() => {
                    if changed.is_err() {
                        // Sender dropped without a signal should not spin.
                        break;
                    }
                    continue;
                }
                result = self.read_group(">", Some(self.config.block_ms)) => {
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
            let outcome = self
                .process_entries(entries, handler, &mut counters)
                .await?;
            if outcome.failed > 0 {
                sleep_or_shutdown(ERROR_BACKOFF, &mut shutdown).await;
            }
        }

        Ok(counters)
    }

    async fn read_group(&self, id: &str, block_ms: Option<usize>) -> Result<Vec<StreamId>, String> {
        let mut connection = self.connection.clone();
        let mut command = redis::cmd("XREADGROUP");
        command
            .arg("GROUP")
            .arg(CONSUMER_GROUP)
            .arg(&self.config.consumer_name)
            .arg("COUNT")
            .arg(self.config.batch_size);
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

    async fn ack(&self, entry_id: &str) -> Result<(), String> {
        let mut connection = self.connection.clone();
        let _: i64 = redis::cmd("XACK")
            .arg(&self.config.stream_key)
            .arg(CONSUMER_GROUP)
            .arg(entry_id)
            .query_async(&mut connection)
            .await
            .map_err(|error| format!("XACK {entry_id} failed: {error}"))?;
        Ok(())
    }

    /// Handle one batch sequentially in stream order.
    ///
    /// ACK discipline (deliberate asymmetry):
    /// - Handler `Ok` -> `XACK` immediately after success, then count it.
    /// - Handler `Err` -> no ACK; the entry stays pending for redelivery.
    /// - Parse/validation error -> log the stream ID and reason, count it,
    ///   and `XACK` it. A poison entry must not block the group forever; the
    ///   structured log line is its audit trail.
    async fn process_entries<H: ChangeHandler>(
        &mut self,
        entries: Vec<StreamId>,
        handler: &mut H,
        counters: &mut ConsumerCounters,
    ) -> Result<BatchOutcome, String> {
        let mut outcome = BatchOutcome::default();
        for entry in entries {
            let fields = match fields_from_entry(&entry) {
                Ok(fields) => fields,
                Err(reason) => {
                    self.handle_malformed(&entry.id, &reason, handler, counters)
                        .await?;
                    continue;
                }
            };
            match classify_entry(&fields) {
                Err(reason) => {
                    self.handle_malformed(&entry.id, &reason, handler, counters)
                        .await?;
                }
                Ok(event) => match handler.handle(&entry.id, &event).await {
                    Ok(()) => {
                        self.ack(&entry.id).await?;
                        counters.processed += 1;
                    }
                    Err(error) => {
                        eprintln!(
                            "handler_error stream_id={} error={:?} acked=false",
                            entry.id, error
                        );
                        counters.failed += 1;
                        outcome.failed += 1;
                    }
                },
            }
        }
        Ok(outcome)
    }

    async fn handle_malformed<H: ChangeHandler>(
        &mut self,
        entry_id: &str,
        reason: &str,
        handler: &mut H,
        counters: &mut ConsumerCounters,
    ) -> Result<(), String> {
        log_malformed(entry_id, reason);
        handler.record_malformed(entry_id, reason);
        counters.malformed += 1;
        // Poison entries are ACKed deliberately (see process_entries).
        self.ack(entry_id).await
    }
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
    use std::sync::{Mutex as StdMutex, OnceLock};

    use todo_domain::{ChangeOp, ChangeSource};

    use crate::config::Config;
    use crate::handler::{ChangeHandler, LoggingHandler};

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
            sqlite_path: std::path::PathBuf::from("test-todos-log.db"),
        }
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
        let summary: redis::Value = redis::cmd("XPENDING")
            .arg(stream)
            .arg(CONSUMER_GROUP)
            .query_async(&mut connection)
            .await
            .unwrap();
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

    struct CollectHandler {
        events: Vec<(String, ChangeEvent)>,
        fail_first: bool,
    }

    impl CollectHandler {
        fn new() -> Self {
            Self {
                events: Vec::new(),
                fail_first: false,
            }
        }

        fn flaky() -> Self {
            Self {
                events: Vec::new(),
                fail_first: true,
            }
        }
    }

    impl ChangeHandler for CollectHandler {
        async fn handle(&mut self, entry_id: &str, event: &ChangeEvent) -> Result<(), String> {
            if self.fail_first {
                self.fail_first = false;
                return Err("simulated handler failure".to_string());
            }
            self.events.push((entry_id.to_string(), event.clone()));
            Ok(())
        }
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn replay_from_zero_processes_all_events_in_order_and_acks() {
        let _guard = lock_live_redis().await;
        let stream = unique_stream("replay");
        let mut config = live_config(stream.clone());
        config.batch_size = 2;
        let admin = connect_redis(&config).await.unwrap();
        cleanup(&admin, &stream).await;

        for index in 1..=3u64 {
            let event = sample_event(index, ChangeOp::Created, 1000 + index as i64);
            xadd(&admin, &stream, &event.to_fields()).await;
        }

        let mut consumer = Consumer::connect(config).await.unwrap();
        consumer.ensure_group().await.unwrap();
        let mut handler = CollectHandler::new();
        let mut counters = ConsumerCounters::default();

        // Batch size 2: first read returns 2 entries, second returns the last.
        let first = consumer.read_group(">", Some(10)).await.unwrap();
        assert_eq!(first.len(), 2);
        consumer
            .process_entries(first, &mut handler, &mut counters)
            .await
            .unwrap();
        let second = consumer.read_group(">", Some(10)).await.unwrap();
        assert_eq!(second.len(), 1);
        consumer
            .process_entries(second, &mut handler, &mut counters)
            .await
            .unwrap();

        let ids: Vec<u64> = handler.events.iter().map(|(_, e)| e.todo_id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
        assert_eq!(
            counters,
            ConsumerCounters {
                processed: 3,
                malformed: 0,
                failed: 0
            }
        );
        assert_eq!(pending_count(&admin, &stream).await, 0);
        let blocked = consumer.read_group(">", Some(20)).await.unwrap();
        assert!(blocked.is_empty());

        cleanup(&admin, &stream).await;
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn pending_entries_are_redelivered_on_restart_and_acked_entries_are_not() {
        let _guard = lock_live_redis().await;
        let stream = unique_stream("pending");
        let config = live_config(stream.clone());
        let admin = connect_redis(&config).await.unwrap();
        cleanup(&admin, &stream).await;

        for index in 1..=2u64 {
            let event = sample_event(index, ChangeOp::Created, 2000 + index as i64);
            xadd(&admin, &stream, &event.to_fields()).await;
        }

        // Create the group, then simulate a crash after delivery but before
        // ACK: read with XREADGROUP and never acknowledge.
        let consumer0 = Consumer::connect(config.clone()).await.unwrap();
        consumer0.ensure_group().await.unwrap();
        let mut admin_conn = admin.clone();
        let delivered: Option<StreamReadReply> = redis::cmd("XREADGROUP")
            .arg("GROUP")
            .arg(CONSUMER_GROUP)
            .arg(&config.consumer_name)
            .arg("COUNT")
            .arg(10)
            .arg("STREAMS")
            .arg(&stream)
            .arg(">")
            .query_async(&mut admin_conn)
            .await
            .unwrap();
        assert_eq!(delivered.unwrap().keys[0].ids.len(), 2);
        assert_eq!(pending_count(&admin, &stream).await, 2);

        // Restart: the pending drain delivers those two entries in order
        // without reading new ones, and ACKs them.
        let mut consumer = Consumer::connect(config.clone()).await.unwrap();
        let mut handler = CollectHandler::new();
        let mut counters = ConsumerCounters::default();
        let pending = consumer.read_group("0", None).await.unwrap();
        assert_eq!(pending.len(), 2);
        consumer
            .process_entries(pending, &mut handler, &mut counters)
            .await
            .unwrap();
        assert_eq!(
            handler
                .events
                .iter()
                .map(|(_, e)| e.todo_id)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(pending_count(&admin, &stream).await, 0);
        // No pending left: a second drain returns nothing, and a new read
        // does not reprocess the already-ACKed entries.
        assert!(consumer.read_group("0", None).await.unwrap().is_empty());
        assert!(consumer.read_group(">", Some(20)).await.unwrap().is_empty());
        assert_eq!(handler.events.len(), 2);

        cleanup(&admin, &stream).await;
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn poison_entry_is_logged_counted_acked_and_does_not_stop_later_entries() {
        let _guard = lock_live_redis().await;
        let stream = unique_stream("poison");
        let config = live_config(stream.clone());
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

        let mut consumer = Consumer::connect(config).await.unwrap();
        consumer.ensure_group().await.unwrap();
        let mut handler = CollectHandler::new();
        let mut counters = ConsumerCounters::default();
        let entries = consumer.read_group(">", Some(10)).await.unwrap();
        assert_eq!(entries.len(), 4);
        consumer
            .process_entries(entries, &mut handler, &mut counters)
            .await
            .unwrap();

        assert_eq!(
            handler
                .events
                .iter()
                .map(|(_, e)| e.todo_id)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(
            counters,
            ConsumerCounters {
                processed: 2,
                malformed: 2,
                failed: 0
            }
        );
        assert_eq!(pending_count(&admin, &stream).await, 0);

        cleanup(&admin, &stream).await;
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn handler_failure_leaves_entry_pending_and_succeeds_on_a_later_pass() {
        let _guard = lock_live_redis().await;
        let stream = unique_stream("ack");
        let config = live_config(stream.clone());
        let admin = connect_redis(&config).await.unwrap();
        cleanup(&admin, &stream).await;

        let event = sample_event(9, ChangeOp::Completed, 4000);
        xadd(&admin, &stream, &event.to_fields()).await;

        let mut consumer = Consumer::connect(config).await.unwrap();
        consumer.ensure_group().await.unwrap();
        let mut counters = ConsumerCounters::default();
        let mut flaky = CollectHandler::flaky();
        let entries = consumer.read_group(">", Some(10)).await.unwrap();
        consumer
            .process_entries(entries, &mut flaky, &mut counters)
            .await
            .unwrap();
        assert_eq!(
            counters,
            ConsumerCounters {
                processed: 0,
                malformed: 0,
                failed: 1
            }
        );
        assert!(flaky.events.is_empty());
        assert_eq!(pending_count(&admin, &stream).await, 1);

        // Later pass (e.g. restart pending drain): the entry is redelivered
        // and ACKed only after the handler succeeds.
        let mut handler = CollectHandler::new();
        let pending = consumer.read_group("0", None).await.unwrap();
        assert_eq!(pending.len(), 1);
        consumer
            .process_entries(pending, &mut handler, &mut counters)
            .await
            .unwrap();
        assert_eq!(counters.processed, 1);
        assert_eq!(handler.events.len(), 1);
        assert_eq!(handler.events[0].1.todo_id, 9);
        assert_eq!(pending_count(&admin, &stream).await, 0);

        cleanup(&admin, &stream).await;
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn start_id_dollar_skips_history_on_a_fresh_group() {
        let _guard = lock_live_redis().await;
        let stream = unique_stream("dollar");
        let mut config = live_config(stream.clone());
        config.start_id = "$".to_string();
        let admin = connect_redis(&config).await.unwrap();
        cleanup(&admin, &stream).await;

        for index in 1..=2u64 {
            let event = sample_event(index, ChangeOp::Created, 5000 + index as i64);
            xadd(&admin, &stream, &event.to_fields()).await;
        }

        let mut consumer = Consumer::connect(config).await.unwrap();
        consumer.ensure_group().await.unwrap();
        let mut handler = CollectHandler::new();
        let mut counters = ConsumerCounters::default();
        assert!(consumer.read_group(">", Some(20)).await.unwrap().is_empty());

        let fresh = sample_event(3, ChangeOp::Created, 5010);
        xadd(&admin, &stream, &fresh.to_fields()).await;
        let entries = consumer.read_group(">", Some(20)).await.unwrap();
        consumer
            .process_entries(entries, &mut handler, &mut counters)
            .await
            .unwrap();
        assert_eq!(
            handler
                .events
                .iter()
                .map(|(_, e)| e.todo_id)
                .collect::<Vec<_>>(),
            vec![3]
        );
        assert_eq!(pending_count(&admin, &stream).await, 0);

        cleanup(&admin, &stream).await;
    }

    #[tokio::test]
    #[ignore = "requires a live Redis at REDIS_TEST_URL (default 127.0.0.1:6379)"]
    async fn graceful_shutdown_during_block_returns_promptly_with_counters() {
        let _guard = lock_live_redis().await;
        let stream = unique_stream("shutdown");
        let mut config = live_config(stream.clone());
        config.block_ms = 5000;
        let admin = connect_redis(&config).await.unwrap();
        cleanup(&admin, &stream).await;

        let mut consumer = Consumer::connect(config).await.unwrap();
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let mut handler = LoggingHandler::new();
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
