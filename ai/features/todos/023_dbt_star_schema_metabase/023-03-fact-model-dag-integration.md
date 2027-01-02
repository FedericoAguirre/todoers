# 023-03: `fac_todos` Model, Tests, and DAG Integration

**Feature:** 023 · **Estimate:** 180 minutes · **Depends on:** 023-02

## Goal

The fact table at one-row-per-event grain with both date roles, contract tests, and dbt running in the daily DAG after EL.

## Binding decisions (from feature index)

- Fact FKs never NULL; `id_cloned_from` 0 when not a clone; empty category resolves to `UNCATEGORIZED`.
- Measure rules documented in model description: `event_count` additive; `is_done`/`time_minutes` after-state snapshots, not additive.
- DAG: `extract >> load >> dbt build`, same 02:00 America/Mexico_City schedule, manual trigger.

## Work

1. `fac_todos` model from staging joined to dimensions: `id_fact_todos` = `stream_id`, all FKs, `event_ts`, `ingested_ts`, `is_done`, `time_minutes`, `event_count = 1`.
2. Tests: PK unique/not_null, `relationships` for every FK, `accepted_values` `is_done` 0/1, singular test fact count = raw count, singular test no NULL FKs.
3. DAG change in `analytics/dags/`: dbt task after load (BashOperator or Cosmos-free simple invocation per 023-01 decision), failure fails the run, logs visible in Airflow.
4. Verification: manual DAG run end to end; rerun idempotency (star contents unchanged); a new event on the Pi appears in `fac_todos` after the next run.

## Acceptance criteria

- `dbt build` green including relationships and singular tests; fact count equals raw count.
- Every fact FK resolves, including clones (`id_cloned_from` → real todo or 0) and uncategorized todos.
- Daily DAG run produces extract, load, and dbt success in order; dbt failure is visible as a failed run, raw data intact for rerun.
- Measure-rule warning present in the `fac_todos` model description.
