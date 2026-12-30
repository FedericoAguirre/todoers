# User Story: SQLite Store Layer for the CDC Sink

**Feature:** 021-01 · **Branch:** `021_01_sqlite_store` · **Estimated Development Time: 210 minutes** (110 implementation + 70 tests + 30 verification)

## Context

The consumer base (020-03) hands parsed `ChangeEvent`s to a `ChangeHandler`. This task builds the persistence layer behind that seam in isolation: opening the SQLite database, creating the schema, and inserting events idempotently. Wiring it into the read loop with batch checkpointing is 021-02; nothing consumes differently yet.

## Decision (binding)

- Add `rusqlite` to `apps/cdc-consumer` **without** the `bundled` feature, linking the system `libsqlite3` (3.34.1 on the Pi, macOS system SQLite locally). It is the only new direct dependency. Record the justification in the manifest comment, per the constitution's dependency rule.
- Pin `rusqlite = "0.40"` (resolves to 0.40.1, libsqlite3-sys 0.38.x). Do not use the latest rusqlite: from 0.41.0 the minimum supported SQLite is 3.45.3, which the Pi (3.34.1) does not have; 0.40.x is the last line supporting 3.34.1, verified against each version's README. Upgrading rusqlite past 0.40 requires upgrading the Pi's SQLite first, or revisiting the no-`bundled` decision. Manifest form, matching the existing comment style:

  ```toml
  # Pinned to 0.40.x: last rusqlite line supporting SQLite 3.34.1 (the Pi's
  # system libsqlite3, linked without `bundled`). 0.41+ requires >= 3.45.3.
  rusqlite = "0.40"
  ```
- A `SqliteStore` type owns the connection: open path from config (`CDC_SQLITE_PATH`, default `~/todos_log.db` resolved against the service user's home), fail fast with a clear error if the directory does not exist or the file cannot be opened.
- At open: `PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=5000;` and idempotent schema creation for `todos_log`, `todos_log_dead_letter`, and `schema_version` (version 1), with the columns and indexes from the feature index. Only SQLite 3.34.1 features.
- Insert API takes a slice of `(stream_id, ChangeEvent)` and writes it in **one transaction** using `INSERT OR IGNORE` on `stream_id`; returns how many rows were actually inserted vs ignored as duplicates. A dead-letter insert API stores raw fields and reason the same way.
- The store is synchronous (rusqlite is blocking); it must not be called on a tokio worker thread in a way that blocks the runtime — 021-02 decides the execution context (`spawn_blocking` or a dedicated thread), this task keeps the API plain and testable.

## User Story

As the data architect building the analytical store, I want a tested SQLite layer that persists CDC events idempotently, so the batch handler in the next task only decides *when* to checkpoint, never *how* to write safely.

## Acceptance Criteria

- Opening a fresh path creates the database with `todos_log`, `todos_log_dead_letter`, `schema_version=1`, both indexes, WAL mode on; reopening an existing database is a no-op that preserves rows.
- Inserting a batch of events writes one row per event with field-for-field values (including `time_minutes` 0 and 45, NULL `cloned_from`, Unicode descriptions, `is_done` as 0/1).
- Re-inserting the same batch inserts 0 new rows and reports them as ignored duplicates; a mixed batch inserts only the new stream IDs.
- A failure mid-batch (simulated) rolls back the whole transaction: no partial batch in `todos_log`.
- Dead-letter insert stores stream ID, raw fields, and reason; duplicates are ignored the same way.
- Bad path (missing directory, unwritable) fails at open with an error naming the path; no panic.
- `cargo tree -p cdc-consumer` shows `rusqlite`/`libsqlite3-sys` as the only new crates; no `bundled` feature anywhere in the workspace.
- `cargo tree -p cdc-consumer -i libsqlite3-sys` shows libsqlite3-sys 0.38.x (not 0.39+), and the manifest comment records why rusqlite is pinned to 0.40.x.
- Existing workspace suite stays green.

## Architectural Notes

- Prepared statements reused across the batch; one transaction per checkpoint is the unit of durability the ACK discipline relies on.
- `ingested_at_ms` is consumer wall clock, injected as a parameter so tests are deterministic (same clock-injection style as the 018 writer).
- Do not add a migration framework. `schema_version` plus `CREATE TABLE IF NOT EXISTS` is the whole mechanism until a v2 schema exists.

## Tests

- Store tests against temp-file databases: fresh create, reopen, batch insert, duplicate absorption, rollback on failure, dead-letter round-trip, bad-path error.
- Schema assertions: table/column names and indexes via `PRAGMA table_info`/`index_list`, WAL mode via `PRAGMA journal_mode`.
- Full workspace suite green.

## Verification

- `cargo test` from root, `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` clean.
- Manual: point `CDC_SQLITE_PATH` at a temp file, run store tests, inspect with `sqlite3` CLI (`.schema`, a `SELECT` over inserted rows).

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 021_01_sqlite_store
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=021_01_sqlite_store`, `Kind=implementation`, `MinutesEstimation=210`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
