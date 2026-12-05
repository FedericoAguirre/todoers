# B-03 — Report domain model

| Field | Value |
| :-- | :-- |
| Estimate | 20 min |
| Wave | 1 |
| Depends on | — |
| Blocks | B-04–B-10, B-13–B-17 |
| Lane | D2 |
| Owner | Mid developer |
| Primary files | `src/models/report.rs` (new), `src/models/mod.rs` |
| Requirements | NFR-005; D-11, D-30 |
| Architect reference | §7.2 (model row), §7.5, §7.6 |

## Context

One set of plain data types is shared by the pure service, the HTML views, and the SVG renderer. The architect requires the model to carry data only: no I/O, no HTML, no date formatting, and **no metric logic** (rounding and grouping live in the service).

The `Window` field is named `elapsed_end` exactly as pinned in §7.5. The overall rate is `Option<u8>` to keep two states distinct: **`None` only for a future-only period** (no elapsed window; US-1 acceptance 9 and §1.4 say no rate is shown), and **`Some(0)` when the elapsed window exists but no TODO was recorded** (§4.4 "0 when planned is 0", D-11 zeros). `Option<u8>` is also used for a baseline with zero planned (FR-025) and a trend bucket with zero planned (§7.7 stub).

## Scope — follow the architect's design exactly

Create `src/models/report.rs` with `chrono::NaiveDate` fields and no methods except derives:

```rust
pub enum Period { Week, Month, Quarter, Year }
pub enum ComparisonKind { PreviousEquivalent, SamePeriodLastYear, PreviousYear }
pub enum Notice {
    TodayInProgress,
    InvalidDate,          // §7.6: invalid ?date= falls back to today with a notice
    NoTodos,
    PlannedAheadOnly,
    FutureOnly,
    UncategorizedMerged,
    BaselineLengthDiffers { kind: ComparisonKind, selected_days: u32, baseline_days: u32 },
}
pub struct Window { pub start: NaiveDate, pub end: NaiveDate, pub elapsed_end: Option<NaiveDate> }
pub struct Totals { pub planned: u32, pub completed: u32, pub pending: u32, pub planned_ahead: u32 }
pub struct DayStats { pub elapsed_days: u32, pub active_days: u32, pub perfect_days: u32, pub without_records: u32 }
pub struct GroupRow { pub label: String, pub planned: u32, pub completed: u32, pub rate: u8 }
pub struct WeekdayRow { pub weekday: u8, pub label: String, pub planned: u32, pub completed: u32, pub rate: u8 }
pub struct Bucket {
    pub start: NaiveDate, pub end: NaiveDate,
    pub planned: u32, pub completed: u32, pub planned_ahead: u32,
    pub rate: Option<u8>, pub is_future: bool,
}
pub struct Comparison {
    pub kind: ComparisonKind,
    pub start: NaiveDate, pub end: NaiveDate,
    pub planned: u32, pub completed: u32,
    pub rate: Option<u8>, pub delta_points: Option<i16>,
    pub equal_length: bool,
}
pub struct Report {
    pub period: Period,
    pub reference: NaiveDate,
    pub today: NaiveDate,
    pub window: Window,
    pub totals: Totals,
    pub rate: Option<u8>,
    pub days: DayStats,
    pub streak: Option<u32>,
    pub categories: Vec<GroupRow>,
    pub weekdays: Vec<WeekdayRow>,
    pub trend: Vec<Bucket>,
    pub comparisons: Vec<Comparison>,
    pub notices: Vec<Notice>,
}
```

- `Window.elapsed_end` is `None` for a future-only period; otherwise it is `min(end, today)` and the elapsed window is the inclusive `start..=elapsed_end`.
- `Bucket` carries no `label`: the view formats labels and the download caption from the dates and period.
- `Report.rate` is `None` **only** for a future-only period (`elapsed_end.is_none()`); an elapsed window with zero planned TODOs is `Some(0)` (§4.4, D-11). The empty state is carried by `Notice::NoTodos`; the future state by `Notice::FutureOnly`.
- `Comparison.rate` and `Bucket.rate` are `None` only when that window/bucket has zero planned TODOs. Group and weekday rows are emitted only for groups with at least one elapsed TODO, so their rate is a plain `u8`.
- `streak: None` only for a future-only period (§4.5); `Some(0)` is a real zero streak.
- Derive `Debug`, `Clone`, `PartialEq`, and `Eq` where the field types allow it.

Register `pub mod report;` in `src/models/mod.rs`.

## Acceptance criteria

- [ ] Every type above exists with the exact field names and no metric methods.
- [ ] No `format!`, no `String` date formatting, no Redis or Axum imports in the model.
- [ ] `Report.rate` is `Option<u8>` with `None` only for future-only and `Some(0)` for an empty elapsed window; `Window` exposes `elapsed_end`, and only `Report`/`Comparison`/`Bucket` rates are optional.
- [ ] `Report` compiles as a value type usable by the service, views, and tests.
- [ ] `cargo test` still passes; no behavior change to existing models.

## Tests to add

- A construction test that builds a minimal `Report` (empty elapsed period, `rate: Some(0)`, `elapsed_end: Some(start)`) to lock the shape.
- A test that a future-only `Window { elapsed_end: None }` pairs with `Report.rate: None`.
- `#[derive]` coverage is implicit; no logic tests belong here.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] No new crate.

## Out of scope

- Period arithmetic (B-04).
- Any computation, rounding, or formatting (B-05 onward).
- Serialization.
