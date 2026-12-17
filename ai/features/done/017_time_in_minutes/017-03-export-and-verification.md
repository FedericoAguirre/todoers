# User Story: Export Column, Import Tolerance, and Feature Verification

**Feature:** 017-03 · **Branch:** `017_03_time_minutes_export` · **Estimated Development Time: 90 minutes** (40 implementation + 30 tests + 20 verification)

## Context

`time_minutes` is stored (017-01) and editable (017-02). This closing task makes the data portable and proves the feature end to end: the CSV export gains the column, import tolerates it while still zeroing per product decision, and the whole feature is verified on the Pi with documentation reconciled.

## Decision (binding)

- Export header becomes `key,date,weekday,priority,description,category,is_done,time_minutes` — the new column last, so existing consumers reading by position for the first seven columns are unaffected. Both export routes (`GET /todos/export.csv` and `GET /api/todos/export`) emit it; ordering, escaping, and error behaviour are unchanged.
- Import accepts files with the old header, the new header, and rows whose minutes cell is empty, non-numeric, or absent — and in all cases stores `time_minutes=0` (product decision 3). A malformed minutes cell is never an import error; the column is ignored entirely, so it cannot fail validation. All other import validation (dates, priorities, weekday mismatch warnings, per-file status) is unchanged.
- No new behaviour beyond this. Defects found in verification are fixed here only if small and clearly in scope; anything larger becomes its own story and a spec miss in `timing.csv`.

## User Story

As a todoers user analysing my time outside the app, I want the minutes I recorded included in the CSV export, so the data I enter in the row is available for spreadsheets and future reports — while importing never resurrects someone else's minutes into my days.

## Acceptance Criteria

- Export of a range containing TODOs with minutes `0`, `45`, and `600` produces the new header and exact values in the last column, ordered by date then priority as today.
- Import of a file with the new header and non-zero minutes stores all TODOs with `time_minutes=0` and reports success exactly as before; import of an old-header file still works; a file with garbage in the minutes cell imports cleanly with zeroes.
- Round-trip is explicit and tested: export → import yields identical TODOs except `time_minutes` reset to `0` (accepted product consequence, documented in README).
- End-to-end on the Pi: enter minutes on real TODOs, reload, export and inspect the CSV, clone a day and confirm zeroes, import a file and confirm zeroes, restart the service and confirm the backfill marker prevents re-processing.
- AGENTS.md and README.md describe the field as built: storage, zeroing rules, input placement, export column, import behaviour. No stale claim remains.
- The feature folder `ai/features/todos/017_time_in_minutes/` moves to `ai/features/done/` in this task's PR once all three tasks are merged, following the existing convention.

## Architectural Notes

- The export change is one constant (`HEADER` in `src/services/export_service.rs`) plus one field in the row format; resist refactoring the exporter in this task.
- Import tolerance is achieved by *not parsing* the column: the parser keys off the header names it knows and ignores the rest. If the current parser is positional, extend it to accept both arities (7 and 8 columns) rather than switching to name-based parsing in this task.
- If feature 018 (CDC) has already landed, confirm a minutes edit emits exactly one `updated` event carrying the new `time_minutes` in its after-state, and note the result in the PR; if 018 has not landed, record that the check is pending its 018-06 verification instead.

## Tests

- Export service tests: new header, values present, ordering and escaping unchanged, empty range behaviour unchanged.
- Import tests: new header zeroed, old header accepted, garbage minutes cell tolerated, per-file status and warnings unchanged.
- Round-trip test asserting the documented minutes reset.
- Full existing suite stays green; `python3 scripts/validate_timing.py` passes with the feature's rows included.

## Verification

- `cargo test`, `cargo fmt`, `cargo clippy` (no warnings).
- Manual pass on macOS, then the Pi end-to-end in the acceptance criteria, with the exported CSV inspected by eye.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 017_03_time_minutes_export
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=017_03_time_minutes_export`, `Kind=implementation`, `MinutesEstimation=90`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
