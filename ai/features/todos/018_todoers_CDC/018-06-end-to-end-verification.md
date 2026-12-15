# User Story: End-to-End Verification and Documentation

**Feature:** 018-06 · **Branch:** `018_06_cdc_verification` · **Estimated Development Time: 90 minutes** (30 implementation + 30 tests + 30 documentation/verification)

## Context

Tasks 018-01 to 018-05 build CDC in slices, each verified on its own. This closing task proves the feature as a whole on the production target (Raspberry Pi, Redis DB 0), reconciles the documentation so the next reader understands the system as built, and records the operational rules for living with an ever-growing event log.

## Decision (binding)

- No new behaviour in this task. Any defect found during verification is fixed here only if it is small and clearly within feature scope; anything larger becomes its own story and is recorded as a spec miss in `timing.csv`.
- Documentation is reconciled, not appended blindly: AGENTS.md §3 (data model), §2 (routes), and §8 (definition of done) must describe CDC as implemented, and README.md gains a short "Change history (CDC)" section covering the stream, identity/version fields, baseline semantics, and how to inspect history (`XRANGE`, the two JSON endpoints).
- Operational rules recorded in README: the stream is append-only and must be included in any Redis backup/restore procedure; `MAXLEN ~ 100000` is a safety cap, not a retention policy; deleting `todo:changes:baseline` re-runs baseline assignment safely but is not a routine operation; restoring an old Redis snapshot without the stream (or vice versa) breaks history continuity and must be treated as a data-loss event, not a routine rollback.

## User Story

As the maintainer running todoers on the Pi, I want the CDC feature verified end to end on production and documented as built, so the history I accumulate from now on is trustworthy for future execution-time measurement.

## Acceptance Criteria

- Full lifecycle exercised on the Pi against production data: create, edit, complete, reopen, complete, clone, import, delete — each step's event verified in `todo:changes` with correct op, id stability, source, and non-decreasing `ts`.
- History and cycle-time endpoints return correct results on the Pi for at least one real task lifecycle and one baseline-origin task.
- Baseline marker present exactly once; restarting the service emits no new baseline events.
- Reports, export, gadget, and day pages behave as before the feature (spot-check against pre-feature behaviour, including one export diff).
- AGENTS.md and README.md describe the system as built; no stale statement remains (search for "no index and no cache" era wording and any claim that TODOs have no identity beyond their slot).
- The feature folder `ai/features/todos/018_todoers_CDC/` is moved to `ai/features/done/` in this task's PR, following the existing convention, once all six tasks are merged.

## Architectural Notes

- Verification order matters: macOS/Docker first (DB 1), Pi last (DB 0), because baseline against production is one-way. Take a Redis snapshot (`BGSAVE`) on the Pi before deploying 018-03/018-04 if that has not already happened, and note the snapshot in the PR description.
- If verification reveals event volume or write latency problems on the Pi (measure: time a day-page autosave edit before/after), record the numbers in the PR; the deferred-index trigger from 018-05 is the pre-agreed response, not an ad-hoc fix.
- This task is also where the timing.csv rows for 018-01…018-05 are sanity-checked against AGENTS.md §9 (Kind, HumanReview bracket, SpecMisses filled) — the feature that measures task time should itself be measured cleanly.

## Tests

- Full suite green: `cargo test`, `cargo fmt`, `cargo clippy` (no warnings).
- One end-to-end test added if the suite lacks it: full lifecycle through routes → history endpoint → aggregate endpoint, asserting ops and metric values.
- `python3 scripts/validate_timing.py` passes with the feature's rows included.

## Verification

- The acceptance criteria above, executed on macOS and then on the Pi, with `redis-cli` evidence (`XLEN todo:changes`, sample `XRANGE`, `GET todo:changes:baseline`) pasted into the PR description.
- README/AGENTS.md read-through by someone who did not write them: every claim checked against the code.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 018_06_cdc_verification
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=018_06_cdc_verification`, `Kind=implementation`, `MinutesEstimation=90`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
