# B-17 — Trend section, data table, and download link

| Field | Value |
| :-- | :-- |
| Estimate | 20 min |
| Wave | 2 |
| Depends on | B-13, B-15 |
| Blocks | B-18, B-19, B-20 |
| Lane | D4 |
| Owner | Mid developer |
| Primary files | `src/views/report_view.rs` |
| Requirements | FR-019, FR-033, FR-034, FR-047; D-31 |
| Architect reference | §7.7 (trend + download, text equivalent), §7.8 |

## Context

The chart is decorative once the data table exists. The download is a real link, not a button, and its accessible name states the period and range.

## Scope — follow the architect's design exactly

1. Add `fn render_trend(report: &Report) -> String` and call it from `render_body` between the category table and the weekday table (§7.7 order).
2. Section content:
   - `<h2>Trend</h2>`;
   - inline chart from `report_chart_view::render(report, Mode::Inline)` inside a `.report-chart` wrapper;
   - a download link:

     ```html
     <a href="/reports/trend.svg?period={period}&date={reference}" download>
       Download trend chart as SVG, {period label}, {range}
     </a>
     ```

     Use `Period::as_str()` and `%Y-%m-%d` for the query. The visible text and accessible name must include the period and range; no `onclick`.
   - a `<details id="trend-data">` "Trend data" containing a `<table>` with caption, scoped columns (period, planned, completed, rate), and one row per `report.trend` bucket. This is the chart's text equivalent (FR-033) and the target of the inline SVG's `aria-describedby`.
3. Format bucket labels from `start`/`end` and `report.period`:
   - week/month → `"Mon 1 Dec"`;
   - quarter → `"Week of 30 Nov"`;
   - year → `"December 2026"`.
   Escape all text.
4. When the trend is empty (future-only period), render the empty message and keep the download link working (it renders the empty SVG).
5. No JavaScript, no `<canvas>`, no chart library.

## Acceptance criteria

- [ ] The trend section sits in the documented order and contains the inline SVG.
- [ ] The download link has `download`, the correct `href`, and an accessible name with the period and range.
- [ ] The `<details>` table has one row per bucket and scoped headers.
- [ ] The chart is not the only source of the trend data.
- [ ] The link works without JavaScript.
- [ ] Future buckets are labeled as planned ahead in the table.

## Tests to add

- Link `href` for week/quarter/year, including the reference date.
- `<details>` and table row count equal the bucket count.
- Caption and `scope` attributes.
- Empty period still renders the section and link.
- Accessible name contains the period label and range.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] No new crate; no JS.
- [ ] Manual check that the downloaded file equals the inline chart plus the caption.

## Out of scope

- Renderer geometry (B-15) and endpoint headers (B-12).
- The separate detail table (B-14).
