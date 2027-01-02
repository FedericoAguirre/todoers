# Feature 022: Airflow EL Pipeline (`analytics/`)

**Feature:** 022 · **Branch:** `022_airflow_el_pipeline` (spec) · **Total estimated development time: 660 minutes** across four tasks, none over 240 minutes.

## Purpose

Feature 021 landed the CDC sink: `~/todos_log.db` on the Raspberry Pi, one row per event. This feature builds the extract-load half of BI: an Airflow DAG running on the Mac that takes a consistent snapshot of `todos_log.db` over SSH, loads raw events into Postgres with a 7-day sliding window (full history on first run), idempotently. Feature 023 builds the dbt star schema and Metabase on top of the raw table this feature produces. Nothing here runs on the Pi beyond the snapshot command; the Pi (B Rev 2, 512 MB) cannot host Airflow and must not be asked to.

## Stack (binding)

- **Code lives in the monorepo under `analytics/`** (compose, DAGs, SQL). No changes to `apps/`, `crates/`, or the event schema.
- **Airflow standalone in Docker on the Mac**: single container (`airflow standalone`), official image pinned to a concrete version in the compose file. Not the full CeleryExecutor compose; one DAG does not justify a cluster.
- **Postgres in the same `docker-compose.yml`**, named local volume, pinned major version. It is the BI warehouse; Airflow's own metadata stays in its standalone SQLite, separate from the warehouse.
- **Extraction: consistent snapshot + scp.** `ssh <pi> "sqlite3 ~/todos_log.db \".backup /tmp/todos_log_snapshot.db\""` then `scp` to the Mac. Never copy the live `.db` file directly (WAL state makes a raw copy inconsistent), never query SQLite remotely.
- **Python** for DAG code; stdlib `sqlite3` to read the snapshot, `psycopg` (or the Airflow Postgres provider) to load. Minimal dependencies, pinned in the image/compose.

## Decisions (binding for all four tasks)

1. **No secrets, hosts, or paths in code or repo.** Pi host, SSH user, key path, remote DB path, snapshot paths, and Postgres credentials come only from environment variables, injected via a gitignored `.env`. The repo carries `.env.example` with placeholders only. The DAG fails fast with a clear message naming the missing variable (never its value). No Airflow Connections/Variables holding credentials either; env vars are the single mechanism.
2. **Schedule: daily 02:00 America/Mexico_City, manual trigger allowed.** `schedule="0 2 * * *"`, `start_date` **2027-01-04**, `catchup=False`, timezone-aware (`pendulum.timezone("America/Mexico_City")`). Manual runs from the UI/CLI are first-class, not a workaround.
3. **Sliding window 7 days + full history on first run.** Each run extracts events with `ts_ms` in the last 7 days relative to the run's logical date. If the raw table is empty (first run), extract the full history instead. The window covers late-arriving events and reruns; correctness does not depend on run timing.
4. **Idempotent merge.** Raw table `raw_todos_log` in Postgres mirrors `todos_log` columns exactly, `stream_id` PRIMARY KEY. Load is `INSERT ... ON CONFLICT (stream_id) DO NOTHING`. Re-running any window, or the full history, inserts zero duplicates. Events are immutable; no updates, no deletes.
5. **Staging then merge, one transaction.** Extract lands in a staging table (truncated per run), then merges into `raw_todos_log` in a single transaction. A failed run leaves the raw table untouched.
6. **Snapshot hygiene.** The remote snapshot file is removed after transfer; the local snapshot is removed after load (success or failure). No stale copies of production data accumulate on either machine.
7. **Fail loud, retry bounded.** SSH/scp/load failures fail the task; Airflow retries: 2, 5 minutes apart. No silent skips: an empty window is a successful run that logs zero rows, distinguishable from failure.
8. **Runbook in `analytics/README.md`**: prerequisites (Docker, SSH key access to the Pi), `.env` setup from `.env.example`, compose up, first-run full load, manual trigger, how to verify row counts against the Pi (`SELECT COUNT(*) FROM todos_log` vs `raw_todos_log`), and teardown that preserves the Postgres volume.

## Tasks

| Task | Title | Estimate |
|---|---|---|
| 022-01 | `analytics/` compose: Airflow standalone + Postgres, env-var config, `.env.example` | 180 min |
| 022-02 | Extract task: SSH snapshot (`.backup`) + scp, 7-day window / first-run full history | 210 min |
| 022-03 | Load task: staging + idempotent merge into `raw_todos_log`, DAG wiring and schedule | 180 min |
| 022-04 | Runbook, verification (rerun idempotency, count reconciliation), docs | 90 min |
| | **Total** | **660 min** |

Tasks are implemented in order; each is its own branch and pull request, and each logs its row in `timing.csv` per AGENTS.md.

## Out of scope

- Star schema, dbt models, and Metabase — feature 023.
- Any change on the Pi (no new service, no schema change, no retention).
- Real-time/streaming ingestion; daily batch is the contract.
- Backfill UI or parameterized windows beyond manual trigger.
- Exposing Airflow/Postgres beyond localhost on the Mac.
