# B-06 — Category breakdown and weekday pattern

| Field | Value |
| :-- | :-- |
| Estimate | 15 min |
| Wave | 2 |
| Depends on | B-05 |
| Blocks | B-10, B-14 |
| Lane | D2 |
| Owner | Mid developer |
| Primary files | `src/services/report_service.rs` |
| Requirements | FR-018, FR-021, FR-046; D-07, D-25 |
| Architect reference | §4.4, §4.6, §7.5 |

## Context

Both groupings are simple maps over the **elapsed** window. The category comes from the stored TODO, never from `category:list`; the weekday is Monday-based and ordered 1–7.

## Scope — follow the architect's design exactly

Add private helpers and wire them into `build`:

1. **Categories**
   - Group elapsed TODOs by `todo.category.trim()`.
   - Empty, missing, or whitespace-only category → label `"Uncategorized"`.
   - A real category whose trimmed name is case-insensitively `"uncategorized"` merges into the same bucket and adds `Notice::UncategorizedMerged` once.
   - Each `GroupRow` stores planned, completed, and `rate_of(completed, planned).unwrap_or(0)` (the group always has `planned > 0`).
   - Omit categories with no elapsed TODOs (the catalog is irrelevant).
   - Order: planned descending, then label ascending; on a planned tie `"Uncategorized"` comes last.
2. **Weekdays**
   - Group elapsed TODOs by the TODO's Monday-based weekday. Prefer `todo.weekday` when it is 1–7; otherwise derive it from the parsed `date` (the stored `date` is authoritative and clones recompute `weekday`).
   - Emit `WeekdayRow { weekday, label, planned, completed, rate }` for weekdays with at least one elapsed TODO, ordered Monday→Sunday.
   - Labels are `"Monday"` … `"Sunday"`; the view may abbreviate for narrow screens.

## Acceptance criteria

- [ ] Category rates use the same rounding helper as the summary and are whole percents (`u8`).
- [ ] An empty category becomes `"Uncategorized"` with the accessible footnote flag.
- [ ] A real `"uncategorized"` category (any case, surrounding spaces) merges and sets the notice once.
- [ ] A category present only in the catalog but unused in the period is omitted.
- [ ] A category removed from the catalog but stored on an old TODO still appears with its stored name.
- [ ] Ties are stable and `"Uncategorized"` sorts last on a tie.
- [ ] Weekdays appear Monday→Sunday, only when they have elapsed TODOs.

## Tests to add

- Three categories with mixed done/pending and one empty category.
- Real `"Uncategorized"` merge (mixed case) and notice.
- Ordering: equal planned counts sorted by name, Uncategorized last on a tie.
- Deleted-catalog category still reported.
- Weekday grouping across a week, including a Saturday/Sunday TODO.
- Stored `weekday = 0` falls back to the parsed date.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] No new crate.
- [ ] No view or HTML code in the service.

## Out of scope

- Rendering the tables (B-14).
- Changing the category catalog or its write path.
