# B-07 — Trend bucket aggregation

| Field | Value |
| :-- | :-- |
| Estimate | 20 min |
| Wave | 2 |
| Depends on | B-04, B-05 |
| Blocks | B-10, B-14, B-17 |
| Lane | D2 |
| Owner | Mid developer |
| Primary files | `src/services/report_service.rs` |
| Requirements | FR-019, FR-020; D-21 |
| Architect reference | §4.6, §7.5, §7.7 |

## Context

The trend is one bucket per calendar day (week/month), per Monday-based week clipped to the quarter, or per calendar month (year). The period resolver supplies the boundaries; the service only counts.

## Scope — follow the architect's design exactly

1. Get boundaries from `report_period::bucket_boundaries(period, &window)`.
2. For each boundary `(start, end)` build `Bucket`:
   - `planned` / `completed` from elapsed TODOs whose date falls in the bucket;
   - `rate` from `rate_of(completed, planned)` (already `Option<u8>`: `None` when the bucket has zero planned);
   - `planned_ahead` from future TODOs in the bucket;
   - `is_future = start > today` (a bucket containing today is not future);
   - zero-planned buckets are kept with `rate: None`.
3. Keep strict chronological order.
4. Quarter: a clipped first/last week counts only dates inside the quarter; never include TODOs outside the quarter.
5. Week/month: all days of the window are present, including days with no records and days after today. Future days are `is_future = true`, `planned = 0`, `completed = 0`, `planned_ahead = count`.
6. Do not format labels; the view derives them from `start`/`end` and the period.

## Acceptance criteria

- [ ] Week → 7 buckets, month → 28–31, quarter → clipped Monday weeks, year → 12.
- [ ] Bucket rates use the summary rounding helper.
- [ ] Empty and future buckets are present and never cause a division error.
- [ ] Quarter buckets never count a TODO dated outside the quarter.
- [ ] Chronological order is guaranteed by construction.
- [ ] No label strings are produced in the service.

## Tests to add

- Week with a mix of done, pending, empty, and future days.
- Month crossing five weeks with zero-record days preserved.
- Quarter starting mid-week: first and last bucket clipped; TODO just outside the quarter excluded.
- Year with a zero-record month and a 100% month.
- A future-only period yields all buckets with `planned = 0` and `is_future = true`; the chart shows the planned-ahead markers, not failure bars.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] No new crate.
- [ ] Tests assert bucket counts and boundary inclusion, not formatted text.

## Out of scope

- SVG geometry (B-15).
- Labels, captions, and the data table (B-17).
