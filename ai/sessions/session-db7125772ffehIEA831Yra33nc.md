# ConnectionManager Redis reconnect — session summary

**Session ID:** ses_db7125772ffehIEA831Yra33nc
**Created:** 12/05/2026, 7:17:44 p.m.
**Updated:** 12/05/2026, 7:32:56 p.m.
**Model:** opencode / big-pickle
**Scope:** Implement `ai/features/todos/009_Use_ConnectionManager_for_reconnect.md`, log implementation timing, move the completed spec to `ai/features/done/`, and prepare the branch for a PR.

---

## Requests

1. Implement the spec in `ai/features/todos/009_Use_ConnectionManager_for_reconnect.md`.
2. Create a git branch for the implementation.
3. Log time in `timing.csv`.
4. Compact the session, save it under `ai/sessions/`, move 009 to the done folder, update `timing.csv`, commit, and prepare the PR.

## Decisions

- **Connection holder only:** `redis_client::connect` returns `redis::aio::ConnectionManager`; both Redis repositories hold it and keep the clone-per-call pattern. No command call sites, repository traits, or `MemoryTodoRepository` changed.
- **Database survives reconnects:** the configured `REDIS_DB` is written into the Redis client (`ConnectionInfo::redis.db`) instead of being sent as a one-off `SELECT`, so the initial connection and every reconnect select the same database. `REDIS_DB` still wins over a database embedded in `REDIS_URL`, matching the previous behavior.
- **Fail-fast startup preserved:** after creating the manager the app issues an explicit `PING`; if Redis is unreachable the process still exits with `failed to connect to Redis`.
- **Bounded reconnect (deviation from the spec):** the spec marked retry/backoff tuning as out of scope, but the manager defaults retry six times with a 100× factor. Measured against a stopped Docker Redis, a request blocked for minutes, breaking the "never hang" criterion. The manager now uses one short retry and a 2 s connection timeout; a request fails within seconds and the next request retries the reconnect.
- **Spec's "no new crates" note is inaccurate:** `aio::ConnectionManager` is gated behind the existing redis `connection-manager` feature, so that feature is enabled. It adds no new direct dependency, only transitive crates already owned by `redis` (`arc-swap`, `backon`, `futures-channel`, `fastrand`).
- **Tolerant day reads preserved:** `list_for_date` still returns an empty day on a failed SCAN/hash read; `list_all` still surfaces `RepositoryError`, and writes still return `Err`.
- **Tests:** the existing suite stays green; a new non-ignored test proves an unreachable Redis errors in under 5 s, and an ignored live test kills all normal server connections with `CLIENT KILL ... SKIPME yes` and proves the same manager serves reads and writes again from Database 15.

## Implementation

| File | Change |
| - | - |
| `src/data/redis_client.rs` | Returns `ConnectionManager`, encodes the configured database in the client, pings at startup, bounds reconnect attempts (1 retry, 2 s timeout), adds database/fail-fast/reconnect tests. |
| `src/data/redis_todo_repository.rs` | Field and constructor take a `ConnectionManager`; the live-test helper now goes through `redis_client::connect` on Database 15. |
| `src/data/redis_category_repository.rs` | Field and constructor take a `ConnectionManager`; no behavior change. |
| `Cargo.toml` / `Cargo.lock` | Enable the existing redis `connection-manager` feature; four transitive crates added, no new direct dependency. |
| `README.md` | Documents automatic reconnect, database selection on reconnect, bounded failure behavior, the new live-test command and the manual stop/start check. |
| `AGENTS.md` | Adds the `ConnectionManager` connection-holder rule and the 2026-12-05 reconnect decision. |
| `timing.csv` | `009_Use_ConnectionManager_for_reconnect` row: 105-min estimate, Start 19:17:53, End 19:28:36, 0 fixes. QA columns intentionally left blank. |
| `ai/features/todos/009_Use_ConnectionManager_for_reconnect.md` → `ai/features/done/009_Use_ConnectionManager_for_reconnect.md` | Completed spec moved to the done folder. |
| `ai/sessions/session-db7125772ffehIEA831Yra33nc.md` | This compact session record. |

## Verification

- `cargo fmt --check` — pass
- `cargo clippy --all-targets -- -D warnings` — pass, no warnings
- `cargo test` — **90 passed, 0 failed, 4 ignored**
- `cargo test -- --ignored --test-threads=1` — **4 passed** against local Redis Database 15
- Reconnect test rerun 5× — stable
- `cargo build --release` — pass
- `cargo check --release --target arm-unknown-linux-gnueabihf` — pass
- Manual stop/start against Docker Redis:
  - While down: `/reports` → 503 in ~1.5 s; autosave → 500 in ~2.9 s; no hangs.
  - After start: first request 503 (discovers the new connection), next → 200; reads return the pre-outage value, writes succeed, DB 1 keeps the data, DB 0 stays empty.
  - Startup with Redis stopped exits in ~1.5 s with `failed to connect to Redis`.

## Notes

- Branch: `009-connection-manager`, rebased onto `main` after the `008-hgetall-pipeline` PR (#8) merged; PR #9 now targets `main`.
- Implementation commit: `b29d772` (`Use ConnectionManager for automatic Redis reconnect (009)`), followed by the spec/session commit.
- Post-session fix: the base-branch merge order left an unfinished merge of `main` into 009 with duplicated lines. The merge was aborted and the branch rebased with `git rebase --onto main cf031c5`; the code tree was verified identical to the pre-rebase tree before this note was updated, so no 009 change was lost.
- Manual Raspberry Pi UAT was not run in this session; the armv6l cross-compile check passed.
- This file is a compact record; the full transcript was not committed.
