# B-10 — Service test suite and fixtures

| Field | Value |
| :-- | :-- |
| Estimate | 25 min |
| Wave | 2–3 |
| Depends on | B-02, B-04–B-09 |
| Blocks | B-20 (UAT), B-21 |
| Lane | D2 |
| Owner | Mid developer |
| Primary files | `src/services/report_service.rs` (`#[cfg(test)] mod tests`), `src/services/report_period.rs` |
| Requirements | NFR-005, SC-001, SC-002, SC-003, SC-007, SC-009–SC-011 |
| Architect reference | §7.11, §4, §8 |

## Context

B-04–B-09 each add focused tests. This task closes the gaps: a shared fixture builder, the Section 8 edge cases, and end-to-end service assertions on realistic seeded data. It is the gate before UAT.

## Scope — follow the architect's design exactly

1. Add a fixture helper in the test module:

   ```rust
   fn todo(date: &str, done: bool, category: &str) -> Todo
   ```

   Build dates with `Todo::new`, so weekday and validation follow production rules.
2. Add a `fn seeded_week() -> Vec<Todo>` covering: mixed done/pending, one empty category, one real `"Uncategorized"` category, one future day, one 100% day, one empty day.
3. Cover every Section 4 formula and the Section 8 list:
   - aggregate rate and pending; planned ahead; active/perfect/without-records;
   - category merge, ordering, deletion history;
   - weekday grouping and Monday-first order;
   - trend granularity for all four periods, quarter clipping, future buckets;
   - both baselines, cap and disclosure, year-mode single baseline, no-data baseline;
   - streak: today perfect, today pending, empty yesterday, past period, cross-window streak, future-only;
   - empty elapsed period (`rate = Some(0)`, `NoTodos`) and future-only period (`rate = None`, `FutureOnly`); invalid reference fallback is controller-level (B-11).
4. Add at least one test per acceptance scenario in Sections 2 and 4 that is not already covered by B-04–B-09.
5. Keep tests deterministic: fixed `today`, no `Local::now()`, no Redis.

## Acceptance criteria

- [ ] `cargo test` runs the whole service suite without Redis.
- [ ] Every Section 4 row has at least one assertion.
- [ ] Every Section 8 edge case has a test or an explicit note why it is controller/UI-level.
- [ ] Fixtures are readable and reused, not duplicated per test.
- [ ] No test depends on execution order or the machine's date.

## Tests to add

The gap list above, plus:
- week crossing a month and a year;
- quarter whose first week starts in the previous month;
- year with a leap day;
- comparison on a partially elapsed month;
- 0% and 100% periods;
- one TODO with an empty category and one named `"uncategorized"`;
- a TODO with a stored date that disagrees with its key (service trusts the stored date).

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] No new crate; no test-only crate.
- [ ] `cargo test` output lists the service tests by rule.

## Out of scope

- Handler tests (B-11, B-12).
- SVG tests (B-16).
- UAT (B-20).
