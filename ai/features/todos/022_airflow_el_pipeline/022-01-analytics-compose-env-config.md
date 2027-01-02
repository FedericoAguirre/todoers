# 022-01: `analytics/` Compose — Airflow Standalone + Postgres, Env-Var Config

**Feature:** 022 · **Estimate:** 180 minutes · **Depends on:** nothing (first task)

## Goal

`docker compose up` in `analytics/` brings up Airflow standalone and Postgres on the Mac, configured exclusively through environment variables, with no secret or host value anywhere in the repo.

## Binding decisions (from feature index)

- Airflow standalone, single container, pinned image version; metadata in its own SQLite.
- Postgres in the same compose, pinned major version, named volume, localhost-only port binding.
- All config via env vars from a gitignored `.env`; `.env.example` carries placeholders only.

## Work

1. `analytics/docker-compose.yml`: `airflow` service (`airflow standalone`, DAGs volume-mounted from `analytics/dags/`, port bound to 127.0.0.1) and `postgres` service (named volume `analytics_pgdata`, healthcheck, 127.0.0.1 binding). Credentials interpolated from env with `${VAR:?error}` so compose fails fast when unset.
2. `analytics/.env.example`: every variable the stack and DAG need — Pi host, SSH user, SSH key path, remote DB path, local snapshot path, Postgres host/port/db/user/password — placeholder values only, each with a one-line comment. `analytics/.gitignore` (or root) ignores `.env` and snapshot files.
3. SSH access from the Airflow container: key mounted read-only from the path in env, `known_hosts` handling documented (no `StrictHostKeyChecking=no` silently baked in; if used, it is an explicit env-driven choice documented in the README).
4. Smoke DAG or healthcheck proving Airflow parses DAGs from the mounted folder and can reach Postgres.

## Acceptance criteria

- Fresh clone + copied `.env` (real values) + `docker compose up` → Airflow UI on localhost, Postgres accepting connections, both healthy.
- `git grep` over the repo finds no real host, user, key path, or password; only placeholders.
- Removing any required variable from `.env` fails compose/DAG startup with a message naming the variable, not a stack trace hunt.
- `docker compose down` + `up` preserves Postgres data (volume), Airflow metadata loss is acceptable and documented.
