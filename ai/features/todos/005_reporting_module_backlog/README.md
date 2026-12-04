# Reporting Module — Development Backlog

**Feature**: `ai/features/todos/005_reporting_module_specs_definition.md`
**Status**: Ready for sprint planning
**Total effort**: 575 minutes across 21 tasks
**Team**: up to 9 mid-level developers
**Planned elapsed**: ~230 minutes (3 h 50 m) with 7 implementation lanes
**Critical path**: service chain (195 min) → B-20 UAT (215) → B-21 Pi (230)

---

## 1. Purpose and ground rules

This folder turns the reporting specification into executable tasks. It follows the Architect's design in §7 **without modification**. The specification is the source of truth; this backlog only sequences it.

Rules that apply to every task:

1. **Follow §7 exactly.** File paths, signatures, constants, headers, and layering are fixed. If a task cannot be implemented as written, stop and raise a spec change — do not invent a local design.
2. **No new crate.** The stack remains Axum 0.8, Tokio, redis 0.32, chrono, and async-trait (§7.1).
3. **Strict MVC.** `Route → Controller → Service → Repository → Redis`. No Redis calls in controllers or views; no HTML in the service.
4. **Tests ship with the task.** Every task adds the tests named in its file. `cargo test` must pass without a live Redis.
5. **One task per PR**, branch `005-reporting/B-XX`, referencing the task file and the covered requirement IDs.
6. **No CSS regeneration.** `static/styles.css` is edited directly; `tailwind.css` only mirrors a new token (§7.9, README warning).
7. **No cache, no index, no `KEYS`, no `MULTI`.** One `SCAN` pass with `COUNT 500` and pipelined `HGETALL` in batches of 256.
8. **No data export.** The only download is the trend SVG image.

Every task is far below the 480-minute ceiling (the largest is 55 minutes), so no task needs further splitting.

---

## 2. Task index

| ID | Task | Min | Depends on | Lane | Primary files |
| :-- | :-- | --: | :-- | :-- | :-- |
| B-01 | Repository error type and `list_all` contract | 30 | — | D1 | `data/error.rs`, `data/traits.rs`, `data/memory_repository.rs` |
| B-02 | Redis `list_all`: SCAN, validation, dedupe, pipeline | 50 | B-01 | D1 | `data/redis_todo_repository.rs` |
| B-03 | Report domain model | 20 | — | D2 | `models/report.rs` |
| B-04 | Period resolver and baseline windows | 40 | B-03 | D2 | `services/report_period.rs` |
| B-05 | Service core: totals, rate, day stats, notices | 35 | B-03, B-04 | D2 | `services/report_service.rs` |
| B-06 | Category breakdown and weekday pattern | 15 | B-05 | D2 | `services/report_service.rs` |
| B-07 | Trend bucket aggregation | 20 | B-04, B-05 | D2 | `services/report_service.rs` |
| B-08 | Comparison with both baselines | 20 | B-04, B-05 | D2 | `services/report_service.rs` |
| B-09 | Global perfect-day streak | 20 | B-05 | D2 | `services/report_service.rs` |
| B-10 | Service test suite and fixtures | 25 | B-02, B-04–B-09 | D2 | `services/report_service.rs` |
| B-11 | Reports handler: route, validation, HTMX, 503 | 35 | B-01, B-02, B-04, B-05 | D5 | `controllers/report_controller.rs`, `main.rs` |
| B-12 | Trend SVG download endpoint | 10 | B-11, B-15 | D5 | `controllers/report_controller.rs`, `main.rs` |
| B-13 | Page shell, period form, summary, states | 50 | B-03, B-05 | D4 | `views/report_view.rs` |
| B-14 | Comparison, category, weekday, and detail blocks | 30 | B-13, B-06, B-07, B-08 | D4 | `views/report_view.rs` |
| B-15 | Trend SVG renderer | 55 | B-03, B-04 | D3 | `views/report_chart_view.rs` |
| B-16 | SVG renderer test matrix | 20 | B-15 | D3 | `views/report_chart_view.rs` |
| B-17 | Trend section, data table, download link | 20 | B-13, B-15 | D4 | `views/report_view.rs` |
| B-18 | Reports nav entry and stylesheet | 30 | B-03, B-13 | D6 | `views/nav_view.rs`, `static/styles.css`, `tailwind.css` |
| B-19 | Documentation reconciliation | 15 | B-11, B-12, B-17, B-18 | D5 | `README.md`, `AGENTS.md` |
| B-20 | macOS UAT: checklist, accessibility, download | 20 | B-10, B-12, B-14, B-17–B-19 | D7 | PR checklist |
| B-21 | Pi cross-compile and smoke test | 15 | B-20 | D7 | PR checklist, CI |

