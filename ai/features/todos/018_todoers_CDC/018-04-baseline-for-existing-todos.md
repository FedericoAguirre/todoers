# User Story: Baseline Events for Pre-Existing TODOs

**Feature:** 018-04 · **Branch:** `018_04_baseline_events` · **Estimated Development Time: 90 minutes** (45 implementation + 30 tests + 15 verification)

## Context

When CDC capture turns on (018-03), the store already holds TODOs created before history existed. They have no `id`/`version` fields (legacy v0) and no events. Without a baseline, their first edit would classify as `created` with a fresh id, falsifying the record: the task existed long before. This task backfills identity and emits one honest `baseline` event per pre-existing TODO, exactly once.

## Decision (binding)

- A one-time migration runs at startup, before the server accepts requests, guarded by the marker key `todo:changes:baseline`. If the marker exists, startup does nothing.
- The migration scans every TODO (`list_all` semantics), and for each one lacking an `id`: allocates an id, writes `id` and `version=1` into its hash, and appends a `baseline` event carrying its current state as after-state, `source=app`, `ts` = migration time. TODOs that already have an id (created after 018-01 deployed but before this task) keep it and still receive a `baseline` event if they have no events yet — simpler rule: **every TODO present at migration time gets exactly one `baseline` event**, regardless of when its id was assigned. Their real `created` event, if any, already precedes it in the stream, and consumers treat `baseline` as "state known from here", never as creation.
- The marker is set only after every TODO is processed. A crash mid-migration leaves no marker; the next startup re-runs it. Re-running is safe: TODOs that already received id+version keep them, and duplicate `baseline` events for the same id are tolerated by consumers (018-05 deduplicates by taking the first). Prefer this simple idempotency over a transactional migration.
- Baseline `ts` is migration time and must never be presented as creation time. Metrics in 018-05 exclude baseline-origin tasks from exact cycle-time statistics and report them separately.

## User Story

As the maintainer turning on change history, I want every pre-existing TODO to enter the record honestly — identity assigned, state captured, origin marked as baseline — so future measurements are never polluted by invented creation times.

## Acceptance Criteria

- First startup with legacy TODOs present: each gains `id` and `version=1`, one `baseline` event per TODO appears in `todo:changes`, and the marker key exists afterwards.
- Second startup: no new events, no id changes, marker untouched.
- Startup with an empty store: marker is set, zero events, no error.
- Simulated crash (marker deleted after a completed run, then restart): ids remain stable, no TODO is duplicated or lost, and any duplicate baseline events are identical in state.
- The app serves normally after migration; reports/export/gadget outputs are byte-identical to before for the same data.
- Migration failure (Redis unreachable) fails startup the same way other startup Redis failures do today — no half-serving state.

## Architectural Notes

- Run the migration in `main.rs` after the repository stack is built and before binding the server, reusing the data layer (scan + writer from 018-02) rather than shelling out or adding a CLI subcommand. One code path, exercised by every deploy.
- Allocate ids in one `INCRBY` block for the whole backlog, consistent with 018-01 bulk discipline. Write hash updates and baseline events in atomic units per batch chunk, same as 018-03 bulk writes.
- Do not backfill `created` events, do not estimate creation times from the planned date, and do not touch `is_done`: a legacy TODO that is already done gets a baseline with `is_done=true` and no completion timestamp. Its execution time is unknowable and the record says so.
- Update AGENTS.md §3 in the same change: document the marker key and the baseline rule.

## Tests

- Migration over a seeded store with legacy hashes (no id/version), mixed done/pending, multiple dates: ids assigned uniquely, version set, one baseline per TODO with correct after-state, marker present.
- Idempotency: run twice, assert no new events and stable ids; delete marker, run again, assert stable ids and no data loss.
- Empty store and already-migrated store cases.
- Full existing suite stays green.

## Verification

- `cargo test`, `cargo fmt`, `cargo clippy` (no warnings).
- Manual pass on macOS: seed Docker Redis with legacy-shaped hashes (hand-written `HSET` without id/version), start the app, inspect hashes and `XRANGE todo:changes`; restart and confirm nothing new. On the Pi, deploy and confirm the baseline ran once against production data (DB 0) and the app serves normally.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 018_04_baseline_events
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=018_04_baseline_events`, `Kind=implementation`, `MinutesEstimation=90`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
