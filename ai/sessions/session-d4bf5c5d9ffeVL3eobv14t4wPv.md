# Favicon and broken live-Redis tests (019) — session summary

**Session ID:** ses_d4bf5c5d9ffeVL3eobv14t4wPv
**Created:** 12/26/2026, 2:28:40 PM
**Updated:** 12/26/2026, 3:14:11 PM
**Model:** opencode / deepseek-v4.1-flash-free
**Scope:** Add a minimalist SVG favicon to the app, then fix the ignored live-Redis tests listed in `ai/features/todos/019_fix_broken_tests.md` so `cargo test -- --include-ignored` passes reliably, log timing, commit, squash, push, and prepare the PR.

---

## Requests

1. Add a favicon for the app.
2. Fix the broken live-Redis tests described in `ai/features/todos/019_fix_broken_tests.md` (estimated 60 minutes).
3. Save the AI session, add all files, commit, squash commits, push, and prepare the PR.

## Decisions

- **Favicon:** a minimal checked-checkbox SVG (`static/favicon.svg`) using the app accent `#1d4ed8` with a white check. It is embedded in the binary and served through the existing fingerprinted asset route; the shared layout links it on every page. Committed directly on `main` as `726d43a` ("Adds favicon").
- **Live-test root cause:** the ignored tests ran concurrently against the same Redis server. The reconnect test issues `CLIENT KILL TYPE normal`, closing connections used by other live tests (`broken pipe`), while other tests flush a database or rely on fixed keys. Sequential runs (`--test-threads=1`) always passed.
- **Fix:** one process-wide async lock shared by every live-Redis test (`data::live_test_support::lock_live_redis()`), held for each test's full run. No test was deleted or un-ignored; the default `cargo test` still needs no Redis.
- **README:** updated to document `cargo test -- --include-ignored` and the serialization instead of requiring `--test-threads=1`.

## Implementation

| File | Change |
| - | - |
| `src/data/mod.rs` | Test-only `live_test_support` module with `OnceLock<Mutex<()>>` and `lock_live_redis()`. |
| `src/data/change_log.rs` | Replaced CDC-local lock with the shared lock helper. |
| `src/data/redis_todo_repository.rs` | Live repository helper returns the lock guard; all live tests hold it. |
| `src/data/redis_category_repository.rs` | Live repository helper returns the lock guard; live test holds it. |
| `src/data/redis_client.rs` | Reconnect test holds the shared lock around `CLIENT KILL` and reconnect checks. |
| `README.md` | Documented `cargo test -- --include-ignored` and the shared test lock. |
| `ai/features/done/019_fix_broken_tests.md` | Completed spec moved from `ai/features/todos/`. |
| `timing.csv` | Rows `019_favicon` and `019_fix_broken_tests` (0 spec misses). |
| `ai/sessions/session-d4bf5c5d9ffeVL3eobv14t4wPv.md` | This compact session record. |

## Verification

- `cargo fmt --check` — clean.
- `cargo clippy --all-targets -- -D warnings` — no warnings.
- `cargo test` — 209 passed, 13 ignored, 0 failed.
- `cargo test -- --include-ignored` — 222 passed, 0 failed, repeated 3 times under default parallelism.
- `python3 scripts/validate_timing.py` — 65 rows, 0 errors, 58 warnings.

## Notes

- Docker development Redis (`todoers-redis`, `redis:6.2-alpine`, `127.0.0.1:6379`) was running for the live tests.
- The favicon work was committed to `main` before the `019_fix_broken_tests` branch was created, so the PR contains only the test-fix changes.
- No `Cargo.toml` or dependency changes were made.
- Full transcript was not committed; this file is the compact record.
