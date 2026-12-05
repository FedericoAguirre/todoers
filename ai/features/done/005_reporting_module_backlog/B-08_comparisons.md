# B-08 — Comparison with both baselines

| Field | Value |
| :-- | :-- |
| Estimate | 20 min |
| Wave | 2 |
| Depends on | B-04, B-05 |
| Blocks | B-10, B-14 |
| Lane | D2 |
| Owner | Mid developer |
| Primary files | `src/services/report_service.rs` |
| Requirements | FR-022–FR-025; D-15–D-18 |
| Architect reference | §4.3, §7.5 |

## Context

Two baselines are compared with the selected period: the previous equivalent period and the same period last year. §7.5 puts both baseline windows on the `report_period::resolve` result, already capped and leap-day-shifted, so the service only counts them and computes deltas. Year mode collapses them into one.

## Scope — follow the architect's design exactly

1. Compute `selected_elapsed = report_period::elapsed_days(&resolved.window)`; use `resolved.previous_equivalent` and `resolved.same_period_last_year` from B-04. Do not recompute any date here.
2. If `resolved.window.elapsed_end.is_none()` (future-only), return `comparisons = vec![]`; the resolver's baseline fields are also `None` in that case.
3. Otherwise destructure the two `Some` baseline windows and build:
   - `ComparisonKind::PreviousEquivalent` with `resolved.previous_equivalent`;
   - `ComparisonKind::SamePeriodLastYear` with `resolved.same_period_last_year`.
4. **Year mode**: emit one comparison only, `ComparisonKind::PreviousYear`; its window is the previous year (`prev`, identical to the other tuple) and its label in the view is "Previous year".
5. For each baseline window, count TODOs whose stored date is inside it (baselines are entirely past):
   - `planned`, `completed`, `rate = rate_of(completed, planned)`;
   - `delta_points = selected_rate - baseline_rate` as `i16` only when **both** rates exist; otherwise `None` (baseline planned 0 → "no data").
6. `equal_length = baseline_days == selected_elapsed`. When false (baseline shorter), append one `Notice::BaselineLengthDiffers { kind, selected_days, baseline_days }`; the view discloses both actual windows.
7. Never invent a 0% delta for an empty baseline.

## Acceptance criteria

- [ ] Both comparisons appear for week/month/quarter; year mode shows exactly one.
- [ ] A baseline longer than the selected elapsed length is truncated to `selected_elapsed` days.
- [ ] A shorter baseline is used in full, never borrowing days from the selected period, and produces the disclosure notice.
- [ ] A baseline with 0 planned TODOs shows `rate: None`, `delta_points: None`.
- [ ] Deltas use the same rounding as the displayed rates.
- [ ] Future-only periods produce no comparisons.
- [ ] No date arithmetic is duplicated outside `report_period`.

## Tests to add

- Mid-week report: both baselines truncated to the same elapsed length.
- March 1–31 vs February: baseline capped at 28 days and the notice emitted.
- Year mode: one `PreviousYear` comparison.
- Empty baseline: no data, no delta.
- Feb 29 reference: baseline starts Feb 28 of the non-leap year.
- Future-only period: empty comparisons.
- Equal planned counts with different completion: delta sign and magnitude.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] No new crate.
- [ ] The service returns data only; the view writes the "no data" and disclosure text.

## Out of scope

- Comparison markup (B-14).
- Different baseline definitions (fixed by D-15/D-17).
