# User Story: History and Cycle-Time Read Model

**Feature:** 018-05 · **Branch:** `018_05_history_read_model` · **Estimated Development Time: 180 minutes** (90 implementation + 60 tests + 30 verification)

## Context

Tasks 018-01 to 018-04 produce a complete, timestamped event log in `todo:changes`. This task is the first consumer: read a TODO's history and derive execution-time metrics from it. It deliberately ships data and metrics as JSON, not UI — presentation decisions deserve their own feature once the numbers prove useful.

## Decision (binding)

- **History query:** all events for one `todo_id`, in stream order, reconstructed as state transitions (each event's after-state; the change is the diff against the previous event). Exposed as `GET /api/todos/history/{id}` returning JSON: the id, current state (last event's after-state, or `deleted` status), and the event list with `ts`, `op`, `source`, and changed fields. Unknown id → 404 JSON, consistent with the export API's error style.
- **Cycle-time metrics**, computed by a pure service over the event list (no Redis in the math, mirroring `report_service`):
  - `lead_time`: first `completed.ts` − `created.ts`.
  - `active_time`: sum of intervals where the task was not done, from `created` to final `completed`, excluding reopened gaps. (With day-granularity planning this is an upper bound on effort, and the API names it as elapsed, not effort.)
  - `reopenings`: count of `reopened` events.
  - `lateness`: first `completed.ts` − end of planned date (23:59:59 America/Mexico_City of the `date` on the completion event). Negative means closed before its day ended; completing a future-dated task early is visible, not hidden.
  - Tasks whose first event is `baseline` are excluded from lead/active aggregates and reported in a separate `baseline_origin` count. Their reopenings and lateness after baseline are still computable and included where defined.
- **Aggregate endpoint:** `GET /api/reports/cycle-times?from=YYYY-MM-DD&to=YYYY-MM-DD` returning count, median and mean lead time, median lateness, total reopenings, and the baseline-origin count, over tasks completed in the range. Median is the headline statistic; means are reported but task times are heavy-tailed and the median is the honest centre.
- **Read path is a stream scan.** `XRANGE todo:changes - +`, parse, filter/group in memory — the same posture as `list_all`. No secondary index in v1.

## User Story

As the user planning my days in todoers, I want to ask how long tasks actually take — per task and in aggregate — so future estimates and day plans are based on measured execution times instead of guesses.

## Acceptance Criteria

- `GET /api/todos/history/{id}` returns the full ordered history for a task that was created, edited, completed, reopened, and completed again, with correct changed-field diffs; a deleted task returns its history with final status `deleted`; an unknown id returns 404.
- Cycle-time math is unit-tested on synthetic event lists: simple create→complete; reopen gaps excluded from `active_time` but included in `lead_time`; completion before the planned date (negative lateness); completion days after (positive lateness); baseline-origin exclusion; duplicate baseline events (018-04 crash case) deduplicated by first occurrence.
- Aggregate endpoint validates the date range like the export API (missing/inverted range → 400 JSON; empty range → zeros with count 0, not an error — unlike export, an empty metric set is a valid answer).
- A Redis failure on the read path returns 503 JSON, never zeros masquerading as data (same contract as reports).
- No write-path change; no HTML page in this task; existing routes untouched.

## Architectural Notes

- Layering follows the house MVC: a `history_service` (pure functions over `Vec<ChangeEvent>`) plus a thin controller that reads the stream through the data layer. The stream read belongs behind a small trait or repository method (`list_changes`) so the service tests need no Redis; do not let the controller issue raw `XRANGE`.
- JSON rendering without a new dependency if the existing export API already hand-renders JSON — follow that precedent. If it does not, justify `serde`/`serde_json` in the PR per constitution Principle II (they are already in the dependency tree via axum; promoting to direct dependencies is the honest move, not a new supply chain).
- Deferred index, with trigger: if `XRANGE` over the full stream exceeds ~200 ms on the Pi or the stream passes ~50k entries, add a per-TODO sorted set `todo:history:{id}` (score = stream entry ms, member = entry ID) written by the decorator in the same atomic unit, and backfill it from the stream. Until then, the scan is the design, not a shortcut.
- Timezone: `ts` stays UTC epoch ms everywhere; only the lateness boundary converts the planned date to end-of-day America/Mexico_City. Use the existing chrono dependency; hardcoding the zone is acceptable for this single-user app if documented, `chrono-tz` needs justification like any crate.
- Update AGENTS.md in the same change: §2 routes table gains the two endpoints; §3 notes the read model and the deferred-index trigger.

## Tests

- Pure service tests for every metric case in the acceptance criteria, including median behaviour on even/odd counts and empty input.
- Handler tests: history found/deleted/unknown; aggregate range validation; 503 on store failure (failing repository double, as existing handler tests do).
- End-to-end: create, complete, reopen, complete through real routes against the memory-backed stack, then read history and aggregate and assert the numbers.
- Full existing suite stays green.

## Verification

- `cargo test`, `cargo fmt`, `cargo clippy` (no warnings).
- Manual pass on macOS: perform a small task lifecycle, curl both endpoints, sanity-check the arithmetic by hand. Repeat on the Pi against production history accumulated since 018-03 deployed.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 018_05_history_read_model
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=018_05_history_read_model`, `Kind=implementation`, `MinutesEstimation=180`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
