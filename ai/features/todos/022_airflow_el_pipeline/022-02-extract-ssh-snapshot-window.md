# 022-02: Extract Task — SSH Snapshot + scp, 7-Day Window / First-Run Full History

**Feature:** 022 · **Estimate:** 210 minutes · **Depends on:** 022-01

## Goal

A DAG task that produces a local, consistent snapshot of the Pi's `todos_log.db` and reads the events for the run window: last 7 days normally, full history when the raw table is empty.

## Binding decisions (from feature index)

- Consistent snapshot via `sqlite3 .backup` over SSH, then scp. Never copy the live `.db`, never query remotely.
- Host/user/key/paths from env vars only; fail fast naming the missing variable.
- Remote snapshot removed after transfer; local snapshot removed after load, success or failure.

## Work

1. Extract callable in `analytics/dags/` (shared module, unit-testable without Airflow): build ssh/scp commands from env, run snapshot, transfer, verify local file opens as SQLite and `todos_log` exists.
2. Window logic: given logical date and a flag/count from Postgres (`raw_todos_log` empty?), select `WHERE ts_ms >= window_start_ms` (7 days before logical date, UTC epoch ms) or all rows on first run. Window bounds logged every run.
3. Cleanup in `finally`: remote snapshot deleted via ssh, local snapshot deleted after the load task consumes it (path passed via XCom or fixed env path — decide and document; no data in XCom beyond the path and row count).
4. Tests: window boundary (event exactly at start included), first-run detection, missing env var error, snapshot command construction (no real Pi in tests; fake subprocess/filesystem).

## Acceptance criteria

- Manual run against the real Pi extracts the expected window; row count logged matches `SELECT COUNT(*) FROM todos_log WHERE ts_ms >= ...` on the Pi.
- First run (empty raw table) extracts full history; second run extracts only the 7-day window.
- No snapshot file remains on Pi or Mac after success or after an induced failure (e.g. wrong key path).
- No host/user/path literal in code; changing `.env` retargets extraction without code edits.
