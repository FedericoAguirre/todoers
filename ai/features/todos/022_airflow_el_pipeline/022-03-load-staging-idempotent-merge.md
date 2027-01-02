# 022-03: Load Task — Staging + Idempotent Merge, DAG Wiring and Schedule

**Feature:** 022 · **Estimate:** 180 minutes · **Depends on:** 022-02

## Goal

Extracted events land in Postgres `raw_todos_log` idempotently, and the DAG runs daily at 02:00 America/Mexico_City with manual trigger allowed.

## Binding decisions (from feature index)

- `raw_todos_log` mirrors `todos_log` columns exactly, `stream_id` PRIMARY KEY.
- Staging table truncated per run; merge `INSERT ... ON CONFLICT (stream_id) DO NOTHING` in one transaction.
- Schedule `0 2 * * *`, `start_date` 2027-01-04, `catchup=False`, timezone America/Mexico_City; retries 2 × 5 min.

## Work

1. DDL for `raw_todos_log` + staging, created idempotently (`CREATE TABLE IF NOT EXISTS`) by the load task or an init step; column types mapped faithfully (TEXT/INTEGER, `cloned_from` nullable).
2. Load callable: read snapshot rows (stdlib `sqlite3`), bulk-insert into staging, merge in one transaction, log extracted/staged/inserted/skipped-duplicate counts.
3. DAG definition: extract >> load, schedule/timezone/start_date/catchup as decided, `max_active_runs=1`, tags for discoverability. Manual trigger works with no conf.
4. Tests: merge idempotency (same window twice → zero new rows), overlapping windows, empty window success, transaction rollback on induced failure leaves raw untouched.

## Acceptance criteria

- Two consecutive manual runs: second inserts 0 rows; counts reconcile with the Pi for the window.
- Full-history first run followed by a window run: no duplicates, `stream_id` uniqueness holds.
- DAG appears scheduled 02:00 America/Mexico_City, next run correct across a DST boundary check (Mexico no longer observes DST; verify the tz database behavior is still explicit).
- Killing the load mid-merge leaves `raw_todos_log` exactly as before the run.
