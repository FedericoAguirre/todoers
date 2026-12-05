# Reporting module implementation — session summary

**Session ID:** ses_db927bc59ffeCTxlr6B05WzWsl
**Created:** 12/05/2026, 9:36 a.m.
**Updated:** 12/05/2026, 10:35 a.m.
**Model:** opencode / big-pickle
**Scope:** Implement the reporting module backlog (`ai/features/todos/005_reporting_module_backlog`, B-01…B-21), document the UI/UX placement of the report time window, apply the resulting time-window fix and the streak-legend width fix, record timing per task and per fix, and prepare the branch for a PR.

---

## Requests

1. Implement `ai/features/todos/005_reporting_module_backlog/README.md` (21 tasks, B-01…B-21) using Sr Developers, keeping one `timing.csv` entry per task.
2. As a Todoers user, see the report time window either in the Summary section or beside the “View report” button; provide a UI/UX recommendation on placement.
3. As a software architect, write the implementation document for that recommendation into `ai/features/todos/005_reporting_module_specs_definition.md`.
4. As a Sr software developer, implement the document and record the change in `timing.csv` as a fix for the 005 epic.
5. Make the streak legend (“An empty or imperfect day breaks it; an in-progress today does not…”) the same width as the summary card, and update `timing.csv`.
6. Compact the session, save it under `ai/sessions/`, commit, and prepare the PR.

## Decisions

- **Strict MVC honored:** `Repository → Service → Controller → View`. The controller owns I/O; the reporting service is a pure `build(period, reference, today, &[Todo]) -> Report`.
- **Whole-history read:** `TodoRepository::list_all() -> Result<Vec<Todo>, RepositoryError>`; Redis uses one `SCAN` pass (`MATCH todo:*:priority:*`, `COUNT 500`) with key validation/dedupe and pipelined `HGETALL` batches of 256. No `KEYS`, no index, no cache.
- **Failure handling:** a store failure maps to an accessible 503 page with `Retry-After: 5`, never silent zeros. Invalid date falls back to today with a notice; unknown period normalizes to week.
- **Report semantics:** future-dated TODOs count only as planned ahead; rate is aggregate completed ÷ planned over the elapsed window; `Report.rate` is `None` only for a future-only period and `Some(0)` for an empty elapsed window; the streak is global/contextual and exempts an in-progress today.
- **Chart:** server-rendered inline SVG from one renderer (`report_chart_view::render(&Report, Mode)`), also downloadable as a self-contained attachment with `nosniff`/`no-store`/CSP headers. No chart library, no client-side chart code, no data export.
- **Time-window placement:** put the selected window in the Summary section, under the `Summary` heading and above the metrics grid — not beside the “View report” button. Rationale: context with the numbers, survives HTMX swaps, fits 360 px, and the window reads as report result rather than form metadata.
- **Streak legend width:** the Streak metric spans the full grid (`grid-column: 1 / -1`) so its legend is the same width as the summary card instead of being squeezed into one narrow column.
- **No new crates, no new stylesheet, no inline styles, no per-page scripts.**

## Implementation

| File | Change |
| - | - |
| `src/data/error.rs` | New `RepositoryError` (no credentials/URLs leaked). |
| `src/data/traits.rs` | `TodoRepository::list_all()` contract. |
| `src/data/redis_todo_repository.rs` | Redis `list_all()`: `SCAN` + dedupe + pipelined `HGETALL`; key parser and tests. |
| `src/data/memory_repository.rs` | Memory `list_all()` mirroring the contract, sorted; tests. |
| `src/models/report.rs` | Report domain types (`Period`, `Window.elapsed_end`, `Totals`, `DayStats`, `GroupRow`, `WeekdayRow`, `Bucket`, `Comparison`, `Notice`, `Report`); shape tests. |
| `src/services/report_period.rs` | Week/month/quarter/year resolution, elapsed windows, baselines with elapsed cap and leap-day shift, bucket boundaries; tests. |
| `src/services/report_service.rs` | Totals/rate/day stats/notices, categories, weekdays, trend buckets, comparisons (year collapse), global streak with today exemption; tests. |
| `src/controllers/report_controller.rs` | `GET /reports` (full page + `hx-request` fragment, invalid date notice, 503) and `GET /reports/trend.svg` (attachment headers); tests. |
| `src/views/report_view.rs` | Report page shell, period form, notices, summary (with time window), comparisons/categories/weekdays/detail/tables, trend section + text equivalent + download link; tests. |
| `src/views/report_chart_view.rs` | Inline/download SVG renderer with `<title>`/`<desc>`, future/empty states; tests. |
| `src/views/nav_view.rs` | `Reports` nav entry with active/`aria-current` state; tests. |
| `src/main.rs` | Registered `/reports` and `/reports/trend.svg`. |
| `src/data/mod.rs`, `src/models/mod.rs`, `src/services/mod.rs`, `src/controllers/mod.rs`, `src/views/mod.rs` | Module registration. |
| `static/styles.css` | Report page styles, responsive tables at 360 px, `.report-window`, full-width streak metric. |
| `ai/features/todos/005_reporting_module_specs_definition.md` | New §16 implementation document (time-window placement, markup/accessibility, files, tests, acceptance criteria, risks). |
| `timing.csv` | One row per backlog task; time-window fix row; fix rounds on the 005 epic row. |
| `ai/sessions/session-db927bc59ffeCTxlr6B05WzWsl.md` | This compact session record. |

## Verification

- `cargo fmt` — pass
- `cargo clippy --all-targets -- -D warnings` — pass (a few existing lints exposed by the strict gate were fixed)
- `cargo test` — **62 tests pass, 0 failed**
- Manual UAT on macOS and the Pi cross-compile/smoke were **not** run in this session (no live Pi/Redis UAT here); automated coverage and the dev build are green.

## Notes

- Timing rows (via the `implementation-timing` script): B-01…B-21 recorded individually; `005_reporting_module_time_window_fix` (15 min estimate) recorded; the 005 epic row `005_reporting_module_backlog` carries fix rounds #1 and #2.
- Commits on `005_reporting_implementation`: `7b64bd4` (reporting module), `bdef293` (time-window fix + §16), `455c27a` (legend width fix).
- Branch: `005_reporting_implementation`; PR targets `main`.
- This file is a compact record; the full transcript was not committed.
