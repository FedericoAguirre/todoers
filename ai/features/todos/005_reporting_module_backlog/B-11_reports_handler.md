# B-11 — Reports page handler: route, validation, HTMX, 503

| Field | Value |
| :-- | :-- |
| Estimate | 35 min |
| Wave | 2 |
| Depends on | B-01, B-02, B-04, B-05 |
| Blocks | B-12, B-13, B-14, B-17, B-20 |
| Lane | D5 (after B-05) |
| Owner | Mid developer |
| Primary files | `src/controllers/report_controller.rs` (new), `src/controllers/mod.rs`, `src/main.rs` |
| Requirements | FR-001, FR-005, FR-010–FR-012, FR-048; D-33 |
| Architect reference | §7.6, §7.4 |

## Context

One handler serves the full page and the HTMX fragment; a second handler (B-12) serves the SVG. The controller is the only layer that calls the repository, and it must turn a backend failure into the documented 503 page instead of zeros.

## Scope — follow the architect's design exactly

1. `src/controllers/report_controller.rs`:

   ```rust
   pub async fn show(
       State(state): State<AppState>,
       RawQuery(query): RawQuery,
       headers: HeaderMap,
   ) -> Response;
   ```

2. Parse with the existing `super::parse_form(query.unwrap_or_default().as_bytes())` helper.
   - `period = Period::parse(params.get("period").map(String::as_str))` → unknown/missing = week.
   - `date`: parse `YYYY-MM-DD`; missing → `today`; invalid → `today` plus a notice.
   - `today = chrono::Local::now().date_naive()`.
   - Ignore all other query parameters (`start`, `end`, `preset`, `period=day`).
3. `match state.todos.list_all().await`:
   - `Err(_)` → 503 page from `report_view::render_unavailable(&current_location)`, status `503`, header `Retry-After: 5`; log nothing that leaks credentials.
   - `Ok(todos)` → `report_service::build(period, reference, today, &todos)`; on an invalid date push `Notice::InvalidDate`.
4. Choose the response:
   - `headers.contains_key("hx-request")` → `report_view::render_body(&report)` (the `<main id="report-body">` fragment);
   - otherwise → `report_view::render(&report, &todos_href)` with `Active::Reports`.
   - `todos_href` comes from `super::last_day(&headers)`: `/?date=…` or `/`.
5. Register `pub mod report_controller;` and the route:

   ```rust
   .route("/reports", get(controllers::report_controller::show))
   ```

   Do not add a POST route or any state-changing endpoint.
6. No Redis type, no command, and no HTML string in the controller beyond delegating to views.

## Acceptance criteria

- [ ] `GET /reports` returns 200 for a normal read and the full page without `hx-request`.
- [ ] With `hx-request`, the body is the `<main id="report-body">` fragment only.
- [ ] Missing/unknown period → week; missing date → today; invalid date → today + accessible notice.
- [ ] A repository failure returns **503**, `Retry-After: 5`, and the retry page; never zeros.
- [ ] `period=day` and custom `start`/`end` params are ignored, not rejected.
- [ ] The controller performs exactly one `list_all()` call per request.

## Tests to add

- Default request → 200, week selected, body contains the summary.
- `?period=month&date=2026-11-15` → month window.
- `?period=unknown` → week.
- `?date=not-a-date` → 200 with the invalid-date notice.
- `?period=day&start=…` → week, no error.
- `hx-request` → fragment marker, no `<html>`.
- Injected failing repository → 503, `Retry-After`, retry link.
- Response has no 5xx for any input case above except the failing store.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] No new crate.
- [ ] Handler tests call the function directly, following the existing `day_controller` test style.

## Out of scope

- The SVG endpoint (B-12).
- View markup (B-13, B-14, B-17).
- Any caching or background job.
