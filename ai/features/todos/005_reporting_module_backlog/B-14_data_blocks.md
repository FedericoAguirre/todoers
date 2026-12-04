# B-14 — Comparison, category, weekday, and detail blocks

| Field | Value |
| :-- | :-- |
| Estimate | 30 min |
| Wave | 2 |
| Depends on | B-13, B-06, B-07, B-08 |
| Blocks | B-18, B-19, B-20 |
| Lane | D4 |
| Owner | Mid developer |
| Primary files | `src/views/report_view.rs` |
| Requirements | FR-016–FR-018, FR-021–FR-025, FR-031, FR-033–FR-035; D-17, D-25 |
| Architect reference | §7.7 (page structure), §4.3, §4.6 |

## Context

Add the data blocks below the summary. Every table must have a caption and scoped headers; every visual meaning must also exist as text. The detail table uses the same granularity as the trend (FR-031); the trend's own text-equivalent table is added by B-17. The streak is **not** a separate block: §7.7 places it inside the summary card, which B-13 already renders.

## Scope — follow the architect's design exactly

Add functions called from `render_body` in the §7.7 order:

1. **Comparison block** (`render_comparisons`)
   - One card/row per `Comparison`: label ("Previous equivalent period", "Same period last year", "Previous year"), the **actual** window dates, planned, completed, rate, and delta.
   - Delta: `+12 pts` / `−5 pts` with an accessible full-text equivalent ("12 percentage points higher"); `None` → "No data".
   - When `equal_length == false`, state both lengths explicitly; never present a mismatched delta as equal-length.
   - Year mode has one comparison; no duplicated row.
2. **Category table** (`render_categories`)
   - Caption "Completion by category", scoped columns, row headers for the category name.
   - Empty label already comes from the service as `"Uncategorized"`.
   - When `UncategorizedMerged` is present, add a footnote: the Uncategorized bucket also includes a real category with that name.
3. **Weekday table** (`render_weekdays`)
   - Caption "Completion by weekday", Monday→Sunday rows only for the rows the service returns.
4. **Detail table** (`render_detail`)
   - Caption "Detail by {day|week|month}", columns: period, planned, completed, rate; rows in service order (chronological).
   - Every cell carries a `data-label` so the 640 px stacked layout stays readable.
5. All numbers are formatted from the data; no recomputation, no rounding, no date math in the view (use the bucket start/end and `period` to choose a label format).
6. Escape every dynamic string.

## Acceptance criteria

- [ ] Tables have `<caption>`, `<th scope="col">`, and row headers where the row is a label.
- [ ] The comparison shows both actual windows and discloses unequal lengths.
- [ ] "No data" replaces any delta when a baseline has no records.
- [ ] Year mode renders exactly one baseline.
- [ ] The "Uncategorized" merge footnote appears only when the notice is present.
- [ ] Detail granularity matches the trend (day for week/month, week for quarter, month for year).
- [ ] No table relies on color; no horizontal scroll is required at 360 px (CSS in B-18).
- [ ] No separate streak markup is added; the summary card from B-13 owns it.

## Tests to add

- Comparison with two baselines, one with `None` rate, one capped (`equal_length = false`).
- Year mode single baseline.
- Category footnote on/off.
- Weekday rows Monday→Sunday.
- Detail row count equals trend bucket count and labels follow the period.
- Escaping: a category name with `<` renders escaped.
- No duplicate streak block in the rendered body (streak appears once, in the summary).

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] No new crate.
- [ ] No arithmetic in the view beyond label selection.

## Out of scope

- Trend SVG and download link (B-17).
- Summary, form, and streak (B-13).
- CSS layout (B-18).
