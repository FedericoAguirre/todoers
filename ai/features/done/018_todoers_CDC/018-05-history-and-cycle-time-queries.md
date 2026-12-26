# User Story: History and Cycle-Time Read Model

**Feature:** 018-05 · **Branch:** `018_05_history_read_model` · **Estimated Development Time: 180 minutes** (90 implementation + 60 tests + 30 verification)

## Context

Tasks 018-01 to 018-04 produce a complete, timestamped event log in `todo:changes`. This task is the first consumer: read a TODO's history and derive execution-time metrics from it. It deliberately ships data and metrics as JSON, not UI — presentation decisions deserve their own feature once the numbers prove useful.

## Decision (binding)

- **History query:** all events for one `todo_id`, in stream order, reconstructed as state transitions (each event's after-state; the change is the diff against the previous event). Exposed as `GET /api/todos/history/{id}` returning JSON: the id, current state (last event's after-state, or `deleted` status, including `time_minutes`), and the event list with `ts`, `op`, `source`, `time_minutes`, and changed fields. Unknown id → 404 JSON, consistent with the export API's error style.
- **Cycle-time metrics**, computed by a pure service over the event list (no Redis in the math, mirroring `report_service`):
  - `lead_time`: first `completed.ts` − `created.ts`.
  - `active_time`: wall-clock sum of intervals where the task was not done, from `created` to final `completed`, excluding reopened gaps. (With day-granularity planning this is a timestamp-derived upper bound; the API labels it wall-clock and never presents it as self-reported effort. Effort comes from `reported_minutes`.)
  - `reopenings`: count of `reopened` events.
  - `lateness`: first `completed.ts` − end of planned date (23:59:59 America/Mexico_City of the `date` on the completion event). Negative means closed before its day ended; completing a future-dated task early is visible, not hidden.
  - `reported_minutes`: the `time_minutes` value from the completion event — the task's self-reported elapsed effort in whole minutes. This is the duration the CDC algorithm consumes for effort/elapsed statistics; it is not derived from `lead_time` or `active_time`, and no `hours`, `minutes`, `duration`, or `elapsed` field is read or stored.
  - Tasks whose first event is `baseline` are excluded from lead/active aggregates and reported in a separate `baseline_origin` count. Their reopenings and lateness after baseline are still computable and included where defined. `reported_minutes` is still available for baseline-origin tasks because it is recorded state, not a reconstructed timestamp.
- **Aggregate endpoint:** `GET /api/reports/cycle-times?from=YYYY-MM-DD&to=YYYY-MM-DD` returning count, median and mean lead time, median lateness, total reopenings, total/median/mean `reported_minutes`, and the baseline-origin count, over tasks completed in the range. Median is the headline statistic; means are reported but task times are heavy-tailed and the median is the honest centre.
- **Event validation:** the read model requires a valid `time_minutes` (`0..=10080`) in every event it consumes. A missing, negative, fractional, non-numeric, or over-cap value is a validation error, never a zero or a clamp: the history endpoint returns 422 JSON with `{"error":"invalid_change_event"}`, and the aggregate endpoint fails the same way rather than reporting misleading duration statistics.
- **Read path is a stream scan.** `XRANGE todo:changes - +`, parse, filter/group in memory — the same posture as `list_all`. No secondary index in v1.

## User Story

As the user planning my days in todoers, I want to ask how long tasks actually take — per task and in aggregate — so future estimates and day plans are based on measured execution times instead of guesses.

## Acceptance Criteria

- `GET /api/todos/history/{id}` returns the full ordered history for a task that was created, edited, completed, reopened, and completed again, with correct changed-field diffs including `time_minutes`; a deleted task returns its history with final status `deleted` and its last minutes; an unknown id returns 404.
- Cycle-time math is unit-tested on synthetic event lists: simple create→complete; reopen gaps excluded from `active_time` but included in `lead_time`; completion before the planned date (negative lateness); completion days after (positive lateness); `reported_minutes` equal to the completion event's `time_minutes` (for example `45`); baseline-origin exclusion; duplicate baseline events (018-04 crash case) deduplicated by first occurrence.
- Aggregate endpoint validates the date range like the export API (missing/inverted range → 400 JSON; empty range → zeros with count 0, not an error — unlike export, an empty metric set is a valid answer), and its `reported_minutes` totals/median/mean match the event values.
- An event with missing, negative, fractional, non-numeric, or over-cap `time_minutes` produces a 422 validation error on both read endpoints; no zeros or clamped values are returned.
- No event or TODO hash contains an `hours`, `minutes`, `duration`, `elapsed`, or `active_time` attribute. Responses may expose the derived wall-clock metrics (`lead_time`, `active_time`, `lateness`) but never a second stored minutes field; `time_minutes` is the only time-tracking attribute.
- A Redis failure on the read path returns 503 JSON, never zeros masquerading as data (same contract as reports).
- No write-path change; no HTML page in this task; existing routes untouched.

## Architectural Notes

- Layering follows the house MVC: a `history_service` (pure functions over `Vec<ChangeEvent>`) plus a thin controller that reads the stream through the data layer. The stream read belongs behind a small trait or repository method (`list_changes`) so the service tests need no Redis; do not let the controller issue raw `XRANGE`.
- JSON rendering without a new dependency if the existing export API already hand-renders JSON — follow that precedent. If it does not, justify `serde`/`serde_json` in the PR per constitution Principle II (they are already in the dependency tree via axum; promoting to direct dependencies is the honest move, not a new supply chain).
- Deferred index, with trigger: if `XRANGE` over the full stream exceeds ~200 ms on the Pi or the stream passes ~50k entries, add a per-TODO sorted set `todo:history:{id}` (score = stream entry ms, member = entry ID) written by the decorator in the same atomic unit, and backfill it from the stream. Until then, the scan is the design, not a shortcut.
- Timezone: `ts` stays UTC epoch ms everywhere; only the lateness boundary converts the planned date to end-of-day America/Mexico_City. Use the existing chrono dependency; hardcoding the zone is acceptable for this single-user app if documented, `chrono-tz` needs justification like any crate.
- Duration semantics: keep wall-clock (`lead_time`, `active_time`, `lateness`) and self-reported effort (`reported_minutes`) explicitly separate in code comments and JSON field names. `time_minutes` is the only source for effort; never synthesize it from timestamps or accept an `hours`/`minutes`/`duration` alias.
- Update AGENTS.md in the same change: §2 routes table gains the two endpoints; §3 notes the read model, `time_minutes` consumption/validation, and the deferred-index trigger. README's CDC section must document `time_minutes` in history/aggregate responses.

## Tests

- Pure service tests for every metric case in the acceptance criteria, including `reported_minutes` from a `time_minutes=45` completion, median behaviour on even/odd counts, empty input, and missing/invalid minutes raising a validation error.
- Handler tests: history found/deleted/unknown; aggregate range validation; 422 for an event with missing/invalid `time_minutes`; 503 on store failure (failing repository double, as existing handler tests do).
- End-to-end: create with minutes, complete, reopen, complete through real routes against the memory-backed stack, then read history and aggregate and assert the numbers, including `time_minutes`.
- Full existing suite stays green.

## Verification

- `cargo test`, `cargo fmt`, `cargo clippy` (no warnings).
- Manual pass on macOS: perform a small task lifecycle with `time_minutes` set to a known value, curl both endpoints, sanity-check the arithmetic and the reported minutes by hand. Repeat on the Pi against production history accumulated since 018-03 deployed.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 018_05_history_read_model
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=018_05_history_read_model`, `Kind=implementation`, `MinutesEstimation=180`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
