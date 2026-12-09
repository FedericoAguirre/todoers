# 015 — Performance Improvements

Performance specifications for the todoers app, written from the performance analysis of 2026-12-08 (codebase at `main` v1.2.0, commit `00baf8f`).

## Context

The analysis found the expensive work is already done: day and history reads use `SCAN` + pipelined `HGETALL` batches (feature 008), and the connection holder is a `ConnectionManager` with automatic reconnect (feature 009). What remains is not CPU work but **redundant round trips to Redis** and a few HTTP details. Each story below fixes one of those points. The stories are independent of each other unless stated otherwise; the suggested order is numeric.

## Stories

| # | Story | File | Estimate |
|---|-------|------|----------|
| 015-01 | Eliminate the double day load (`has_recorded` from already-loaded TODOs) | `015-01-eliminate-double-day-load.md` | 60 min |
| 015-02 | Single-read edit handlers (description / done / category) | `015-02-single-read-edit-handlers.md` | 150 min |
| 015-03 | Static assets without per-request copy and with immutable caching | `015-03-static-assets-cache.md` | 60 min |
| 015-04 | Release profile tuning (`[profile.release]`) | `015-04-release-profile-tuning.md` | 45 min |
| 015-05 | Pipelined bulk saves (`save_many` for clone and import) | `015-05-pipelined-bulk-saves.md` | 180 min |
| 015-06 | Reports cache with invalidation on every write | `015-06-reports-cache-write-invalidation.md` | 210 min |
| 015-07 | HTTP response compression with `tower-http` | `015-07-http-compression-tower-http.md` | 150 min |
| 015-08 | Category membership check via `SISMEMBER` | `015-08-category-membership-sismember.md` | 45 min |

**Total estimated development time: 900 minutes (15 hours).**

## Decisions recorded here

- **015-06 introduces a cache.** AGENTS.md §3 states reports have "no index and no cache" and §8 requires a decision before adding one. This index and story 015-06 are that decision: a cache is allowed only with invalidation on every write, as specified in 015-06.
- **015-07 introduces a new crate (`tower-http`).** AGENTS.md §2 and constitution Principle II require a written justification recorded in the spec. Story 015-07 records that justification, and amends AGENTS.md and `.specify/memory/constitution.md` (PATCH version bump) so `tower-http` is an approved dependency.

## Rules for every story

- Each story is implemented on its own git branch (`015_<slug>`), created from `main`.
- Time is logged in `timing.csv` (repository root) when the work is done, one row per story.
- Before pushing: `cargo fmt`, `cargo clippy` (no warnings), `cargo test` green, and a manual pass of the acceptance criteria on macOS plus the happy path on the Pi (AGENTS.md §8).
- No story changes the Redis schema, the HTTP routes, or the user-visible behaviour except where its acceptance criteria say so.
- No new crate except `tower-http` in 015-07. No connection pool. No index.
