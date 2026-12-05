# B-20 — macOS UAT: acceptance checklist, accessibility, download

| Field | Value |
| :-- | :-- |
| Estimate | 20 min |
| Wave | 3 |
| Depends on | B-10, B-12, B-14, B-17, B-18, B-19 |
| Blocks | B-21 |
| Lane | D7 |
| Owner | Mid developer + reviewer |
| Primary files | none (verification); results recorded in the PR |
| Requirements | §7 acceptance checklists, SC-001–SC-013, §15 DoD |
| Architect reference | §7.11, §8 |

## Context

This is the human gate before the Pi. It runs against the development Redis (database 1) and the shipped UI, and it reconciles the screen with the raw hashes.

## Seed data (development only)

```bash
# Never run against the Pi's production database (db 0).
R="redis-cli -n 1"
$R DEL $(redis-cli -n 1 --scan --pattern 'todo:*') 2>/dev/null || true

h() { $R HSET "todo:$1:priority:$2" date "$3" todo "$4" priority "$2" is_done "$5" weekday "$6" category "$7"; }

# Previous week (2026-11-23..29), Monday-based weekdays
h 20261124 1 2026-11-24 "Write report" true 2 Work
h 20261124 2 2026-11-24 "Groceries" true 2 Personal
h 20261126 1 2026-11-26 "Repair bike" false 4 Home

# Selected week (2026-11-30..12-06); today is 2026-12-03 (weekday 4)
h 20261130 1 2026-11-30 "Plan sprint" true 1 Work
h 20261130 2 2026-11-30 "Inbox zero" true 1 Work
h 20261201 1 2026-12-01 "Gym" true 2 Personal
h 20261201 2 2026-12-01 "Read" false 2 Personal
h 20261202 1 2026-12-02 "Fix bug" true 3 ""
h 20261203 1 2026-12-03 "Review PR" true 4 Uncategorized
h 20261203 2 2026-12-03 "Write notes" false 4 Work
h 20261204 1 2026-12-04 "Future task" false 5 Work

# Same week last year (2025-12-01..07)
h 20251201 1 2025-12-01 "Old task" true 1 Work
h 20251202 1 2025-12-02 "Old pending" false 2 Personal
```

Expected week summary: planned 7, completed 5, pending 2, planned ahead 1, rate 71 % (`(5×100 + 7/2) / 7` = 71), active 4, perfect 2 (Nov 30, Dec 2), without records 0 in the elapsed window (Mon–Thu all active), streak 1. The streak walk starts at yesterday (Dec 2) because today is in progress; Dec 2 is perfect, Dec 1 has a pending TODO and breaks the run, so the result is 1. Verify the implementation's number against the §4.5 rule, not this comment.

## Checklist

1. `/reports` opens the current week, all seven days are present, today is labeled in progress, Dec 4 counts only as planned ahead.
2. Summary matches raw `redis-cli` counts under §4; rate is aggregate, not a daily average.
3. Switch week → month → quarter → year with the keyboard; URL/pushed state updates; with JS disabled the same form submits a full page.
4. Categories: empty category and a real `Uncategorized` merge into one bucket with a footnote.
5. Weekday table: Monday–Thursday only (no evaluated Friday).
6. Trend: 7 day bars; quarter shows clipped week buckets; year shows 12 months.
7. Comparisons: previous week and same week last year both render with actual windows; a March report against February discloses the length difference; year mode shows one baseline.
8. Streak: today pending → streak ends yesterday; mark all of today done and reload → streak includes today.
9. Empty period (a date with no records) → zeros, "no TODOs" message, no error. Future-only date → no rate, no comparison, no streak.
10. `?date=not-a-date` → today plus notice; `?period=day` → week; `?start=…&end=…` ignored.
11. 360 px viewport, keyboard-only, and a screen reader: no horizontal scroll, visible focus, every figure has text.
12. Download the SVG, open it in a browser and a text editor: caption, `<title>`, `<desc>`, bars; no TODO description anywhere.
13. Stop Redis (or point `REDIS_URL` at a closed port) and reload: 503 page with "Try again" and `Retry-After`; restart Redis and retry succeeds.
14. Record the result of every item and any deviation in the PR; a deviation becomes a failing test before a fix (AGENTS §6).

## Acceptance criteria

- [ ] All fourteen items pass or have a logged, agreed deviation.
- [ ] Every displayed number reconciles with the seeded hashes.
- [ ] No console error, no 5xx except the injected 503, no panic.
- [ ] The download opens standalone and is self-contained.
- [ ] Keyboard-only and 360 px checks are recorded.

## Definition of done

- [ ] Checklist copied into the PR with pass/fail per item.
- [ ] Any fix has a regression test.
- [ ] `cargo test` green after the UAT pass.

## Out of scope

- Production deployment (B-21).
- New features discovered during UAT (raise a spec change).
