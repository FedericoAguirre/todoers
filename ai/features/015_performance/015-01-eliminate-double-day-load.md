# User Story: Eliminate the Double Day Load

**Feature:** 015-01 · **Branch:** `015_01_double_day_load` · **Estimated Development Time: 60 minutes** (20 implementation + 15 tests + 15 verification + 10 documentation)

## Context

The performance analysis of 2026-12-08 (codebase at `main` v1.2.0) found that rendering a day loads that day's TODOs twice. `render_day` in `src/controllers/day_controller.rs` calls `list_for_date(date)` and then `has_recorded(date)` — and `has_recorded` is itself a full `list_for_date` followed by `.iter().any(|todo| todo.has_description())`. Every day-page load therefore pays for one `SCAN` + pipelined `HGETALL` round-trip group twice. The same double load happens in the `clone_day` handler after a successful clone.

## User Story

As a user opening the Todos page, I want the day to load with a single read of that day's TODOs, so the page renders faster and Redis does half the work — with exactly the same content on screen.

## Acceptance Criteria

- `render_day` calls `list_for_date` exactly once per request and derives `has_recorded` from the already-loaded vector (`todos.iter().any(|todo| todo.has_description())`).
- The `clone_day` handler likewise derives `has_recorded` from the target day's TODOs it already loaded, with no second `has_recorded` call.
- The rendered page is byte-identical in content to before for the same data: same rows, same categories, same "recorded" behaviour (progress gadget, add-row availability).
- `has_recorded` stays on the `TodoRepository` trait (other callers and tests may still use it); only the two controller call sites stop calling it redundantly.
- No change to the Redis schema, routes, or the tolerant `list_for_date` contract.

## Architectural Notes

- This is a controller-layer change only: `src/controllers/day_controller.rs` (`render_day` and the `hx-request` branch of `clone_day`). No repository, service, or view changes.
- Do not cache anything to achieve this; the fix is using data already in hand.
- Follow the existing style: the derived value is a plain `let has_recorded = ...` next to the `list_for_date` call.

## Tests

- Existing day-controller tests stay green.
- Add a test proving a day render performs a single `list_for_date` call (e.g. a small counting repository wrapper in the test module) and a test proving `has_recorded` is true when a loaded TODO has a description and false when the day is empty or has only blank rows.

## Verification

- Run the full suite (`cargo test`), `cargo fmt`, `cargo clippy` (no warnings).
- Manual pass on macOS: open `/` and `/day/<date>` for a day with TODOs and an empty day; confirm identical rendering and that the progress gadget and add-row behaviour are unchanged. Repeat the happy path on the Pi.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 015_01_double_day_load
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in the `timing.csv` file (repository root) when the work is done: one row for this story with the columns `Feature,MinutesEstimation,AIModel,Start,End,SpecMisses,FixesStart,FixesEnd,Fixes,Notes`. Use `Feature=015_01_double_day_load`, `MinutesEstimation=60`, and record the actual start/end timestamps plus any spec misses or fixes.
