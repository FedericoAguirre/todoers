User Story: Clone the Selected Day (past, today or planned)

As a todoers user I want to be able to clone the "selected" day to another date, so I have more usage flexibility. The app was believed to clone today's TODOs only; the user wants to clone past or planned TODOs as well.

Estimated Development Time: 45 minutes (user-provided estimate; verification + regression tests + wording clarification, no behavior change).

Finding (2026-12-07)
- The behavior already existed on `main`: the clone form posts a hidden `source` input set to the day on screen, and `todo_service::clone_day` clones from that source. Verified live end-to-end with a past day (2026-12-01 → 2026-12-20). The source is the selected day, never implicitly today.
- Scope agreed with the user: keep the behavior, prove it with regression tests, and fix the clone wording so the selected-day source is explicit.

Acceptance Criteria
- The clone form's hidden `source` equals the day rendered on screen, for past, current and planned future days alike (regression tests at view and handler level).
- Cloning a past day and a planned future day through `POST /todos/clone` copies description/priority/category, recomputes the target weekday, forces `is_done = false`, and leaves the source untouched (handler tests use dates relative to the real clock).
- The clone form wording names the source explicitly: label "Copy the selected day's TODOs to"; help text "The source is the selected day ({date}) — past, today or planned."
- The confirmation message names both dates: "Cloned N TODO(s) from {source} to {target} ({weekday})."
- README (clone description + UAT step 6) and AGENTS.md (§3 Clone rule, §7 checklist) document the explicit-source wording in the same change.
- `cargo fmt`, `cargo clippy` (no warnings), `cargo test` green; manual smoke on the local Docker Redis (DB 1) with test data cleaned up.

Architectural Notes
- No behavior change: routes, service, repository and HTMX flow are untouched; only view wording, the controller's confirmation string, tests and docs changed.
- No new crates; `chrono` (already in the tree) derives the clock-relative test dates.
- All clone rules from 003_clone_todos remain in force: append after the highest target priority, no deduplication, calendar follows the target date, disabled control on empty days.