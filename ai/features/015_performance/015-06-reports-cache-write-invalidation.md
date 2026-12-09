# User Story: Reports Cache With Invalidation on Every Write

**Feature:** 015-06 · **Branch:** `015_06_reports_cache` · **Estimated Development Time: 210 minutes** (75 implementation + 60 tests + 45 verification + 30 documentation)

## Context

The performance analysis of 2026-12-08 (codebase at `main` v1.2.0) found that every view of `/reports` scans the full TODO history twice: `show()` calls `list_all()` and the chart request `trend_svg()` calls `list_all()` again (`src/controllers/report_controller.rs`), each one a `SCAN COUNT 500` plus pipelined `HGETALL` batches over every stored TODO. The report service itself (`src/services/report_service.rs`) is linear in the number of TODOs; the cost is the repeated full-history scan. AGENTS.md §3 currently states reports have "no index and no cache" and §8 requires a decision before adding either — this story is that decision, and it amends AGENTS.md accordingly.

## Decision (binding)

A cache is allowed for reports under exactly these rules:

- The cache holds the result of `list_all()` (the full TODO list), shared by the reports page, the trend SVG, and the CSV export — all three read through it.
- **The cache is invalidated on every write.** Any successful write to the TODO store — `save`, `set_done`, `delete_for_date`, and every operation built on them (`clone_day`, import) — clears the cache. A read after any write always sees fresh data.
- There is no time-based expiry: correctness comes from invalidation, not from a TTL.
- The app is single-user and single-process (one systemd service on the Pi), so an in-process cache is sound; no cross-process invalidation is needed.

## User Story

As a user opening the Reports page, I want the page and its chart to share one read of the history instead of scanning it twice, so reports render faster — while every edit, toggle, clone, or import is visible in the next report immediately, exactly as if there were no cache.

## Acceptance Criteria

- `show()` and `trend_svg()` for the same query share a single `list_all()` result: one page view (page + chart) performs exactly one full-history scan when nothing was written in between.
- The CSV export (`GET /todos/export.csv` and `GET /api/todos/export`) also reads through the same cache.
- After any successful TODO write — single `save`, `set_done`, `delete_for_date`, `clone_day`, import — the very next report/export reflects the write. No stale report is ever served after a write.
- A failed write does not invalidate the cache (nothing changed, the cached data is still correct).
- The cache holds at most one TODO list (the latest); memory growth is bounded by the size of the history, same as one `list_all()` result.
- The 503 behaviour is unchanged: if the underlying `list_all()` fails, the report page and the SVG return 503 with `Retry-After: 5` as today, and a failed scan is not cached as an empty list.
- No change to the Redis schema, routes, report math, or the `list_all` tolerant/strict contracts.

## Architectural Notes

- Recommended design: a small decorator repository (e.g. `CachedTodoRepository`) wrapping any `TodoRepository` and held in `AppState` in place of the bare Redis repository in `main.rs`. It keeps `Arc<Mutex<Option<Vec<Todo>>>>`; `list_all` fills it on a miss and returns a clone on a hit; `save`, `set_done`, and `delete_for_date` delegate and then clear it on success. This puts invalidation at exactly one point — the trait's write methods — so `clone_day` and the import service (which only write through the trait) invalidate automatically, and the export benefits without any controller change.
- Alternative considered and rejected: caching the built `Report` inside `report_controller`. It would not cover the export, and it would duplicate the invalidation logic in two controllers.
- `MemoryTodoRepository` stays unwrapped in tests unless a test explicitly wraps it; the decorator must itself be unit-tested with the memory repository underneath.
- Do not cache per period or per date: the cached unit is the TODO list, and the pure report service keeps filtering periods in memory exactly as today.
- Update AGENTS.md in the same change: amend the §3 reports bullet ("no index and no cache") to record this cache and its invalidation rule, and note the decision in §8. Update README.md if it states reports have no cache.

## Tests

- All existing report, export, clone, and import tests stay green.
- Add tests for the decorator: second `list_all` after a first one issues no second scan (counting inner repository); `save`, `set_done`, and `delete_for_date` each invalidate so the next `list_all` re-reads; a failed write does not invalidate; a failed `list_all` is not cached.
- Add a handler-level test: `show()` followed by `trend_svg()` with the same query performs one underlying scan; then a `save` and a second `show()` performs a fresh scan and shows the new TODO.

## Verification

- Run the full suite (`cargo test`), `cargo fmt`, `cargo clippy` (no warnings).
- Manual pass on macOS: open `/reports`, toggle a TODO done, re-open `/reports` and confirm the change is reflected; clone a day, re-open `/reports`; import a file, export the same range and confirm the new TODOs are present. Repeat the happy path on the Pi.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 015_06_reports_cache
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in the `timing.csv` file (repository root) when the work is done: one row for this story with the columns `Feature,MinutesEstimation,AIModel,Start,End,SpecMisses,FixesStart,FixesEnd,Fixes,Notes`. Use `Feature=015_06_reports_cache`, `MinutesEstimation=210`, and record the actual start/end timestamps plus any spec misses or fixes.
