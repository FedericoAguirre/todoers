# cdc-consumer

Rust binary that reads the Todoers CDC stream `todo:changes` through the Redis
consumer group `cdc-sqlite` and persists events into SQLite (`todos_log`) in
batch checkpoints. Feature 020 built the reliable read loop and `ChangeHandler`
seam; 021-02 replaces the logging placeholder with `SqliteHandler` and
dead-letters malformed entries into `todos_log_dead_letter`.

The group changed from 020's `cdc-consumer` because that group already ACKed
the historical stream; `cdc-sqlite` starts at `CDC_START_ID` (default `0`) so
the first deployment replays the full stream into SQLite. The old group is
left in place.

## Contract

- **At-least-once with batch checkpoints.** `SqliteHandler` buffers parsed
  events and malformed dead letters, then commits the buffer in one SQLite
  transaction when `CDC_BATCH_MAX` entries are reached, `CDC_CHECKPOINT_SECS`
  elapse since the first buffered entry, or on graceful shutdown. The read
  loop `XACK`s exactly the committed stream IDs only after the commit succeeds
  — never before, and never IDs still buffered.
- **Idempotent inserts.** Both tables use `INSERT OR IGNORE` on `stream_id`.
  A crash between commit and ACK redelivers the batch, which is absorbed as
  duplicates; a crash before commit redelivers entries not yet in SQLite.
- **Poison entries** (schema-v1 parse/validation failure) are logged with
  their stream ID and reason, written to `todos_log_dead_letter` (raw fields +
  reason) in the same checkpoint transaction as valid events, and ACKed with
  the batch so one bad entry cannot block valid ones.
- **Pending recovery first.** On startup the consumer drains its own pending
  entries with `XREADGROUP` history IDs, paging through the PEL with a cursor,
  before reading new entries (`>`).
- **Failure policy.** A SQLite checkpoint failure retains the buffer, ACKs
  nothing, logs the error, pauses new reads with backoff and retries until a
  checkpoint succeeds. The buffer has a hard cap of `10 × CDC_BATCH_MAX` as a
  backpressure guard; pending entries in Redis are the durable buffer.
- **Off the async worker.** Blocking SQLite work runs in `spawn_blocking`, so
  `BLOCK` reads and SIGINT/SIGTERM handling stay responsive.
- **Order and time.** Entries are processed sequentially in Redis stream-ID
  order. Event durations use the event `ts` field (epoch milliseconds UTC);
  `ingested_at_ms` uses the consumer clock at checkpoint time.
- **No data writes.** The consumer never writes TODO hashes or appends to the
  stream; its only Redis writes are consumer-group bookkeeping (`XGROUP` and
  `XACK`).
- **Shutdown.** SIGINT/SIGTERM stops reading, checkpoints the partial buffer
  (ACKing only after commit), logs final counters, and exits 0. A failed
  shutdown checkpoint exits non-zero and leaves entries pending for redelivery.

## Configuration

| Variable | Default | Meaning |
| - | - | - |
| `REDIS_URL` | `redis://127.0.0.1:6379` | Redis URL |
| `REDIS_DB` | `0` | Redis database index (`1` development, `0` Pi) |
| `CDC_STREAM_KEY` | `todo:changes` | Stream key (overridable for tests) |
| `CDC_CONSUMER_NAME` | hostname | Consumer name inside group `cdc-sqlite` |
| `CDC_START_ID` | `0` | Group starting position on first creation (`0` replays history, `$` skips it) |
| `CDC_BATCH_SIZE` | `100` | Maximum entries per `XREADGROUP` |
| `CDC_BLOCK_MS` | `5000` | `BLOCK` timeout in milliseconds |
| `CDC_SQLITE_PATH` | `~/todos_log.db` | SQLite database path (parent directory must exist) |
| `CDC_CHECKPOINT_SECS` | `10` | Checkpoint interval in seconds from the first buffered entry |
| `CDC_BATCH_MAX` | `100` | Maximum entries buffered before a size-triggered checkpoint |

Run locally against the development Redis (Database 1):

```bash
export REDIS_URL=redis://127.0.0.1:6379
export REDIS_DB=1
export CDC_SQLITE_PATH=/path/to/todos_log.db
cargo run -p cdc-consumer
```

The consumer group is created once with `XGROUP CREATE ... MKSTREAM`; an
existing group is kept (its cursor is not reset), so `CDC_START_ID` only
applies on first creation. Delete the group or use a fresh stream key to
replay from a different position.

## Pi deployment

`scripts/deploy.sh --component cdc-consumer` deploys this binary to the
Raspberry Pi like the web app: it uses the `cdc-consumer-armv6l` artifact
(`--from-ci`) or cross-compiles locally (`Cross.toml` installs
`libsqlite3-dev:armhf` so `rusqlite` links the system `libsqlite3` dynamically;
no `bundled` feature), copies it to `~/cdc-consumer`, runs
`scripts/pi/install-cdc-consumer-service.sh` and installs/restarts the
`cdc-consumer` systemd unit with `REDIS_URL`, `REDIS_DB=0`, `HOME` and
`CDC_SQLITE_PATH` (default `<service home>/todos_log.db`). The helper backs up
the previous binary to `/usr/local/bin/cdc-consumer.prev`, never overwrites or
deletes `todos_log.db`, and health-checks service active + startup log +
readable `todos_log` row count. The first deploy replays group `cdc-sqlite`
from `0` (expected one-time catch-up); verify with
`redis-cli -n 0 XLEN todo:changes` against
`sqlite3 -readonly ~/todos_log.db 'SELECT COUNT(*) FROM todos_log;'` plus the
dead-letter count. Rollback restores `.prev` and restarts; the database and
group position stay untouched. See the root README →
"Raspberry Pi / Service Deployment".
