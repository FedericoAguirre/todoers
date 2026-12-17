# User Story: Single-Read Edit Handlers

**Feature:** 015-02 · **Branch:** `015_02_single_read_edit_handlers` · **Estimated Development Time: 150 minutes** (45 implementation + 45 tests + 30 verification + 30 documentation)

## Context

The performance analysis of 2026-12-08 (codebase at `main` v1.2.0) found that every inline edit pays for up to four round-trip groups to Redis. In `src/controllers/todo_controller.rs`, `description()` calls `base_todo` (one `get` = one `HGETALL`), then calls `get` a second time to check whether the row exists, then `save` (one `HSET`), then `progress_fragment`, which calls `list_for_date` (one `SCAN` + pipelined `HGETALL`s) to recompute the gadget. `done()` has the same shape: `get` for the existence check, `set_done`, then `list_for_date` for the gadget. `category()` does `base_todo` (`get`) plus `save`.

## User Story

As a user editing a TODO inline, I want each keystroke-level edit to cost at most two round-trip groups to Redis (one read of the day, one write), so autosave stays snappy even on the Pi's local network — with exactly the same fragments and validation as today.

## Acceptance Criteria

- Each of the three handlers (`description`, `done`, `category`) reads the day once via `list_for_date`, finds the row in memory, applies the mutation, writes once, and computes the progress gadget from the in-memory list with the mutation applied.
- `description()` no longer issues the second `get`: the "Row left empty" check uses whether the row was present in the loaded day list.
- `done()` no longer issues a `get` for the existence check: "Add a description first" is decided from the loaded day list. `set_done` itself is unchanged (one `HSET` of the `is_done` field).
- `category()` keeps the unknown-category validation (400) and the save behaviour; the category membership check itself is unchanged (see 015-08 for the `SISMEMBER` improvement — do not stack it here).
- Responses are unchanged: same status codes, same fragments (`status_fragment`, `checkbox_fragment`, out-of-band gadget), same `aria-live` gadget content, same error paths (400 invalid date, 400 unknown category, 500 on store failure).
- No change to the Redis schema, routes, or repository trait.

## Architectural Notes

- This is a controller-layer change only: `src/controllers/todo_controller.rs` (`base_todo`, `progress_fragment`, and the three handlers). No repository or service changes.
- `base_todo` should be reworked or replaced by a helper that takes the already-loaded day list and a priority and returns the row (existing or blank fallback). Keep the `1970-01-01` fallback behaviour for an invalid date.
- The in-memory progress computation must apply the mutation before counting: a description edit that adds or clears a description changes the total, and a toggle changes completed/pending. Reuse `Progress::from_todos` on the mutated list.
- Do not cache the day list between requests; the read happens once per request, inside the handler.

## Tests

- All existing `todo_controller` handler tests stay green (they assert fragments, OOB gadget content, and error paths).
- Add a test proving a description edit issues exactly one `list_for_date` and one `save` (e.g. a small counting repository wrapper in the test module), and the same for a `done` toggle (one `list_for_date`, one `set_done`).
- Add a test for the "Row left empty" path and the "Add a description first" path going through the new in-memory existence check.

## Verification

- Run the full suite (`cargo test`), `cargo fmt`, `cargo clippy` (no warnings).
- Manual pass on macOS: edit a description, clear a description, toggle `is_done` twice, change a category — confirm the gadget counts update immediately and match a full reload, and the empty-row and first-toggle messages still appear. Repeat the happy path on the Pi.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 015_02_single_read_edit_handlers
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in the `timing.csv` file (repository root) when the work is done: one row for this story with the columns `Feature,MinutesEstimation,AIModel,Start,End,SpecMisses,FixesStart,FixesEnd,Fixes,Notes`. Use `Feature=015_02_single_read_edit_handlers`, `MinutesEstimation=150`, and record the actual start/end timestamps plus any spec misses or fixes.
