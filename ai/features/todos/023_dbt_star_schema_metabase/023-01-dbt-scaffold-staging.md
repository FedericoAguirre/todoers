# 023-01: dbt Project Scaffold + Staging Model

**Feature:** 023 · **Estimate:** 150 minutes · **Depends on:** feature 022 merged

## Goal

A dbt project in `analytics/dbt/` that connects to the 022 Postgres using env vars only and exposes a typed staging model over `raw_todos_log`.

## Binding decisions (from feature index)

- dbt-postgres; profiles from env vars; no secrets in repo.
- Decide and document: dbt runs inside the Airflow container vs its own compose service.

## Work

1. `analytics/dbt/` project: `dbt_project.yml`, models folder layout (`staging/`, `marts/`), `profiles.yml` using `env_var()` for host/port/db/user/password/schema, pinned dbt version in the image/requirements.
2. Source definition for `raw_todos_log` with freshness check on `ingested_at_ms` (warn/error thresholds documented).
3. `stg_todos_log` model: faithful columns, typed casts, derived `event_ts`/`ingested_ts` (UTC timestamps from epoch ms), `id_date` (`YYYYMMDD` int from `date`), `id_event_date` (from `ts_ms` UTC), uppercase category/op/source, empty category → `UNCATEGORIZED`, `cloned_from` NULL → 0. No filtering; grain preserved.
4. `dbt build` (or `dbt run` + `dbt test` on staging) green against real 022 data; staging row count equals raw.

## Acceptance criteria

- Clean checkout + `.env` → `dbt build` succeeds; removing a credential env var fails with a clear message.
- Staging preserves grain: count and `stream_id` set identical to `raw_todos_log`.
- Derived keys spot-checked: known `date` → correct `YYYYMMDD`; known `ts_ms` → correct UTC event date.
- No secret/host literal in the dbt project.
