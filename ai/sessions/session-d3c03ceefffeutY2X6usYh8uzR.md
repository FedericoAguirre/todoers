# CDC consumer SQLite store layer (021-01) — session summary

**Session ID:** ses_d3c03ceefffeutY2X6usYh8uzR
**Created:** 12/29/2026, 4:30:00 PM
**Updated:** 12/29/2026, 4:51:27 PM
**Model:** opencode / deepseek-v4.1-flash-free
**Scope:** Implement task 021-01 (SQLite store layer for the CDC consumer sink), log timing, commit, squash, push, and prepare the PR.

---

## Requests

1. Implement task 021-01 from `ai/features/todos/021_cdc_consumer_sqlite_sink/021-01-sqlite-store-layer.md`.
2. Save the AI session, add all files, commit, squash commits, push, and prepare the PR.

## Decisions

- **Dependency:** added `rusqlite = "0.40"` to `apps/cdc-consumer/Cargo.toml` without `bundled`, linking the system `libsqlite3` (SQLite 3.34.1 on the Pi). Pinned comment records the version rationale (0.41+ requires SQLite >= 3.45.3). Resolved to `rusqlite v0.40.2` with `libsqlite3-sys v0.38.2`; only new direct dependency.
- **Config:** `Config.sqlite_path` from `CDC_SQLITE_PATH`, defaulting to `~/todos_log.db` expanded against `HOME`; fails clearly when `HOME` is unavailable or the value is empty.
- **Store API:** synchronous `SqliteStore` owning one connection: `open`, `path`, `insert_events(&mut self, &[(String, ChangeEvent)], ingested_at_ms)`, `insert_dead_letters(&mut self, &[(String, String, String)], ingested_at_ms)`, plus `InsertStats { inserted, ignored }` and `StoreError`.
- **Schema:** idempotent creation of `todos_log`, `todos_log_dead_letter`, `schema_version` (row 1), and indexes on `(todo_id, ts_ms)` and `(op, ts_ms)`; open applies `journal_mode=WAL`, `synchronous=NORMAL`, `busy_timeout=5000`.
- **Writes:** each batch runs in one transaction with `INSERT OR IGNORE` on `stream_id`, returning inserted vs ignored counts; `ingested_at_ms` is injected for deterministic tests. Execution context (`spawn_blocking`/thread) is deferred to 021-02.
- **Scope:** main still uses `LoggingHandler`; nothing is wired into the read loop yet, per the task boundary.

## Implementation

| File | Change |
| - | - |
| `apps/cdc-consumer/src/store.rs` | New `SqliteStore` layer, schema open/pragmas, transactional insert/dead-letter APIs, and 10 tests (fresh create, reopen, field values, duplicates, mid-batch rollback via trigger, dead-letter, bad paths). |
| `apps/cdc-consumer/src/config.rs` | `CDC_SQLITE_PATH` with `~` expansion and config tests. |
| `apps/cdc-consumer/src/consumer.rs` | Live test config literal updated with `sqlite_path`. |
| `apps/cdc-consumer/src/lib.rs` | Exports `SqliteStore`, `InsertStats`, `StoreError`. |
| `apps/cdc-consumer/Cargo.toml` | Added pinned `rusqlite = "0.40"` with justification comment. |
| `Cargo.lock` | Dependency resolution. |
| `timing.csv` | Row `021_01_sqlite_store` (implementation, 210 min estimate, 0 spec misses). |
| `ai/sessions/session-d3c03ceefffeutY2X6usYh8uzR.md` | This compact session record. |

## Verification

- `cargo fmt --check` — clean.
- `cargo clippy --workspace --all-targets -- -D warnings` — no warnings.
- `cargo test --workspace` — cdc-consumer 15 passed / 6 ignored; todoers 194 passed / 13 ignored; todo-domain 15 passed.
- `cargo tree -p cdc-consumer -i libsqlite3-sys` — `libsqlite3-sys v0.38.2` via `rusqlite v0.40.2`; no `bundled` feature.
- `python3 scripts/validate_timing.py` — passes, 0 errors.

## Notes

- Branch `021_01_sqlite_store` contains only 021-01 work; PR opened from it.
- 021-02 (batch checkpoint handler) is the next task and was not implemented in this session.
