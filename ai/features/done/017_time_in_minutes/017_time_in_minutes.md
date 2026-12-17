# Feature 017: Time in Minutes per TODO

**Feature:** 017 · **Branch:** `017_time_in_minutes` (spec) · **Total estimated development time: 420 minutes** across three tasks, none over 240 minutes.

## User Story (refined)

As a todoers user, I want a small numeric field right after each TODO's checkbox where I can enter how many minutes I dedicated to that task, so my day record shows not only what got done but how much time it actually took.

## Product Decisions (binding for all three tasks)

1. **The field is `time_minutes`**, an integer number of minutes stored on the TODO hash, default `0`. It means *time dedicated to doing the task*, self-reported by the user. It is not an estimate and not a timer.
2. **Every existing TODO ends up with `time_minutes = 0` stored in its hash** — not merely defaulted on read. A one-time backfill at startup writes the field where missing, guarded by a marker key, following the same pattern as the CDC baseline (018-04). Reads also tolerate a missing field as `0`, so nothing breaks before the backfill runs.
3. **Clone and import always start at 0.** A cloned TODO is a new occurrence of the task, not a copy of the time spent; an imported TODO likewise starts fresh, even if the source file carries a minutes column. Consequence, accepted explicitly: an export → import round-trip does not preserve minutes. Export still includes the column (decision 6) for analysis outside the app.
4. **Editable at any time, not only when done.** The user may log partial time before completing the task, and may correct it afterwards. Gating the field on `is_done` was considered and rejected: it adds friction exactly when the user is recording reality, and partial logging is legitimate.
5. **Input rules.** Integer minutes, `0` to `10080` (one week, a sanity cap against typos, not a product limit on effort). Empty input means `0` (clearing the field zeroes it). Non-numeric, negative, fractional, or over-cap input is rejected server-side, the previous value is kept, and the user sees the app's standard error notice. The client uses a native number input; the server is the authority.
6. **Export includes `time_minutes`** as a new last CSV column (`key,date,weekday,priority,description,category,is_done,time_minutes`). Import accepts files with or without the column and ignores its values (decision 3).
7. **Placement and form.** The input sits immediately after the done checkbox in each TODO row, always visible (not hover-revealed), compact, with a visible `min` unit label. Native HTML first per AGENTS.md: `<input type="number" min="0" max="10080" step="1" inputmode="numeric">` with an accessible label naming the task. Autosave on change via HTMX, following the existing description/category edit pattern (`PATCH /todos/{date}/{priority}/minutes`), returning the updated row fragment and the progress gadget out-of-band, exactly like the done toggle.
8. **Out of scope:** summing minutes in the gadget or reports, estimated-vs-actual comparisons, timers/stopwatches, and hours:minutes formatting. The raw minutes are captured now; presentation and aggregation are future features. (Feature 018's CDC history will additionally timestamp *when* minutes change, enabling later analysis without revisiting this feature.)

## Architectural Notes (feature level)

- The field follows the existing tolerant-parsing style in `src/models/todo.rs`: missing or malformed `time_minutes` parses as `0`. No hash migration is required for correctness; the backfill in 017-01 exists because the product decision says the stored field must be `0`, and because explicit data beats implicit defaults for future consumers (CDC events, exports).
- Interaction with feature 018 (CDC, stable identity + `version=1`): whichever lands first, no version bump is needed for this field. Missing `time_minutes` and stored `0` are semantically identical, so adding the field is backward- and forward-compatible within schema v1. If 018's event schema is already live, `time_minutes` joins the event after-state as an additional flat field and changing it classifies as `updated`; event consumers must tolerate the field's absence in older events.
- The minutes handler follows the 015-02 single-read edit-handler pattern: one day load, no redundant round trips, gadget returned out-of-band.
- New Redis key: `todo:time_minutes:backfill` (marker string). It does not collide with existing scans (`todo:*:priority:*`).

## Tasks

| Task | Title | Estimate |
|---|---|---|
| 017-01 | Model, persistence, clone/import zeroing, and backfill | 150 min |
| 017-02 | Minutes input in the TODO row with HTMX autosave | 180 min |
| 017-03 | Export column, import tolerance, and verification | 90 min |
| | **Total** | **420 min** |

Tasks are implemented in order; each is its own branch and pull request, and each logs its row in `timing.csv` per AGENTS.md §9.
