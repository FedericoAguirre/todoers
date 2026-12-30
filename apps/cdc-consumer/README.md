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

## Schemas

`todos_log` — one row per stream entry (event schema v1 + ingestion metadata):

| Column | Type | Source |
| - | - | - |
| `stream_id` | TEXT PRIMARY KEY | Redis stream entry ID (idempotency key) |
| `v` | INTEGER | event schema version (always `1`) |
| `ts_ms` | INTEGER | event `ts`, epoch ms UTC |
| `op` | TEXT | `created`/`updated`/`completed`/`reopened`/`deleted`/`baseline` |
| `todo_id` | INTEGER | stable TODO id |
| `date` | TEXT | planned date `YYYY-MM-DD` |
| `priority` | INTEGER | priority after the change |
| `todo` | TEXT | description after the change |
| `category` | TEXT | category after the change |
| `is_done` | INTEGER | `0`/`1` |
| `time_minutes` | INTEGER | `0..=10080`, exactly as emitted |
| `cloned_from` | INTEGER NULL | source id for clone events, else NULL |
| `source` | TEXT | `app`/`clone`/`import` |
| `ingested_at_ms` | INTEGER | consumer clock at checkpoint time |

Indexes: `idx_todos_log_todo_id_ts (todo_id, ts_ms)` and
`idx_todos_log_op_ts (op, ts_ms)`. There is no current-state table; state is
derived from the log.

`todos_log_dead_letter` — `stream_id` TEXT PRIMARY KEY, `raw_fields` TEXT
(the entry's fields as `key=value` lines, sorted by field name), `reason` TEXT,
`ingested_at_ms` INTEGER.

`schema_version` — one row with the current version (`1`). The database is
opened with WAL journal mode, `synchronous=NORMAL` and a 5 s busy timeout, and
the schema is created idempotently at open. Only SQLite 3.34.1-compatible
features are used: the Pi links its system `libsqlite3` and the `bundled`
feature is never enabled.

### Changing the schema

Bump the version and migrate inside `SqliteStore::open`, next to the
idempotent `CREATE TABLE IF NOT EXISTS` block: read `schema_version`, apply the
migration only when the stored version is older, then write the new version —
all in one transaction. Never rely on `ALTER` being re-runnable, and never
change a column that a deployed consumer is still writing: producer
(`crates/todo-domain`) and consumer must move in the same pull request.

## Freshness

A checkpoint fires at most `CDC_CHECKPOINT_SECS` (10 s by default) after the
first buffered entry, so a reader of `todos_log` sees data up to ~10 s behind
the stream. The interval bounds analytical freshness, not correctness.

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

## Operate, verify, back up, reset

```bash
sqlite3 -readonly "$CDC_SQLITE_PATH" 'SELECT COUNT(*) FROM todos_log;'
sqlite3 -readonly "$CDC_SQLITE_PATH" 'SELECT op, COUNT(*) FROM todos_log GROUP BY op;'
sqlite3 -readonly "$CDC_SQLITE_PATH" 'SELECT stream_id, reason FROM todos_log_dead_letter;'
redis-cli -n 1 XLEN todo:changes
redis-cli -n 1 XPENDING todo:changes cdc-sqlite     # 0 after a checkpoint
```

After a catch-up or a restart, `todos_log` row count equals `XLEN todo:changes`
minus the dead-letter rows, and `XPENDING` is `0`.

**Force a full replay** (also the way to prove idempotency): stop the consumer,
rewind the group cursor, start it again.

```bash
redis-cli -n 1 XGROUP SETID todo:changes cdc-sqlite 0
```

Every entry is redelivered and absorbed by `INSERT OR IGNORE`, so no new rows
appear (the journal shows `duplicates=` equal to the batch size).
`XGROUP DESTROY todo:changes cdc-sqlite` makes the next start recreate the
group at `CDC_START_ID` (`0` replays history, `$` skips it).

**Backup.** WAL means three files (`todos_log.db`, `-wal`, `-shm`). Copy the
database together with its `-wal` while the consumer is stopped, or take a
consistent online copy with `sqlite3 "$CDC_SQLITE_PATH" ".backup
/tmp/todos_log-backup.db"`; `-shm` is regenerated. No rotation or automated
backup exists in this feature.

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
