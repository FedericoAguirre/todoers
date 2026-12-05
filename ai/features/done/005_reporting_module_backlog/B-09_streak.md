# B-09 — Global perfect-day streak

| Field | Value |
| :-- | :-- |
| Estimate | 20 min |
| Wave | 2 |
| Depends on | B-05 |
| Blocks | B-10, B-14 |
| Lane | D2 |
| Owner | Mid developer |
| Primary files | `src/services/report_service.rs` |
| Requirements | FR-026–FR-028; D-19, D-20 |
| Architect reference | §4.5, §7.5 |

## Context

The streak is a **global** metric, not a count of perfect days inside the period; it may start before the selected window. That is why the whole-history read exists. The only subtlety is today: an in-progress today does not break the streak.

## Scope — follow the architect's design exactly

1. If the window is future-only (`window.elapsed_end.is_none()`), return `streak: None`.
2. Choose the end date:
   - if `window.start <= today <= window.end` → `today`;
   - otherwise (period entirely in the past) → `window.end`.
3. **Today exemption**: when the end date is today and today is not perfect (no recorded TODOs, or at least one pending), move the end date back one day to yesterday. Today then neither extends nor breaks the streak.
4. Walk backwards one calendar day at a time using the `day_counts` map from B-05:
   - stop at the first date that is missing, has zero planned TODOs, or has `completed != planned`;
   - otherwise increment the count.
5. Return `Some(count)`; `Some(0)` when the first checked day already breaks it. Do not cap the length and do not clamp to the selected window.
6. The service returns only the number; the view owns the rule text and the "today in progress" explanation.

## Acceptance criteria

- [ ] Today 100% done → streak includes today.
- [ ] Today pending or empty → streak ends yesterday and today does not break it.
- [ ] Yesterday empty → current streak is 0 unless today is active and perfect.
- [ ] A past period → streak as of its last day, with no today exemption.
- [ ] The walk crosses the selected window boundary and keeps counting earlier perfect days.
- [ ] Future-only period → `None`.
- [ ] An empty or imperfect day always breaks the streak.

## Tests to add

- Three perfect days ending today (today perfect).
- Two perfect days + today pending → 2.
- Today pending + yesterday empty → 0.
- Past week with a mid-period gap → streak counted from the period's last day only.
- Streak starting before the selected week → count includes the earlier days.
- Month with a single empty day breaking a long run.
- Future-only month → `None`.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] No new crate.
- [ ] No second pass over `todos`: reuse the day map built in B-05.

## Out of scope

- Streak markup, labels, and rule text (B-14).
- Weekly/monthly streak variants (not in scope).
