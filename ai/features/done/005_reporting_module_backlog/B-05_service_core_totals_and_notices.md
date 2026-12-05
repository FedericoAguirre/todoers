# B-05 — Service core: totals, rate, day statistics, notices

| Field | Value |
| :-- | :-- |
| Estimate | 35 min |
| Wave | 2 |
| Depends on | B-03, B-04 |
| Blocks | B-06–B-10, B-11 |
| Lane | D2 |
| Owner | Mid developer |
| Primary files | `src/services/report_service.rs` (new), `src/services/mod.rs` |
| Requirements | FR-005, FR-013–FR-017, FR-026, FR-028–FR-030; D-02, D-03, D-08, D-11, D-22 |
| Architect reference | §7.2, §7.5, §4.2, §4.4 |

## Context

This is the single pure entry point for the report. It must be callable from tests with fixed dates and from the controller with the repository result. No Redis, no clock, no HTML. §4.4/D-11 define the overall rate as **0 when an elapsed window has no TODOs** (zeros plus a neutral empty state); a future-only period has **no rate**, and only baselines and zero-planned trend buckets use "no data".

## Scope — follow the architect's design exactly

```rust
pub fn build(period: Period, reference: NaiveDate, today: NaiveDate, todos: &[Todo]) -> Report;
```

1. Resolve with `let resolved = report_period::resolve(period, reference, today);` and use `resolved.window`.
2. Parse each `Todo.date` with `NaiveDate::parse_from_str(_, "%Y-%m-%d")`; skip invalid stored dates. The stored `date` is authoritative, not the key.
3. Into the **elapsed** window (inclusive `start..=elapsed_end`): `planned` counts every recorded TODO, `completed` counts `is_done`, `pending = planned - completed`.
4. Into the **future** part of the window (`date > elapsed_end && date <= end`): `planned_ahead` only. Future TODOs never enter `planned`, `completed`, or the rate.
5. `rate` is `Option<u8>`: `None` only when `resolved.window.elapsed_end.is_none()` (future-only; US-1 acceptance 9); otherwise `Some(rate_of(completed, planned).unwrap_or(0))` so an empty elapsed window is `Some(0)` (§4.4, D-11). The shared helper is:

   ```rust
   fn rate_of(completed: u32, planned: u32) -> Option<u8> {
       if planned == 0 { return None; }
       Some(((completed * 100 + planned / 2) / planned) as u8)
   }
   ```

   This is nearest whole percent with halves rounded up (§4.4). B-06/B-08 reuse the helper directly, and B-07 wraps zero-planned buckets in `None`.
6. Build `DayStats` over the elapsed window:
   - `elapsed_days` = inclusive day count, 0 when future-only;
   - `active_days` = distinct elapsed dates with at least one recorded TODO;
   - `perfect_days` = active days where every TODO is done;
   - `without_records = elapsed_days - active_days`.
7. Notices:
   - `TodayInProgress` when `today` is inside the window and today has any pending TODO;
   - `NoTodos` when `planned == 0` and the elapsed window exists;
   - `PlannedAheadOnly` when `planned == 0 && planned_ahead > 0`;
   - `FutureOnly` when `window.elapsed_end.is_none()`.
8. Add a private `fn day_counts(todos: &[Todo]) -> BTreeMap<NaiveDate, (u32, u32)>` (planned, completed) over **all** todos. B-09 consumes it for the global streak; do not recompute later.
9. Return the remaining collections (`categories`, `weekdays`, `trend`, `comparisons`) empty and `streak: None` in this task; B-06–B-09 fill them in the same file. `Report` must always be structurally valid.
10. Signature stays synchronous and pure; the controller injects `today`.

## Acceptance criteria

- [ ] `build` performs no I/O, no `Local::now()`, and no formatting.
- [ ] Future TODOs appear only in `planned_ahead`, never in the rate.
- [ ] The rate is aggregate (completed ÷ planned), not an average of daily rates.
- [ ] Rounding is nearest whole percent with halves up (`1/2`, `1/3`, `2/3`, `1/8` covered).
- [ ] `Report.rate` is `Some(0)` when `planned == 0` in an elapsed window (§4.4, D-11) and `None` only for a future-only period (US-1 acceptance 9).
- [ ] Active, perfect, elapsed, and without-record counts follow §4.4 exactly.
- [ ] A future-only period yields rate `None`, zero day stats, and the `FutureOnly` notice.
- [ ] An empty elapsed window yields rate `Some(0)` and `NoTodos`, never a panic.

## Tests to add

- Aggregate rate: 3 planned / 2 done = 67, not the average of two daily rates.
- Future exclusion: a partially elapsed week with a future TODO counts it only as planned ahead.
- Today pending: counted as pending and adds `TodayInProgress`.
- Day stats: two active days, one perfect, one empty elapsed day.
- Empty elapsed period: `planned = 0`, `rate = Some(0)`, `NoTodos`.
- Future-only period: `elapsed_end = None`, `rate = None`, `FutureOnly`.
- Rounding: 0/1 = 0, 1/2 = 50, 1/3 = 33, 2/3 = 67, 1/8 = 13, 7/7 = 100.
- Invalid stored date is skipped without panic.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] No new crate.
- [ ] Every rule cites its §4 reference in a comment or test name.

## Out of scope

- Categories, weekdays, trend, comparisons, streak (next tasks).
- Views, routing, SVG.
