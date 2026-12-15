# User Story: `time_minutes` Model, Persistence, Zeroing Rules, and Backfill

**Feature:** 017-01 · **Branch:** `017_01_time_minutes_model` · **Estimated Development Time: 150 minutes** (70 implementation + 50 tests + 30 verification)

## Context

Feature 017 adds a self-reported `time_minutes` to every TODO (see `017_time_in_minutes.md` for the refined story and binding product decisions). This task lands the data layer: the field on the model, persistence through the repository, the clone/import zeroing rules, and the one-time backfill that writes `time_minutes=0` onto every pre-existing TODO. No UI changes here; the field is invisible until 017-02.

## Decision (binding)

- `Todo` gains `time_minutes: u32`, default `0`. `to_fields` always writes it; `from_fields` parses tolerantly (missing/malformed → `0`), matching the existing style in `src/models/todo.rs`.
- Clone and import construct TODOs with `time_minutes = 0` unconditionally, whatever the source TODO or file says.
- A one-time backfill runs at startup before serving, guarded by the marker key `todo:time_minutes:backfill`: scan all TODOs, `HSET time_minutes 0` on every hash missing the field, then set the marker. Idempotent and crash-safe in the same way as the CDC baseline (018-04): a crash before the marker simply re-runs it, and re-running never overwrites a non-zero value the user may have entered in the meantime — the backfill only writes where the field is absent.
- `set_done` and every other existing write path preserve `time_minutes` untouched.

## User Story

As the maintainer adding time tracking to todoers, I want `time_minutes` stored on every TODO with safe defaults and zeroing rules, so the UI task builds on data that is already correct for old, cloned, and imported tasks alike.

## Acceptance Criteria

- Creating a TODO stores `time_minutes=0` in its hash.
- Editing description/category or toggling done preserves a previously stored `time_minutes` value.
- Cloning a day whose TODOs have non-zero minutes produces copies with `time_minutes=0`; the source day is unchanged.
- Importing a file (with or without a minutes column, any values) produces TODOs with `time_minutes=0`.
- First startup against a store with legacy hashes (no `time_minutes` field): every hash gains `time_minutes=0`, the marker key exists afterwards, and no other field changes.
- Second startup: no writes, marker untouched. Startup with an empty store: marker set, no error.
- Backfill never overwrites an existing value: a hash with `time_minutes=45` and no marker present keeps `45` after startup.
- Reports, gadget, export, and all pages behave exactly as before (export column arrives in 017-03).
- `MemoryTodoRepository` mirrors the same semantics.

## Architectural Notes

- Zeroing belongs where the new TODO is constructed (clone service, import service), not in the repository: the repository must faithfully store what it is given, because 017-02's handler saves non-zero values through the same `save` path. A repository-level "force zero" would make the feature impossible; a service-level rule makes intent explicit and testable.
- The backfill reuses the data layer's scan (`list_all` semantics) plus pipelined `HSET`s in batches, per 015-05 discipline. It runs in `main.rs` after the repository stack is built and before binding, like the CDC baseline; if both features are present, order between the two migrations does not matter (disjoint fields, disjoint markers).
- Do not add `time_minutes` to any HTML, route, or CSV in this task.
- Update AGENTS.md §3 in the same change: document the `time_minutes` field, the zeroing rules, and the backfill marker key.

## Tests

- Model tests: round-trip with a value; missing/malformed field parses as `0`; `to_fields` always emits the field.
- Service/repository tests: create stores 0; edit and toggle preserve a set value; clone zeroes; import zeroes with and without a minutes column in the file.
- Backfill tests over a seeded store: legacy hashes backfilled, existing values preserved, marker set, second run is a no-op, empty store case.
- Full existing suite stays green, especially clone, import, reports, and export.

## Verification

- `cargo test`, `cargo fmt`, `cargo clippy` (no warnings).
- Manual pass on macOS against Docker Redis (DB 1): seed legacy-shaped hashes by hand, start the app, inspect with `redis-cli HGETALL`; clone and import, confirm zeroes. Repeat the happy path on the Pi (DB 0) after deploy and confirm the marker exists.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 017_01_time_minutes_model
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=017_01_time_minutes_model`, `Kind=implementation`, `MinutesEstimation=150`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
