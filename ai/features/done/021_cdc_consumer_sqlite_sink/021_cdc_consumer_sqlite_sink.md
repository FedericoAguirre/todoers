# Feature 021: CDC Consumer SQLite Sink (`todos_log`)

**Feature:** 021 · **Branch:** `021_cdc_consumer_sqlite_sink` (spec) · **Total estimated development time: 690 minutes** across four tasks, none over 240 minutes.

## Purpose

Feature 020 built the consumer base: a Rust binary reading `todo:changes` through a consumer group with ACK discipline and a `ChangeHandler` seam, logging events only. This feature replaces the logging handler with a real sink: every CDC event is persisted into a SQLite table, `todos_log`, in batches checkpointed every 10 seconds. The SQLite file becomes the analytical store a later BI feature (Metabase) reads; Metabase itself is out of scope here.

Development is local (Mac, Docker Redis DB 1); production is the Raspberry Pi B+ (32-bit ARMv6, `192.168.100.254`), deployed like the todoers app: release binary for ARMv6, systemd service, same deploy pattern.

## Stack (binding)

- **Rust**, existing `apps/cdc-consumer` in the monorepo; no new app, no producer changes, event schema v1 unchanged.
- **Redis 6.2.x** on the Pi (the stream and consumer groups already run there).
- **SQLite 3.34.1**, the system library already installed on the Pi. The consumer links it through `rusqlite` **without** the `bundled` feature, pinned to **0.40.x** — the last rusqlite line supporting SQLite 3.34.1 (0.41+ requires 3.45.3 or newer, which the Pi does not have). Minimal crates rule: `rusqlite` (+ its `libsqlite3-sys`) is the only new direct dependency; no sqlx, no ORM, no migration framework.
- Local development links the macOS system SQLite the same way; the schema must only use features available in 3.34.1 (no `STRICT` tables, no generated-column tricks beyond 3.31, `RETURNING` is available but not required).

## Decisions (binding for all four tasks)

1. **New consumer group `cdc-sqlite`, starting at `0`.** The 020 logging consumer already ACKed history under group `cdc-consumer`; reusing it would silently skip every past event. The sink gets its own group so first deployment replays the full stream into SQLite. `CDC_START_ID` remains configurable for tests and deliberate resets. The old group is left in place (harmless; deleting it is a manual Redis operation, not code).
2. **One row per event in `todos_log`.** Columns mirror the event schema plus ingestion metadata:

   | Column | Type | Source |
   |---|---|---|
   | `stream_id` | TEXT PRIMARY KEY | Redis stream entry ID |
   | `v` | INTEGER | event schema version |
   | `ts_ms` | INTEGER | event `ts` (epoch ms UTC) |
   | `op` | TEXT | `created`/`updated`/`completed`/`reopened`/`deleted`/`baseline` |
   | `todo_id` | INTEGER | stable id |
   | `date` | TEXT | planned date `YYYY-MM-DD` |
   | `priority` | INTEGER | priority after change |
   | `todo` | TEXT | description after change |
   | `category` | TEXT | category after change |
   | `is_done` | INTEGER | 0/1 |
   | `time_minutes` | INTEGER | 0..=10080, as emitted |
   | `cloned_from` | INTEGER NULL | source id or NULL |
   | `source` | TEXT | `app`/`clone`/`import` |
   | `ingested_at_ms` | INTEGER | consumer wall clock at insert |

   Indexes: `(todo_id, ts_ms)` for per-task history and `(op, ts_ms)` for BI filters. No current-state table in this feature; BI derives state from the log.
3. **Idempotent inserts.** `INSERT OR IGNORE` on the `stream_id` primary key. Delivery is at-least-once (020 contract): a crash between SQLite commit and `XACK` redelivers the batch, and the sink must absorb it without duplicates or errors. Row count after replaying the same stream twice is identical.
4. **Batch checkpoint: 10 seconds or 100 events, whichever first.** The handler buffers parsed events; a checkpoint writes the buffer in **one SQLite transaction**, then ACKs exactly the entries in that batch. ACK never precedes commit. On graceful shutdown the partial batch is checkpointed before exit. Configurable: `CDC_CHECKPOINT_SECS` (default 10), `CDC_BATCH_MAX` (default 100). This changes the 020 handler contract from per-event ACK to per-batch ACK; the read loop's pending-recovery semantics stay as built.
5. **Dead-letter table for malformed entries.** A poison entry is written to `todos_log_dead_letter` (`stream_id` PK, `raw_fields` as `key=value` lines or JSON text built without a serde dependency, `reason`, `ingested_at_ms`), then ACKed. Nothing is silently dropped; the 020 log line remains as well.
6. **Database location:** `~/todos_log.db` in the service user's home on the Pi (beside where deploy stages binaries), overridable with `CDC_SQLITE_PATH` (required for local dev and tests; tests always use a temp file). The directory must exist; the consumer fails fast with a clear error if it cannot open the database.
7. **SQLite settings:** WAL journal mode and `synchronous=NORMAL` at open, so a future Metabase can read while the consumer writes. Schema creation is idempotent (`CREATE TABLE IF NOT EXISTS`) at startup; a `schema_version` table records version 1 for future migrations.
8. **Deployment mirrors todoers:** ARMv6 release binary from the existing release workflow, systemd unit `cdc-consumer`, deploy script pattern extended (not a parallel mechanism). The ARMv6 build must link the system `libsqlite3`: proving that in CI/release is part of 021-03, not an afterthought. If the cross image cannot provide an ARMv6 `libsqlite3`, that task stops and reports instead of silently switching to `bundled`.
9. **Failure policy:** SQLite write failure (disk full, locked beyond busy-timeout, corrupt) fails the checkpoint, entries stay pending, error is logged, and the consumer retries on the next checkpoint tick with the buffer intact. It never ACKs unwritten events and never drops the buffer to make progress.

## Tasks

| Task | Title | Estimate |
|---|---|---|
| 021-01 | SQLite store layer: schema, `rusqlite` system linking, idempotent insert | 210 min |
| 021-02 | Batch checkpoint handler: 10 s / 100 events, group `cdc-sqlite`, dead letter | 210 min |
| 021-03 | Pi deployment: ARMv6 release linking, systemd unit, deploy script | 180 min |
| 021-04 | Documentation (README, AGENTS.md) and end-to-end verification | 90 min |
| | **Total** | **690 min** |

Tasks are implemented in order; each is its own branch and pull request, and each logs its row in `timing.csv` per AGENTS.md §9.

## Out of scope

- Metabase, dashboards, and BI models/views — the next feature reads `todos_log`.
- A current-state/materialized table, compaction, or retention of `todos_log`.
- Event schema v2 or any producer change.
- Backfilling anything not in the stream; baseline events land as ordinary rows with `op='baseline'`.
- Deleting the old `cdc-consumer` consumer group.
