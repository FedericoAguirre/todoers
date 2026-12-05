# B-13 — Report page shell, period form, summary card, states

| Field | Value |
| :-- | :-- |
| Estimate | 50 min |
| Wave | 1–2 |
| Depends on | B-03, B-05 |
| Blocks | B-14, B-17, B-18, B-19 |
| Lane | D4 |
| Owner | Mid developer |
| Primary files | `src/views/report_view.rs` (new), `src/views/mod.rs` |
| Requirements | FR-001, FR-005, FR-011–FR-017, FR-026–FR-030, FR-032–FR-036, FR-038, FR-048; D-22, D-33 |
| Architect reference | §7.6, §7.7 (page structure), §7.9 |

## Context

This task builds the page frame: the native period form, the notices, the summary card, the empty/future/invalid states, and the 503 page. Tables and the trend are added by B-14 and B-17 through functions called from `render_body`.

## Scope — follow the architect's design exactly

1. Public functions:

   ```rust
   pub fn render(report: &Report, todos_href: &str) -> Html<String>; // full page
   pub fn render_body(report: &Report) -> String;                   // <main id="report-body">
   pub fn render_unavailable(current_location: &str) -> Html<String>; // 503 page
   ```

2. `render` uses `super::layout::page(title, body, Active::Reports, todos_href)` with `title = "Reports — {Week|Month|Quarter|Year}"`.
3. `render_body` structure (exact order from §7.7):
   `<main id="report-body">` → period form → notices → summary card (rate, counts, day stats, streak) → comparison block (B-14) → category table (B-14) → trend + download (B-17) → weekday table (B-14) → detail table (B-14) → `</main>`.

   The streak is part of the summary card, exactly as §7.7 lists it; do not add a separate streak section.
4. **Period form** (native first):
   - `<form method="get" action="/reports" hx-get="/reports" hx-target="#report-body" hx-swap="outerHTML" hx-push-url="true">`;
   - `<label for="period">Period</label>` and a `<select id="period" name="period">` with exactly four options (`week`, `month`, `quarter`, `year`) and the current one `selected`;
   - a hidden `<input type="hidden" name="date" value="{reference}">` so changing the period keeps the reference date;
   - `<button type="submit">View report</button>`;
   - no inline handlers, no JS module.
5. **Notices**: render every `Notice` as visible text, never color-only:
   - `TodayInProgress` → "Today is in progress; it counts as pending and does not break the streak."
   - `InvalidDate` → "That date is not valid; showing today instead."
   - `NoTodos` → "No TODOs recorded in this period."
   - `PlannedAheadOnly` → "Only future TODOs are recorded in this period."
   - `FutureOnly` → "This period is entirely in the future; performance metrics are unavailable."
   - `UncategorizedMerged` → footnote owned by B-14.
   - `BaselineLengthDiffers` → owned by B-14.
6. **Summary card**: a `<dl>` with rate as the focal figure (`{n}%` for `Some(n)`; "Not available" for a future-only `None`), planned, completed, pending, planned ahead, active days, perfect days, days without records, and streak (`{n} days` / "Unavailable" for a future-only `None`). An empty elapsed period shows `0%`, not "Not available". Counts always accompany the percentage.
   - The streak entry also carries the §4.5/FR-038 rule in accessible text: an empty or imperfect day breaks it, while an in-progress today does not.
   - When `TodayInProgress` is present, the streak entry says today is in progress.
   - No editing controls.
7. **States**: empty and future-only periods use the summary zeros plus the notice; no error page. The 503 page explains the failure and links back to `current_location` with "Try again".
8. Accessibility: labels on the form, `role="status"` on notices, `aria-live="polite"` on the notices/summary wrapper so an HTMX swap is announced, focus-visible inherited, no color-only meaning.
9. Register `pub mod report_view;` in `src/views/mod.rs`.

## Acceptance criteria

- [ ] Full page renders inside the shared layout with the Reports nav entry active.
- [ ] Fragment is exactly `<main id="report-body">…</main>` and contains the form.
- [ ] The form has four periods, a visible label, a submit button, and a hidden date; it works with JavaScript disabled.
- [ ] The default period is week and the default date is today when the controller passes them.
- [ ] Notices are readable text, not icons or colors alone.
- [ ] Empty, future-only, and invalid-date states show clear text and no error styling; an empty elapsed period shows `0%`, a future-only period shows "Not available".
- [ ] The 503 page has a retry link and no zeros.

## Tests to add

- Four options, `selected` on the current period, form action and `hx-target`.
- Hidden date equals `report.reference`.
- Summary shows `{n}%` for `Some(n)` and "Not available" for `None`; an empty elapsed period shows `0%` and still shows counts.
- Streak entry shows the day count and the rule text (empty/imperfect breaks, today in progress exempt).
- Each notice text appears.
- Empty and future-only states.
- `render_body` starts with `<main id="report-body">` and the full page contains `<html>`.
- Unavailable page contains "Try again" and the location.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] No new crate; no new JavaScript.
- [ ] All text escaped through `views::html::escape`.

## Out of scope

- Comparison, category, weekday, and detail tables (B-14).
- Trend and download link (B-17).
- CSS rules (B-18).
