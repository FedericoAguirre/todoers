# CDC — Change Data Capture (018) — session summary

**Session ID:** ses_d7dc82eb4ffed8PQCdfmDBwCjd
**Created:** 12/16/2026, 10:05:00 PM
**Updated:** 12/16/2026, 11:25:00 PM
**Model:** opencode / deepseek-v4.1-flash-free (variant high)
**Scope:** Implement all six tasks of feature 018 (CDC — Change Data Capture) on branch `018_todoers_CDC_implementation`, update docs and `timing.csv`, then save the session, commit, squash, push, and prepare the PR.

---

## Requests

1. Implement the specs at `ai/features/todos/018_todoers_CDC/` (018-01 through 018-06).
2. Log time rows in `timing.csv` per AGENTS.md §9 and finish 018-06 docs and verification.
3. Read the Redis command to read from the recently implemented stream.
4. Save the AI session, add all files, commit, squash commits, push, and prepare the PR.

## Decisions

- **Identity/version:** `Todo` carries `id: Option<u64>` and `version: u32`; `to_fields` writes `version = 1` always and `id` when present; `from_fields` parses both tolerantly (missing/invalid → `None`/`0`). Ids come from `todo:id:seq` via `INCR` (single) or one `INCRBY` block (bulk). Edits/toggles preserve the id; clone allocates fresh ids and records `cloned_from`; import allocates fresh ids and retires overwritten ones. `MemoryTodoRepository` mirrors the semantics.
- **Event schema v1:** flat stream fields (no JSON payload) in `todo:changes`: `v`, `ts` (server UTC epoch ms), `op`, `todo_id`, `date`, `priority`, `todo`, `category`, `is_done`, `time_minutes`, `cloned_from`, `source`. `ChangeEvent` parsing is strict; unknown ops or `v != 1` fail.
- **`time_minutes` contract:** required in every event, base-10 whole integer `0..=10080`; missing, negative, fractional, non-numeric or over-cap values are rejected (no clamp, no silent `0`). The TODO read path keeps 017's tolerant missing → `0`. No `hours`, `minutes`, `duration`, `elapsed` or `active_time` field exists on a hash or event. `RepositoryError::Validation` maps to 422 `{"error":"invalid_change_event"}`.
- **Atomic write + event:** `ChangeLogRepository` decorates the Redis repository; `AppState` order is `CachedTodoRepository` → `ChangeLogRepository` → `RedisTodoRepository`. Each write commits data + `XADD ... MAXLEN ~ 100000 *` in one `MULTI`/`EXEC` unit (one per 256-TODO chunk on bulk paths). The cache only invalidates on `Ok`.
- **Op classification:** no prior TODO → `created`; false→true done → `completed`; true→false → `reopened`; any other change (including `time_minutes`-only) → `updated`; removal → `deleted`. No-op saves emit nothing. `save_many_tagged(todos, ChangeSource, cloned_from)` carries clone/import intent; `delete_for_date` emits one `deleted` per TODO; `set_done` reads the current TODO first.
- **Baseline:** at startup, after the 017 `time_minutes` backfill (strict order), runs if `todo:changes:baseline` is absent. Assigns missing ids/`version = 1` (existing ids kept), allocates backlog ids in one `INCRBY` block, emits one `baseline` event per TODO with `ts = migration time`, `source = app`, current state and `time_minutes`; writes atomic per 256-TODO chunk; marker set last. Invalid/missing minutes are fatal at startup. Re-running is safe; duplicate baselines are deduplicated by first occurrence.
- **Read model:** pure `history_service`; controller reads via `TodoRepository::list_changes` (`XRANGE todo:changes - +`, stream order). History returns current state (`deleted` flag), ordered transitions with changed fields, and metrics separating wall-clock (`lead_time_ms`, `active_time_ms`, `lateness_ms` from `ts`) from self-reported effort (`reported_minutes` from the completion event's `time_minutes`). Baseline-origin tasks are excluded from lead/active aggregates and counted separately; lateness/reopenings still apply. Cycle-time range validation reuses `export_service::resolve_range` (400 JSON for missing start, invalid date, inverted range); empty range returns zeros with `count: 0`. Completion dates use America/Mexico_City as a fixed UTC−6 offset (no new `chrono-tz` crate). No secondary index in v1; deferred-index trigger documented in AGENTS.md §3.
- **JSON responses:** hand-rolled with existing `json_response`/`error_json`/`json_string`; no new serde dependency. Unknown history id → 404 `history_not_found`; store failure → 503 `store_unavailable`.

## Implementation

| File | Change |
| - | - |
| `src/models/todo.rs` | `id`/`version` fields, tolerant parsing, `to_fields`/`from_fields`, tests. |
| `src/data/change_event.rs` | `ChangeEvent`, `ChangeOp`, `ChangeSource`, `parse_strict_minutes`, strict schema validation. |
| `src/data/change_log.rs` | `RedisChangeLog` atomic writer, `ChangeLogWriter`, `DataMutation`, `xadd_args`, `read_stream`, `MemoryChangeLog` test sink, live `#[ignore]` Redis tests. |
| `src/data/change_log_repository.rs` | CDC decorator: state-diff classification, no-op suppression, tagged bulk writes, delete fan-out, `set_done`, baseline migration, unit tests. |
| `src/data/memory_repository.rs` | Id allocation, `allocate_ids`, `apply_mutation`, `list_all_raw`, test helpers. |
| `src/data/traits.rs` | `save_many_tagged`, `allocate_ids`, `backfill_baseline`, `list_changes`, `list_all_raw`. |
| `src/data/cached_todo_repository.rs` | Delegation + cache invalidation rules; cache/CDC failure interaction test. |
| `src/data/error.rs` | `RepositoryError::Validation` variant. |
| `src/services/history_service.rs` | Pure history reconstruction, changed fields, metrics, cycle-time stats, baseline dedupe, validation, tests. |
| `src/controllers/history_controller.rs` | `GET /api/todos/history/{id}` and `GET /api/reports/cycle-times?from=&to=` JSON endpoints + handler tests. |
| `src/services/todo_service.rs`, `import_service.rs` | Clone/import switched to tagged bulk writes and fresh ids. |
| `src/controllers/day_controller.rs`, `todo_controller.rs`, `mod.rs` | Row id preservation, module registration. |
| `src/main.rs` | Decorator wiring (`Cache` → `ChangeLog` → `Redis`), startup migrations in order, new routes, route-level CDC lifecycle e2e test. |
| `AGENTS.md`, `README.md` | Routes, CDC rules, `time_minutes` contract, baseline semantics, endpoints, operational rules, acceptance/DoD checklists. |
| `timing.csv` | Rows `018_01_stable_identity` … `018_06_cdc_verification` (`SpecMisses=0`). |
| `ai/features/done/018_todoers_CDC/` | Feature 018 specs archived under done. |
| `ai/sessions/session-d7dc82eb4ffed8PQCdfmDBwCjd.md` | This compact session record. |

## Verification

- `cargo fmt --check` — pass.
- `cargo clippy --all-targets` — no warnings.
- `cargo test` — **206 passed, 0 failed, 12 ignored**.
- `cargo test -- --ignored --test-threads=1` — **12 passed** against local Docker Redis (DB 15).
- `python3 scripts/validate_timing.py` — **63 rows, 0 errors, 58 warnings** (historical rows only).
- Adjusted one pre-existing live test (`live_save_many_matches_the_one_by_one_path_across_batch_boundaries`) to compare all fields except ids and assert the bulk id block is contiguous, because ids are now freshly allocated per entry (018-01).

## Notes

- Redis stream inspection command: `redis-cli -n 1 XRANGE todo:changes - +` (development, DB 1); `redis-cli -n 0 XRANGE todo:changes - +` (production, DB 0). Variants: `XREVRANGE todo:changes + - COUNT 20`, `XLEN todo:changes`, `GET todo:changes:baseline`, `GET todo:id:seq`.
- No new crates and no `Cargo.toml` dependency changes.
- Pi armv6l cross-compile and Pi UAT were not run in this session; noted in the `018_06` timing row.
- Branch `018_todoers_CDC_implementation` squashed into a single commit for the PR and pushed.
