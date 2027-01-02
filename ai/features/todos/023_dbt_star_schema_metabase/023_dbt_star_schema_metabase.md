# Feature 023: dbt Star Schema + Metabase (`analytics/`)

**Feature:** 023 · **Branch:** `023_dbt_star_schema_metabase` (spec) · **Total estimated development time: 720 minutes** across four tasks, none over 240 minutes. **Depends on feature 022 merged** (`raw_todos_log` in Postgres, daily Airflow EL).

## Purpose

Feature 022 lands raw CDC events in Postgres. This feature turns them into the star schema defined by the Todoers BI ERD and puts Metabase on top: dbt models for staging, dimensions, and `fac_todos`, dbt tests as the contract enforcement, a DAG task running dbt after EL, and Metabase with saved questions per dimension and initial dashboards. The ERD is binding; this spec does not redesign it.

## Stack (binding)

- **dbt with dbt-postgres**, project under `analytics/dbt/`, run from the Airflow container (or a dbt service in the same compose — decide in 023-01, document why). Profiles read credentials from env vars only; no secrets in repo, same rule as 022.
- **Postgres** from 022's compose; star schema in a dedicated schema (e.g. `bi`), raw stays in its 022 location.
- **Metabase** as a service in the same `docker-compose.yml`, localhost-only, its own application database (separate Postgres database or volume-backed H2 — decide in 023-04; H2 acceptable for personal use if documented, Postgres preferred for durability).

## Decisions (binding for all four tasks)

1. **ERD is the contract.** `dim_date` (`id_date` = `YYYYMMDD` integer, calendar attributes: day, ISO day-of-week, names, `is_weekend`, ISO week, month, `year_month`, quarter, `year_quarter`, semester, year, leap year, day of year; generated 2024-01-01–2030-12-31 plus UNDEFINED id 0), `dim_category`, `dim_version`, `dim_priority`, `dim_operation`, `dim_source`, `dim_todo`, and `fac_todos` at one-row-per-event grain with both date roles (`id_date` scheduled, `id_event_date` event, UTC). Every dimension has UNDEFINED id 0; fact FKs are never NULL (`cloned_from` NULL → 0; empty category → `UNCATEGORIZED`, not UNDEFINED).
2. **Surrogate keys where the ERD says so.** Category/operation/source get surrogate keys via a stable hash or sequence-backed lookup — must be deterministic across full rebuilds (hash of the uppercase natural key preferred; document the choice). Version/priority/todo/date use natural keys as specified. `dim_todo` is Type 1 (latest text wins), per ERD SCD note.
3. **Measure rules are documented in dbt model descriptions and enforced by question design.** `event_count` additive; `is_done`/`time_minutes` are after-state snapshots, never summed across events. The minutes-completed question uses latest-event-per-`id_todo` logic.
4. **dbt tests are part of the deliverable:** `unique` + `not_null` on every PK, `relationships` from every fact FK to its dimension, `accepted_values` where the domain is closed (priority 1–6, `is_done` 0/1), and a singular test that fact row count equals `raw_todos_log` row count.
5. **DAG integration:** dbt runs as a task after the 022 load (`extract >> load >> dbt build`), same daily 02:00 America/Mexico_City schedule and manual trigger. dbt failure fails the run visibly; raw data remains for rerun.
6. **Idempotent rebuilds.** `dbt build` rerun on unchanged raw data produces identical star contents (no duplicate dimension members, stable surrogate keys).

## Tasks

| Task | Title | Estimate |
|---|---|---|
| 023-01 | dbt project scaffold in `analytics/dbt/`, env-var profiles, staging model over `raw_todos_log` | 150 min |
| 023-02 | Dimension models per ERD (incl. generated `dim_date`, UNDEFINED members) + tests | 210 min |
| 023-03 | `fac_todos` model, relationships/singular tests, DAG dbt task after EL | 180 min |
| 023-04 | Metabase in compose, saved questions per dimension, initial dashboards, runbook | 180 min |
| | **Total** | **720 min** |

Tasks are implemented in order; each is its own branch and pull request, and each logs its row in `timing.csv` per AGENTS.md.

## Out of scope

- Changes to the 022 EL contract or `raw_todos_log` shape.
- Mexican holiday attributes in `dim_date` (ERD v1 exclusion), Type 2 SCD for `dim_todo`.
- Exposing Metabase beyond localhost; multi-user permissions.
- Alerts, subscriptions, or scheduled Metabase emails.
