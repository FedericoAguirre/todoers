# User Story: End-to-End Verification and Documentation

**Feature:** 018-06 · **Branch:** `018_06_cdc_verification` · **Estimated Development Time: 90 minutes** (30 implementation + 30 tests + 30 documentation/verification)

## Context

Tasks 018-01 to 018-05 build CDC in slices, each verified on its own. This closing task proves the feature as a whole on the production target (Raspberry Pi, Redis DB 0), reconciles the documentation so the next reader understands the system as built, and records the operational rules for living with an ever-growing event log. It also proves the `time_minutes` contract end to end: every event carries it, the history/aggregate endpoints consume it, and no duplicate time-tracking attribute exists.

## Decision (binding)

- No new behaviour in this task. Any defect found during verification is fixed here only if it is small and clearly within feature scope; anything larger becomes its own story and is recorded as a spec miss in `timing.csv`.
- Documentation is reconciled, not appended blindly: AGENTS.md §3 (data model), §2 (routes), and §8 (definition of done) must describe CDC as implemented, and README.md gains a short "Change history (CDC)" section covering the stream, identity/version fields, baseline semantics, and how to inspect history (`XRANGE`, the two JSON endpoints). That section must explicitly document `time_minutes`: it is the canonical self-reported whole-minute duration, it appears in every event, it is validated as `0..=10080` with missing/invalid values rejected, it feeds `reported_minutes` in the history/aggregate read model, and no `hours`/`minutes`/`duration`/`elapsed` duplicate exists.
- Inline comments in the implementation must explain the same contract where it is enforced: the event field/validation, the decorator's minutes-only `updated` classification and no-op suppression, the baseline copy, and the read-model consumption.
- Operational rules recorded in README: the stream is append-only and must be included in any Redis backup/restore procedure; `MAXLEN ~ 100000` is a safety cap, not a retention policy; deleting `todo:changes:baseline` re-runs baseline assignment safely but is not a routine operation; restoring an old Redis snapshot without the stream (or vice versa) breaks history continuity and must be treated as a data-loss event, not a routine rollback.

## User Story

As the maintainer running todoers on the Pi, I want the CDC feature verified end to end on production and documented as built, so the history I accumulate from now on is trustworthy for future execution-time measurement.

## Acceptance Criteria

- Full lifecycle exercised on the Pi against production data: create, edit, set minutes, complete, reopen, complete, clone, import, delete — each step's event verified in `todo:changes` with correct op, id stability, source, non-decreasing `ts`, and a valid `time_minutes` (the edited value where set; `0` on clone/import).
- History and cycle-time endpoints return correct results on the Pi for at least one real task lifecycle and one baseline-origin task, including `time_minutes` and `reported_minutes`.
- An event with missing or invalid `time_minutes` is rejected with the documented validation error on both read endpoints; no zeros or clamped values are returned.
- No TODO hash or event contains `hours`, `minutes`, `duration`, `elapsed`, or `active_time`; `time_minutes` is the only time-tracking attribute.
- Baseline marker present exactly once; restarting the service emits no new baseline events and does not alter minutes.
- Reports, export, gadget, and day pages behave as before the feature (spot-check against pre-feature behaviour, including one export diff with the `time_minutes` column).
- AGENTS.md and README.md describe the system as built, including the `time_minutes` contract and its consumption by CDC; no stale statement remains (search for "no index and no cache" era wording and any claim that TODOs have no identity beyond their slot).
- The feature folder `ai/features/todos/018_todoers_CDC/` is moved to `ai/features/done/` in this task's PR, following the existing convention, once all six tasks are merged.

## Architectural Notes

- Verification order matters: macOS/Docker first (DB 1), Pi last (DB 0), because baseline against production is one-way. Take a Redis snapshot (`BGSAVE`) on the Pi before deploying 018-03/018-04 if that has not already happened, and note the snapshot in the PR description.
- If verification reveals event volume or write latency problems on the Pi (measure: time a day-page autosave edit before/after), record the numbers in the PR; the deferred-index trigger from 018-05 is the pre-agreed response, not an ad-hoc fix.
- This task is also where the timing.csv rows for 018-01…018-05 are sanity-checked against AGENTS.md §9 (Kind, HumanReview bracket, SpecMisses filled) — the feature that measures task time should itself be measured cleanly.

## Tests

- Full suite green: `cargo test`, `cargo fmt`, `cargo clippy` (no warnings).
- One end-to-end test added if the suite lacks it: full lifecycle through routes → history endpoint → aggregate endpoint, asserting ops, metric values, and `time_minutes`/`reported_minutes`.
- A regression test asserts that no event or TODO hash exposes an `hours`, `minutes`, `duration`, `elapsed`, or `active_time` attribute alongside `time_minutes`.
- `python3 scripts/validate_timing.py` passes with the feature's rows included.

## Verification

- The acceptance criteria above, executed on macOS and then on the Pi, with `redis-cli` evidence (`XLEN todo:changes`, a sample `XRANGE` showing `time_minutes`, `GET todo:changes:baseline`) pasted into the PR description.
- README/AGENTS.md read-through by someone who did not write them: every claim checked against the code, including the `time_minutes` validation and the absence of duplicate time fields.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 018_06_cdc_verification
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=018_06_cdc_verification`, `Kind=implementation`, `MinutesEstimation=90`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
