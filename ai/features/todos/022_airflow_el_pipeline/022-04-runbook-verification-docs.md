# 022-04: Runbook, Verification, and Docs

**Feature:** 022 · **Estimate:** 90 minutes · **Depends on:** 022-03

## Goal

Federico can run, verify, and tear down the EL pipeline from the README alone, and the feature closes with reconciliation evidence.

## Work

1. `analytics/README.md` runbook: prerequisites (Docker, SSH key to the Pi, `sqlite3` on the Pi), `.env` setup, compose up, first run (full history), manual trigger, daily schedule, verification queries (Pi count vs `raw_todos_log` count, latest `ts_ms` both sides), common failures (SSH auth, missing env var, Postgres volume), teardown preserving data.
2. End-to-end verification on the Mac against the real Pi: first full load, rerun idempotency, next-day window run (or simulated logical date), counts recorded in the PR description.
3. Root README/AGENTS.md pointers: `analytics/` exists, what it does, that feature 023 builds on `raw_todos_log`. No credentials or host values in docs.

## Acceptance criteria

- Runbook followed from a clean state reaches a successful load without undocumented steps.
- Reconciliation numbers (Pi vs Postgres, full and window) recorded; duplicates zero.
- Docs contain placeholders only; `git grep` clean for real host/user/paths.