**Sum = 575 minutes.** Each row maps to its own file in this folder (`B-XX_*.md`).

---

## 3. Estimate roll-up against §14

| §14 line | Envelope | Backlog tasks | Sum |
| :-- | --: | :-- | --: |
| Repository whole-history read | 70 | B-01, B-02 | 80 |
| Reporting service and tests | 165 | B-03–B-10 | 195 |
| Controller, routes, 503 | 45 | B-11, B-12 | 45 |
| Reports view | 100 | B-13, B-14, B-17 | 100 |
| Trend SVG and export | 85 | B-15, B-16 | 75 |
| Empty/future/invalid states | 25 | absorbed into B-13 | 0 |
| Nav integration | 25 | B-18 | 30 |
| Docs, UAT, Pi | 60 | B-19, B-20, B-21 | 50 |
| **Total** | **575** | | **575** |

The envelope is unchanged. Task-level estimates redistribute a few minutes between lines (service +30, repository +10, nav +5, chart −10, docs −10; the 25-minute states line is absorbed by the page-shell task). No scope changed.

---

## 4. Dependency graph

```
B-01 ──> B-02
B-03 ──> B-04 ──> B-05
B-05 ──> B-06 ──> B-10
B-05 ──> B-07 ──> B-10
B-05 ──> B-08 ──> B-10
B-05 ──> B-09 ──> B-10
B-02 ──> B-10
B-04 ──> B-15 ──> B-16
B-03 ──> B-13
B-05 ──> B-13
B-13 ──> B-18
B-13 ──> B-14
B-06 ──> B-14
B-07 ──> B-14
B-08 ──> B-14
B-01, B-02, B-04, B-05 ──> B-11
B-11 ──> B-12
B-15 ──> B-12
B-13, B-15 ──> B-17
B-11, B-12, B-17, B-18 ──> B-19
B-10, B-12, B-14, B-17, B-18, B-19 ──> B-20 ──> B-21
```

Rules that make the graph safe:

- B-06, B-07, B-08, B-09, and B-10 touch the same file (`report_service.rs`), so they are one lane in that order.
- B-14 needs the service groupings (B-06, B-07, B-08) and the page shell (B-13); it does not render the streak, which B-13 puts in the summary card.
- B-14 and B-17 touch `report_view.rs`; they are sequential in lane D4, and both must merge before B-19.
- B-12 needs both the controller (B-11) and the renderer (B-15).
- B-18 touches `nav_view.rs` and the stylesheet, so it can run beside the view tasks.

---

## 5. Nine-developer plan

The binding constraint is **file serialization**, not headcount: the service and view files are single write lanes. The plan therefore uses seven implementation lanes and two floating reviewers/QA. Adding an eighth writer to the same file would cost more in merge conflicts than it saves.

| Lane | Developer | Sequence (cumulative minutes) | Finishes at |
| :-- | :-- | :-- | --: |
| D1 | 1 | B-01 (30) → B-02 (80) | 80 |
| D2 | 2 | B-03 (20) → B-04 (60) → B-05 (95) → B-06 (110) → B-07 (130) → B-08 (150) → B-09 (170) → B-10 (195) | 195 |
| D3 | 3 | B-15 (60–115) → B-16 (115–135) | 135 |
| D4 | 4 | B-13 (95–145) → B-17 (145–165) → B-14 (165–195) | 195 |
| D5 | 5 | B-11 (95–130) → B-12 (130–140) → B-19 (175–190) | 190 |
| D6 | 6 | B-18 (145–175) | 175 |
| D7 | 7 | B-20 (195–215) → B-21 (215–230) | 230 |
| D8 | 8 | Review gate G1 (data), G2 (dates); Section 8 edge-case design | — |
| D9 | 9 | Review gate G3 (service), G4 (HTTP), G5 (UI/a11y); adversarial fixtures; Pi toolchain prep | — |

Start times are "as soon as dependencies are merged", not wall-clock promises. D1 and D2 start at minute 0 (B-01 and B-03). B-15 starts at minute 60 (needs B-04), B-13/B-11 at 95 (both need B-05), B-18 at 145 (needs B-13), and B-19 at 175 (needs B-17 and B-18).

### Critical path

```
B-03 (20) → B-04 (60) → B-05 (95) → B-06 (110) → B-07 (130)
→ B-08 (150) → B-09 (170) → B-10 (195)
→ B-20 (215) → B-21 (230)
```

