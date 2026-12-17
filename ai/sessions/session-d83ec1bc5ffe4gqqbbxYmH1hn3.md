# Time in minutes per TODO (017) — session summary

**Session ID:** ses_d83ec1bc5ffe4gqqbbxYmH1hn3
**Created:** 12/15/2026, 5:40:08 PM
**Updated:** 12/16/2026, 7:50:34 PM
**Model:** opencode / deepseek-v4.1-flash-free (variant high)
**Scope:** Implement the three tasks of feature 017 (`time_minutes` on every TODO) on branch `017_time_in_minutes`, log timing in `timing.csv`, fix the post-implementation issues reported in UAT (imported TODOs missing, scrambled rows, attribute order), then compact/save the session, squash, push, and prepare the PR.

---

## Requests

1. Implement the specs at `ai/features/todos/017_time_in_minutes/017_time_in_minutes.md`. Update `timing.csv`, and create a related git branch.
2. "The todos in the test db are not shown in `http://localhost:3000/?date=2026-12-12`; I imported Dec 2026, fix it."
3. "The todos visualization at `http://localhost:3000/day/2026-12-16` are scrambled; the HTML seems fine, fix it."
4. Replace the TODO row attributes in this order: priority, description, category, is_done, time_minutes. Log the implementation time as missing specs.
5. Undo the "not specified" commit: "not specified" was meant as a `SpecMisses` note in `timing.csv`, not a placeholder feature. Update `timing.csv` accordingly.
6. Save the AI session, commit, squash commits, push, and prepare the PR.

## Decisions

- **Field and storage:** `time_minutes` is a self-reported integer (0..=10080, default 0, empty input = 0) stored on each TODO hash. `MemoryTodoRepository` mirrors it. Reads tolerantly parse missing/malformed values as 0; a one-time startup backfill writes 0 onto legacy hashes and marks `todo:time_minutes:backfill` (`SCAN` + pipelined `HGETALL`/`HSET` batches of 256), never overwriting existing values.
- **Clone/import zeroing:** cloned and imported TODOs are constructed with `time_minutes = 0` in the clone/import services, never in the repository. Export includes `time_minutes` as the last CSV column. Import is Markdown, has no minutes column, and already zeroes minutes (documented as a SpecMisses note for 017-03).
- **Editing:** `PATCH /todos/{date}/{priority}/minutes` uses the single-day-read edit-handler pattern, validates `0..=10080` server-side, keeps the previous value on invalid input with the standard error notice, returns the cell plus the progress gadget out-of-band, and never touches description/category/priority/done (and toggling done preserves minutes).
- **Row layout:** the final requested order is **priority, description, category, done, minutes** (minutes last). Desktop uses named CSS grid areas; at ≤640 px attributes stack in the same order and fit at 360 px without horizontal scrolling. This supersedes the 017-02 spec placement "immediately after the done checkbox".
- **Stored 0 renders as 0:** per 017-02, `0` is shown in the input rather than hidden behind a placeholder. The "not specified" implementation was reverted in code, tests, CSS, docs, and live behavior; the remark is recorded as `SpecMisses=1` on `017_04_row_order` because the new attribute order was not covered by the spec.
- **Asset fingerprinting:** the scrambled-row cause was a browser-cached pre-017 4-column stylesheet served `Cache-Control: immutable` under an unversioned `/static/styles.css`. Layout now links every embedded asset with a compile-time FNV-1a content fingerprint (`?v=...`); old cached CSS can never be reused for changed assets. Recorded in `AGENTS.md`/`README.md`.
- **Imported-TODOs check:** the Dec 2026 import lives in the test Redis at `REDIS_URL=redis://127.0.0.1:6390` DB 0 (31 days, 152 TODOs, 6 categories). The running app was restarted against that Redis so `/?date=2026-12-12` and `/day/2026-12-12` displayed the imported TODOs; no code change was needed.

## Implementation

| File | Change |
| - | - |
| `src/models/todo.rs` | `time_minutes` field, tolerant parsing, cap constant and tests. |
| `src/data/redis_todo_repository.rs` | Persist minutes, backfill scan + marker, pipelined reads/writes, tests. |
| `src/data/memory_repository.rs` | Mirror the model; tests. |
| `src/data/traits.rs`, `src/data/cached_todo_repository.rs` | Trait support and cache invalidation on minutes writes. |
| `src/services/todo_service.rs`, `import_service.rs`, `export_service.rs` | Clone/import zeroing, minutes validation/edit service, export column. |
| `src/controllers/todo_controller.rs` | `PATCH /todos/{date}/{priority}/minutes`, handler/fragment tests, row order and zero-render assertions. |
| `src/views/todo_row_view.rs` | Minutes number input (task-named accessible label, `min` unit, HTMX autosave), row markup order, tests. |
| `src/views/layout.rs` | Compile-time FNV-1a asset URL fingerprints for all embedded `/static/...` assets; tests. |
| `src/main.rs` | Startup backfill wiring; route test that fingerprinted CSS still serves embedded bytes with immutable caching. |
| `static/styles.css` | Named-area `.todo-row` grid in the final order, ≤640 px stacking, responsive minutes input; no placeholder rule. |
| `AGENTS.md`, `README.md` | Document minutes rules, row order, `0` renders as `0`, asset fingerprinting, clone/import zeroing, export column. |
| `timing.csv` | Rows `017_01_time_minutes_model`, `017_02_time_minutes_input`, `017_03_time_minutes_export`, `017_02_time_minutes_input_asset_cache_fix`, `017_04_row_order` (`SpecMisses=1`). |
| `ai/features/done/017_time_in_minutes/` | Feature 017 specs archived under done. |
| `ai/features/done/015_performance/` | Completed 015 specs archived under done in the same cleanup commit. |
| `ai/sessions/session-d83ec1bc5ffe4gqqbbxYmH1hn3.md` | This compact session record. |

## Verification

- `cargo fmt --check` — pass; `cargo clippy --all-targets -- -D warnings` — no warnings; `cargo test` — **175 passed, 0 failed, 9 ignored**.
- `python3 scripts/validate_timing.py` — **56 rows, 0 errors, 58 warnings**.
- Live check on `http://localhost:3000` against Redis `127.0.0.1:6390` DB 0: `/health` 200; `/day/2026-12-16` row order is `priority-badge, row-main, row-category, row-check, row-minutes`; minutes input renders `value="0"` with no `placeholder`.
- Asset route served fingerprinted `/static/styles.css?v=...` with immutable caching and current CSS content.

## Notes

- Branch `017_time_in_minutes` was squashed to a single commit on top of `main` for the PR and force-pushed with `--force-with-lease`.
- The branch previously carried commit `911e08e` ("not specified" placeholder); it was replaced by `4d7e5ba` and then squashed at session close.
- No `Cargo.toml` or dependency changes were made in this feature.
- Pi armv6l cross-compile and Pi UAT were not run in this session; CI `release.yml` covers the armv6l/x86_64 builds on tags/dispatch.
- Full transcript was not committed; this file is the compact record.
