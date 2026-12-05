# B-04 — Period resolver and baseline windows

| Field | Value |
| :-- | :-- |
| Estimate | 40 min |
| Wave | 1–2 |
| Depends on | B-03 |
| Blocks | B-05, B-07, B-08, B-11, B-13, B-15 |
| Lane | D2 |
| Owner | Mid developer |
| Primary files | `src/services/report_period.rs` (new), `src/services/mod.rs` |
| Requirements | FR-003–FR-010, FR-019, FR-020, FR-022, FR-024; D-04, D-06, D-16, D-17, D-30 |
| Architect reference | §7.2 (`report_period` row), §7.5, §4.1, §4.3 |

## Context

§7.5 fixes the shape: `resolve(period, reference, today)` returns the `Window { start, end, elapsed_end }` **and the two baseline windows**, including the `min(L, baseline length)` cap and the Feb 29 shift. Every boundary must be computed in exactly one place so the header, the trend, the detail table, and both baselines cannot disagree. The module is pure: no I/O and no clock reads; `today` is injected by the service (D-30).

## Scope — follow the architect's design exactly

Create `src/services/report_period.rs` with:

```rust
pub struct Resolved {
    pub window: Window,                                  // start, end, elapsed_end
    pub previous_equivalent: Option<(NaiveDate, NaiveDate)>,   // inclusive; None when future-only
    pub same_period_last_year: Option<(NaiveDate, NaiveDate)>, // inclusive; None when future-only
}

impl Period {
    pub fn parse(value: Option<&str>) -> Period; // week|month|quarter|year, anything else => Week
    pub fn as_str(&self) -> &'static str;        // "week" | "month" | "quarter" | "year"
}

pub fn resolve(period: Period, reference: NaiveDate, today: NaiveDate) -> Resolved;
pub fn elapsed_days(window: &Window) -> u32;    // inclusive, 0 when window.elapsed_end is None
pub fn bucket_boundaries(period: Period, window: &Window) -> Vec<(NaiveDate, NaiveDate)>;

// Private helpers, tested through `resolve`:
fn previous_equivalent(period: Period, reference: NaiveDate, elapsed: u32) -> (NaiveDate, NaiveDate);
fn same_period_last_year(period: Period, reference: NaiveDate, elapsed: u32) -> (NaiveDate, NaiveDate);
```

### Fixed rules

- **Week**: Monday–Sunday containing `reference`, may cross month/year. `Window.elapsed_end = Some(min(end, today))` when `start <= today`, else `None`.
- **Month**: first–last day of `reference`'s month.
- **Quarter**: Q1 Jan 1–Mar 31, Q2 Apr 1–Jun 30, Q3 Jul 1–Sep 30, Q4 Oct 1–Dec 31.
- **Year**: Jan 1–Dec 31 of `reference`'s year.
- **Baselines**: start at the previous period's first day, take `min(elapsed, baseline length)` inclusive days, never spill past the baseline's own end. When `elapsed == 0`, both baseline fields are `None`; the service emits no comparisons.
- **Same period last year**: shift `reference` back one calendar year with `with_year` and a Feb 29 → Feb 28 clamp, then resolve the same mode and cap at `elapsed` days. Do not implement it as an ISO week-number lookup.
- **Year mode**: previous year and same period last year resolve to the same tuple; the service still emits a single `ComparisonKind::PreviousYear` (D-16).
- **Bucket boundaries**:
  - week/month → one bucket per calendar day;
  - quarter → Monday-based weeks, first and last clipped to the quarter;
  - year → one bucket per calendar month.

`elapsed = 0` means a future-only period; every resolver must return empty/`None` values rather than panicking.

## Acceptance criteria

- [ ] `resolve` returns the full window plus both baseline windows (`Option`), and all date math lives here; future-only yields `None` baselines.
- [ ] Week starts Monday and ends Sunday; a week may span two months or two years.
- [ ] Quarter boundaries are fixed calendar quarters.
- [ ] A baseline shorter than `elapsed` is returned in full and never borrows days from the selected period.
- [ ] Feb 29 in a leap year maps to Feb 28 in a non-leap baseline without a panic.
- [ ] Future-only periods produce `Window.elapsed_end = None` and `elapsed_days == 0`.
- [ ] Year mode returns the same tuple for both baselines.

## Tests to add

- Week: Mon 2026-11-30 → Sun 2026-12-06; week crossing a month; week crossing a year; Sunday and Monday reference dates.
- Month: November 2026; February 2028 (29 days); February 2027 (28 days).
- Quarter: all four quarters; reference on the first and last day.
- Year: 2026; leap year 2028.
- Leap: reference 2028-02-29 → same-period-last-year start 2027-02-28; no panic.
- Baselines: full prior week; March 1–31 vs a 28-day February cap; year mode coincidence.
- Future-only: reference 2027-01-15 with today 2026-12-03 → `elapsed_end == None`, both baseline fields `None`.
- Bucket boundaries: 7 day buckets; 31 day buckets; quarter weeks clipped at both ends; 12 month buckets.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] No new crate; `chrono` only.
- [ ] No `unwrap()` on date construction that can fail.

## Out of scope

- Counting TODOs (B-05).
- Formatting labels such as "30 Nov – 6 Dec" (views).
- The comparison table and deltas (B-08).
