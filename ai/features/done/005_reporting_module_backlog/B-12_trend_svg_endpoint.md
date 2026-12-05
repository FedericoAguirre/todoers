# B-12 — Trend SVG download endpoint

| Field | Value |
| :-- | :-- |
| Estimate | 10 min |
| Wave | 2–3 |
| Depends on | B-11, B-15 |
| Blocks | B-17, B-20 |
| Lane | D5 |
| Owner | Mid developer |
| Primary files | `src/controllers/report_controller.rs`, `src/main.rs` |
| Requirements | FR-047, NFR-009; D-31, D-32 |
| Architect reference | §7.6, §7.8 |

## Context

The download is the same SVG the page shows, with a summary caption and attachment headers. It is an image export only: no CSV, no PDF, no data dump, no public link.

## Scope — follow the architect's design exactly

1. Add:

   ```rust
   pub async fn trend_svg(
       State(state): State<AppState>,
       RawQuery(query): RawQuery,
   ) -> Response;
   ```

2. Reuse the **same** period/date validation as `show`; extract a private `fn parse_request(params) -> (Period, NaiveDate, bool)` used by both handlers so the two routes cannot diverge.
3. One `list_all()` per request; on `Err` return the same 503 page as `show` with `Retry-After: 5` (HTML, not a broken image).
4. Render with `report_chart_view::render(&report, Mode::Download)`. Import `Mode` from `report_chart_view`; do not add a second download renderer.
5. Headers, exactly:

   | Header | Value |
   | :-- | :-- |
   | `Content-Type` | `image/svg+xml; charset=utf-8` |
   | `Content-Disposition` | `attachment; filename="todoers-trend-{period}-{start}_{end}.svg"` |
   | `Cache-Control` | `no-store` |
   | `X-Content-Type-Options` | `nosniff` |
   | `Content-Security-Policy` | `default-src 'none'` |

   `{start}` and `{end}` are the resolved window dates formatted `%Y-%m-%d`; `{period}` is `week|month|quarter|year`. No user input reaches the filename.
6. Register `.route("/reports/trend.svg", get(controllers::report_controller::trend_svg))`.
7. No cache, no snapshot, no second read.

## Acceptance criteria

- [ ] `GET /reports/trend.svg?period=week` returns 200 with `image/svg+xml`.
- [ ] The filename matches `todoers-trend-{period}-{start}_{end}.svg` and contains no user text.
- [ ] `nosniff`, `no-store`, and `default-src 'none'` are present.
- [ ] An invalid period/date behaves like the page: week/today, no 5xx.
- [ ] A repository failure returns the 503 page.
- [ ] The response body is a complete `<svg>` document, not a fragment.

## Tests to add

- Content type, disposition, cache, nosniff, and CSP headers.
- Filename for week, month, quarter, year.
- Body starts with `<svg` and contains `<title>` and `<desc>`.
- Invalid date → today's filename / 200.
- Failing repository → 503 with `Retry-After: 5`.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] No new crate.
- [ ] No TODO description appears anywhere in the response.

## Out of scope

- Chart geometry and caption content (B-15).
- The page link (B-17).
- CSV/PDF or any data export.
