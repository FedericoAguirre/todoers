# 023-04: Metabase — Saved Questions per Dimension + Initial Dashboards

**Feature:** 023 · **Estimate:** 180 minutes · **Depends on:** 023-03

## Goal

Metabase in the compose stack, connected to the star schema, with saved questions per dimension and dashboards Federico actually opens.

## Binding decisions (from feature index)

- Metabase localhost-only; application DB choice (separate Postgres DB preferred, H2 documented if chosen) decided and documented here.
- Questions encode measure rules: minutes completed uses latest-event-per-`id_todo`, never a raw sum of `time_minutes`.

## Work

1. `metabase` service in `analytics/docker-compose.yml`: pinned version, env-var config, volume for app data, localhost binding, connected to the warehouse Postgres (read-only DB user for Metabase if feasible without over-engineering; document either way).
2. Saved questions per dimension, at minimum: events by operation over time; completion rate by category; minutes completed per week (latest-event logic, scheduled-date basis — state the basis in the question description); todos by priority and done state; activity by source and version; weekend vs weekday completions (`dim_date.is_weekend`).
3. Dashboards: one operational (events, operations, sources) and one personal-productivity (minutes/week, completion by category, weekend pattern), built from the saved questions.
4. Runbook section in `analytics/README.md`: first Metabase setup, reconnecting the warehouse, where questions/dashboards live, backup note for Metabase app data. Export/serialization of questions if practical; otherwise document that they live in Metabase app DB and how it is backed up.

## Acceptance criteria

- `docker compose up` → Metabase on localhost, warehouse connected, star tables visible with friendly names where set.
- Minutes-per-week question verified against a hand-checked SQL query on raw data for one week; no double-counting from multiple events per todo.
- Both dashboards render with real data; every question description states its measure basis.
- No credentials in repo; Metabase not reachable beyond localhost.