**230 minutes** end to end. The service chain consumes 195 of them; the view, HTTP, and nav lanes also finish by minute 195, so UAT is the next dependency after B-10/B-14. That is why more than seven writers do not shorten the plan.

### Gates

| Gate | Tasks | Exit criterion |
| :-- | :-- | :-- |
| G1 Data | B-01, B-02 | `list_all` returns every valid TODO, failures propagate, no Redis needed for tests |
| G2 Dates | B-03, B-04 | Week/month/quarter/year, leap day, baseline cap, bucket boundaries green |
| G3 Service | B-05–B-10 | Every §4 rule and §8 case covered by a test |
| G4 HTTP | B-11, B-12 | 200/fragment/503/headers correct; one read per request |
| G5 UI | B-13, B-14, B-15, B-16, B-17, B-18 | Keyboard, 360 px, download, nav active |
| G6 Release | B-19, B-20, B-21 | Docs reconciled, UAT signed off, Pi smoke + timing within 350 ms |

---

## 6. Traceability

| Spec area | Tasks |
| :-- | :-- |
| Story 1 — periods, default week, URL, HTMX | B-04, B-11, B-13 |
| Story 2 — category breakdown | B-06, B-14 |
| Story 3 — trend, weekday pattern, download | B-07, B-14, B-15, B-16, B-17 |
| Story 4 — comparison and streak | B-08, B-09, B-13, B-14 |
| Story 5 — trust, accessibility, failure states | B-10, B-11, B-12, B-18, B-19, B-20, B-21 |
| FR-001–FR-012 (periods, nav, URL, defaults) | B-04, B-11, B-13, B-18 |
| FR-013–FR-021 (metrics, categories, trend, weekdays) | B-05, B-06, B-07, B-14 |
| FR-022–FR-031 (comparison, streak, states, detail) | B-08, B-09, B-13, B-14 |
| FR-032–FR-038 (presentation, accessibility) | B-13, B-14, B-17, B-18 |
| FR-039–FR-046 (data rules, scan, buckets) | B-01, B-02, B-05–B-08 |
| FR-047–FR-048 (SVG download, 503) | B-11, B-12, B-15, B-16, B-17 |
| NFR-001–NFR-009 | B-02, B-03, B-10, B-16, B-18, B-19, B-21 |
| §15 Definition of Done | B-10, B-19, B-20, B-21 |

---

## 7. Definition of done for the feature

- [ ] All five stories' acceptance scenarios pass on macOS; the happy path passes on the Pi.
- [ ] 48 functional requirements and NFR-001–NFR-009 are covered by tests or the UAT checklist.
- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, release build green.
- [ ] `arm-unknown-linux-gnueabihf` cross-compilation succeeds.
- [ ] No new crate; no chart library; no client-side chart code.
- [ ] Single stylesheet, no inline styles, no per-page scripts, no CSS regeneration.
- [ ] One `SCAN` per request with `COUNT 500`; pipelined `HGETALL` in batches of 256; no `KEYS`, index, or cache.
- [ ] 503 page on a read failure; no zeros and no panic.
- [ ] SVG download works, is self-contained, and contains no TODO text.
- [ ] README and AGENTS.md match the shipped behavior.
- [ ] 360 px and keyboard-only checks recorded.
- [ ] Year report on the Pi within 350 ms, three samples recorded.

---

## 8. Working agreements

- **Task status** lives in the PR and the team board, not in these files; the estimates are fixed for planning.
- **A deviation is a spec change.** Stop the task, update §7 with the Architect, then resume.
- **Do not stack tasks in one PR.** Small, shippable, reviewable changes (AGENTS §5).
- **Do not touch another lane's file.** If a task needs a shared edit, coordinate through the gate owner.
- **Regression rule:** a bug found in UAT gets a failing test first, then the fix.
- **No seed against production.** B-20 runs on development database 1.

---

## 9. Backlog interaction timing

This backlog was produced by the Tech Lead and the Sr developer group after the Product Owner and Architect rounds.

- Feature: `005_reporting_module_backlog`
- Start: 2026-12-03 19:37:02
- End: 2026-12-03 19:49:54
- Elapsed: 12 m 52 s (estimate 60 min)
- Estimate: 60 minutes
- Spec misses: 0
- Model: DeepSeek V4.1 Flash Free
- Notes: backlog decomposition into 21 tasks, nine-developer plan, traceability, and documentation; no production code.
