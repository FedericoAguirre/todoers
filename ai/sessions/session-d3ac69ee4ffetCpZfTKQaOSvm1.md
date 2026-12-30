# CDC sink docs and end-to-end verification (021-04) — session summary

**Session ID:** ses_d3ac69ee4ffetCpZfTKQaOSvm1
**Created:** 12/29/2026, 10:34:21 PM
**Updated:** 12/29/2026, 10:43:00 PM
**Model:** opencode-go / minimax-m4 (high)
**Scope:** Implement the closing task 021-04 (document the CDC SQLite sink, verify it end to end), move the feature folder to `ai/features/done/`, log timing, then save this compact session record, commit, squash, push and prepare the PR.

---

## Requests

1. Implement `ai/features/todos/021_cdc_consumer_sqlite_sink/021-04-docs-e2e-verification.md` on branch `021_04_docs_e2e`.
2. Document the sink so it can be operated, backed up and reset without reading code (README, `apps/cdc-consumer/README.md`, AGENTS.md).
3. Verify the sink end to end: full TODO lifecycle through the web app, forced full replay, and a malformed stream entry.
4. Log one `timing.csv` row (`021_04_docs_e2e`, `implementation`, 90 min estimate) and add a closing summary note for feature 021.
5. Save this session record, add all files, commit, squash, push and prepare the PR.

## Decisions

- **Docs only, no Rust change.** 021-04 is documentation plus verification; `cargo fmt --check`, workspace clippy and workspace tests were run to prove the tree is green, not because code changed.
- **Two stale README facts were fixed in the same change**, because a documentation task that leaves known-wrong facts is not accurate: the import sample path (`ai/features/done/006_import_todos/TODOS - 202511.md`) and the CSV header, which was missing `time_minutes`.
- **The delete in the E2E used the day-scoped import replace** (`POST /api/import`), because it is the web app's only deletion path. That writes the replacement TODO as well, so the table holds the five lifecycle rows for `todo_id 1` plus one `created` row for the imported replacement. Recorded as `SpecMisses=1` and documented in the README.
- **`minimax-m4` was added to the `AIModel` closed list** in AGENTS.md §9 and to `MODELS` in `scripts/validate_timing.py`, in the same change that first uses it, as the rules require.
- **No fresh Pi re-check was attempted beyond one key-auth probe.** SSH key auth to `pi@192.168.100.254` is unavailable in this session, so the Pi row count vs `XLEN` cites the 021-03 deploy numbers and stays a human step for the PR.
- **Local run instructions point `CDC_SQLITE_PATH` outside the repo** (`${TMPDIR:-/tmp}/todos_log.db`) and state that the parent directory must exist, because the consumer fails fast when it cannot open the file.
- **The README deletion note names the import replace explicitly** instead of implying a delete route exists.

## Implementation

| File | Change |
| - | - |
| `README.md` | New **CDC sink** section: architecture flow, `todos_log` / `todos_log_dead_letter` / `schema_version` schemas with types and indexes, WAL + `synchronous=NORMAL` + busy timeout, no `bundled`, every env var, at-least-once + idempotent contract, ~10 s freshness bound, local run, Pi summary, operate/verify/backup/reset runbook including a forced full replay. Plus the two stale-fact fixes. |
| `apps/cdc-consumer/README.md` | Schemas, schema-change procedure (bump `schema_version`, migrate inside `SqliteStore::open` in one transaction), freshness bound, operate/backup/reset. |
| `AGENTS.md` | Sink schema, schema-change procedure, operability (021-04), new §7 acceptance bullet for the sink, `minimax-m4` in the `AIModel` list. |
| `scripts/validate_timing.py` | `MODELS` now includes `minimax-m4`. |
| `timing.csv` | `021_04_docs_e2e` row: `implementation`, 90 min estimate, start 22:34:21, end 22:40:00, `SpecMisses=1`, `Fixes=0`, closing summary note for feature 021. |
| `ai/features/done/021_cdc_consumer_sqlite_sink/` | Feature folder moved from `ai/features/todos/` (5 files, rename-detected). |
| `ai/sessions/session-d3ac69ee4ffetCpZfTKQaOSvm1.md` | This compact session record. |

## Verification

- **Rust:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` green (233 passed, 22 ignored).
- **Timing:** `python3 scripts/validate_timing.py` reports 0 errors (58 grandfathered warnings on pre-2026-12-13 rows).
- **Local E2E** on Docker Redis Database 13 (scratch, flushed before and after) with a temp SQLite file and `CDC_CHECKPOINT_SECS=5`, driving the real web app:
  - create → minutes edit (`45`) → complete → reopen → delete (day-scoped import) produced `created, updated, completed, reopened, deleted` for `todo_id 1` with `time_minutes = 45` preserved on every later event, plus one `created` row (`source=import`) for the replacement; `todos_log` 6, `XPENDING` 0.
  - Forced replay after `XGROUP SETID todo:changes cdc-sqlite 0` with the consumer stopped: `checkpoint batch_size=6 inserted=0 duplicates=6`, row count unchanged at 6, `XPENDING` 0.
  - Hand-crafted entry missing `time_minutes`: `malformed_entry … reason="invalid change event: missing field: time_minutes" acked=true`, landed only in `todos_log_dead_letter` (`todos_log` 6, dead letter 1, `XLEN` 7, `XPENDING` 0, zero rows for `todo_id 99` in `todos_log`).
  - Graceful SIGINT: `cdc-consumer stopped processed=6 malformed=1 failed=0`, no stray processes left.
- **Docs accuracy** was checked by hand against `store.rs`, `config.rs`, `handler.rs`, `consumer.rs` and `apps/todoers/src/main.rs`; the reviewer subagent was unavailable (`Model unavailable: github-copilot/claude-sonnet-5.5`).

## Notes

- `SpecMisses=1` is a spec expectation mismatch, not a defect: the spec expected five rows after the delete, the app's only deletion path adds the replacement row.
- Pi numbers cited from 021-03: `todos_log` 2372, dead letters 0, `XPENDING` 0 (2374 after the later live edits).
- The scratch E2E artifacts lived in the session temp directory (`021_04_e2e/`), not in the repo; nothing was written to the development Database 1.
- Human-review brackets on the timing row are empty and should be filled (both or neither) once a human reviews the diff.
