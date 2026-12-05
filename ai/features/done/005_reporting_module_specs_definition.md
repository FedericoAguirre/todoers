# Feature Specification: Reporting Module — Performance Feedback Over Time

**Feature ID**: 005

**Feature name**: `005_reporting_module_spec`

**Status**: PO-approved — ready for planning

**Created**: 2026-12-03

**Author role**: Senior Business Analyst

**Source request (verbatim)**

> As an App User, I want to have a reporting module, so I can get feedback on my performance through different time lapses.

**Scope of this document**: requirements definition only. No production code, routes, or schema changes are made by this specification. It is the input for the planning and implementation of feature 005.

---

## 0. Clarifications and Product Owner Decisions

### 0.1 Follow-up Interview (2026-12-03)

The App User answered a structured interview. These answers are binding and supersede any conflicting draft text below.

| Topic | Decision |
| :-- | :-- |
| Time lapses | **Week, month, quarter, year only.** No single-day report and no arbitrary custom range. |
| Quarter definition | **Calendar quarters**: Jan–Mar, Apr–Jun, Jul–Sep, Oct–Dec. |
| Future-dated TODOs | **Excluded from the completion rate**, reported separately as "planned ahead". |
| Headline rate formula | **Completed ÷ planned for the elapsed part of the period** (aggregate, not an average of daily rates). |
| Performance signals | **All of:** completion rate, active and perfect days, category balance, day-by-day trend, weekday pattern, streak and period comparison. |
| Today's pending TODOs | Counted as pending, with today **labeled "in progress"**. |
| Overdue work from earlier days | **Not surfaced.** The report stays date-scoped to the selected period. |
| First-release scope | **All user stories**, including comparison and streak. There is no later phase in this feature. |
| Trend visual | **Bars**, with a text/table equivalent. No heatmap. |
| CSV export | **Not included.** |
| Comparison baseline | **Both**: the previous equivalent period and the same period last year. |
| Streak rule | **An empty day breaks the streak**, except an in-progress today, which does not break it. |
| Default period | **Current week.** |

**Analyst interpretations that follow from the answers** (recorded as decisions, not as user statements):

- Comparison baselines are evaluated over the **same number of elapsed days** as the selected period where possible, capped at the baseline's own length; the actual windows are disclosed. See D-17.
- In year mode, "previous year" and "same period last year" are the same window, so the comparison is shown once with a combined label. See D-16.
- The streak is **contextual**: current streak when the selected period includes today, and streak as of the period's last day for a past period. See D-20.

**Timing**: this follow-up session is logged in `timing.csv` as `005_reporting_module_spec_followup`.

### 0.2 Product Owner Refinement (2026-12-03)

Acting as expert Product Owner, I reviewed the clarified specification for contradictions and blocking decisions. Six items were raised and resolved:

| Item | Resolution |
| :-- | :-- |
| Week boundary | The period is the full Monday–Sunday week; metrics are evaluated through today. Days after today are shown and count only as planned ahead. |
| Today's treatment | The completion rate includes today's pending TODOs; the streak exempts an in-progress today and runs through yesterday until today is fully done. |
| Comparison length | Baselines use the same elapsed length where possible; a shorter baseline is used in full, capped at its own end, and the actual windows are disclosed. |
| Streak scope | Global/contextual: current when the period includes today, as of the period's last day for a past period. Not period-scoped. |
| "Uncategorized" collision | A real category named "Uncategorized" merges into the synthetic bucket, with an accessible footnote. |
| Performance definition | Planned-date adherence is accepted for this release; completion timestamps remain out of scope. |

These resolutions are binding and are reflected in Sections 1.4, 2, 3, 4, 8, and 11. The name-collision open question is closed; two cosmetic questions remain in Section 12.

**Timing record (spec refinement only):**
- Feature: `005_reporting_module_spec_po_refinement`
- Start: 2026-12-03 14:23:31
- End: 2026-12-03 14:29:22
- Elapsed: 6 minutes (5m 51s)
- Model: DeepSeek V4.1 Flash Free
- Notes: Product Owner review of contradictions and blocking decisions; specification only, no code.

### 0.3 Product Owner Interaction — Sr Software Architect Refinement (2026-12-03)

Acting as Sr Software Architect, I reviewed the implementation consequences of the refined requirements and asked the Product Owner to decide nine implementation or contradiction points. Section 7 is the binding technical specification that resulted.

| Question | Decision |
| :-- | :-- |
| Range read | `SCAN` + pipelined `HGETALL`; no index and no schema change. |
| Read failure | A fallible read maps to an accessible 503 page with a retry link; never silent zeros. |
| Trend rendering | Server-rendered SVG, downloadable as a standalone image file. |
| Repository boundary | Extend the existing `TodoRepository` with one whole-history read. |
| HTMX period change | Same `/reports` handler; an `hx-request` returns the body fragment. |
| Caching | None; recompute per request. |
| Streak read | Whole-history scan, exact streak, no artificial cap. |
| SVG contents | Chart plus a summary caption and `<title>`/`<desc>` metadata. |
| Export non-goal | The non-goal becomes "no data export"; chart image download is in scope. |

These resolutions are reflected in Sections 1.4, 1.5, 3, 6, 7, 8, 9, 11, 13, and 15. `AGENTS.md` and `README.md` are updated in the same change so the chart-export rule and the new route are part of the project record.

**Timing record (technical specification only, no production code):**
- Feature: `005_reporting_module_spec_architect_refinement`
- Start: 2026-12-03 14:36:30
- End: 2026-12-03 14:54:26
- Elapsed: 18 minutes (17m 56s)
- Estimate: 25 minutes
- Model: DeepSeek V4.1 Flash Free
- Notes: Sr Software Architect review; implementation decisions, technical specification, and doc updates.

### 0.4 Backlog Interaction (2026-12-03)

The Tech Lead and the Sr developer group converted this specification into an executable backlog at `ai/features/todos/005_reporting_module_backlog/`. The backlog follows Section 7 without modification and covers all 48 functional requirements and NFR-001–NFR-009.

- **21 tasks**, each 10–55 minutes, all far below the 480-minute split threshold.
- **575 minutes total**, matching the Section 14 envelope with the same scope.
- **Coverage**: all 48 functional requirements (FR-001–FR-048) and NFR-001–NFR-009, mapped task-by-task in the backlog's traceability table.
- **Nine-developer plan**: seven implementation lanes plus two floating reviewers/QA. File serialization (the service and view files) is the binding constraint, not headcount.
- **Planned elapsed**: about 230 minutes. The critical path is the service chain (195 min) → macOS UAT (215) → Pi smoke (230).
- **Gates**: G1 data, G2 dates, G3 service, G4 HTTP, G5 UI, G6 release. Each gate has an explicit exit criterion.
- No production code was written for this entry; it is planning only.

**Timing record:**
- Feature: `005_reporting_module_backlog`
- Start: 2026-12-03 19:37:02
- End: 2026-12-03 19:49:54
- Elapsed: 12 m 52 s (estimate 60 min)
- Estimate: 60 minutes
- Spec misses: 0
- Model: DeepSeek V4.1 Flash Free
- Notes: backlog decomposition, nine-developer plan, traceability, and documentation; no production code.

---

## 1. Business Analyst Interaction — 7 W Framework

The 7 W framework is applied as **Who, What, When, Where, Why, Which, How**. Each W is answered below, and every answer that creates a binding rule is promoted into a decision (Section 11), a functional requirement (Section 3), or an explicit open question (Section 12).

### 1.1 Framework at a glance

| W | Guiding question | Refined answer (summary) |
| :-- | :-- | :-- |
| **Who** | Who uses the report, and who is excluded? | The single app owner ("App User"). No admin, no shared account, no multi-user comparison, no anonymous access. Keyboard-only and screen-reader users are first-class users. |
| **What** | What exactly is the module and what does it report? | A read-only **Reports** page summarizing completion performance for a week, month, quarter, or year: planned, completed, pending, completion rate, active/perfect days, category breakdown, trend, weekday pattern, streak, and comparison with two baselines. No editing, goals, or notifications. |
| **When** | When is it used and what time windows does it cover? | On demand. Four periods: **week** (Monday–Sunday), **month**, **quarter** (calendar), and **year** (calendar). Default: current week. Comparison uses the previous equivalent period and the same period last year. Reports always reflect stored data at request time. |
| **Where** | Where does it live? | Inside the existing server-rendered app, at `GET /reports`, reachable from the shared menu. Responsive down to 360 px, using the existing single stylesheet and accent tokens. |
| **Why** | Why does the user need it? What decision does it enable? | To close the feedback loop: see whether the week/month/quarter/year is on track, notice trends, weak weekdays, and neglected categories, and adjust planning. It must inform, not judge or gamify. |
| **Which** | Which data, metrics, and rules are authoritative? | Only recorded TODO hashes (`todo:YYYYMMDD:priority:N`). Completion is `is_done = true` for the TODO's planned date. Future-dated TODOs are reported separately and excluded from the rate. Stored categories are authoritative; empty means "Uncategorized". |
| **How** | How is it delivered under this project's constraints? | Strict MVC (`Route → Controller → Service → Repository`), server-side aggregation, HTMX for period changes, a server-rendered SVG chart with a downloadable image file, no client-side router, no chart library, no new crate, one stylesheet, accessible native HTML forms. |

### 1.2 W1 — Who

- **Primary actor**: the single owner of the application, identified in the request as "App User". The app has no authentication and no notion of multiple users, so the report is personal and scoped to the whole data set.
- **Secondary actors**: none. There is no manager, coach, or shared viewer.
- **Explicitly excluded actors**: other users, teams, and anyone expecting cross-user benchmarking or sharing. The module must not introduce accounts, sharing links, or roles.
- **Accessibility**: a keyboard-only user must be able to change the period and reach every metric; a screen-reader user must receive the same information as the visual charts describe. Neither may depend on color, hover, or pointer input.
- **Business rule**: the report is **read-only for every actor**. It never creates, edits, completes, or deletes TODOs.

### 1.3 W2 — What

- **In scope**:
  - A **Reports** page showing period summary metrics.
  - A **period selector** with exactly four modes: week, month, quarter, year.
  - **Completion rate** with counts, presented with the existing accent/ring design language.
  - **Active and perfect days**, including a clear count of days without records.
  - **Category breakdown**: planned, completed, and rate per category, including "Uncategorized".
  - **Trend**: bars at an appropriate granularity per mode (day for week/month, week for quarter, month for year), always paired with a text/table equivalent.
  - **Weekday pattern**: planned, completed, and rate per weekday of the week.
  - **Streak**: perfect-day streak, current when the period includes today or as of the period's last day for a past period.
  - **Comparison**: selected period versus the previous equivalent period and versus the same period last year, matched by elapsed length where possible, with a shorter baseline used in full and disclosed.
  - **Separate accounting of future-dated TODOs** ("planned ahead") so they never deflate the performance rate.
  - **Empty and invalid states** that render safely with no data.
  - **Navigation entry** and active-state highlighting.
- **Out of scope**: editing TODOs from the report, goals/targets, reminders, notifications, data exports (CSV/PDF), scheduled reports, time tracking, historical snapshots, gamification badges, multi-user comparison, a single-day report, and an arbitrary custom range. Downloading the trend chart as an image is in scope. See Sections 7.8 and 9.
- **Deliverable of this phase**: this requirements document only.

### 1.4 W3 — When

- The report is generated **on request**, never in the background, and reflects the latest stored state at that moment.
- **Period modes and exact boundaries** (all dates interpreted as calendar dates in the server's local day, consistent with the rest of the app):
  - **Week**: Monday through Sunday of the week containing the reference date. Monday-first matches the existing `weekday` convention (1 = Monday, 7 = Sunday). A week may span two months or two years.
  - **Month**: the first through the last calendar day of the reference date's month.
  - **Quarter**: the calendar quarter containing the reference date — Q1 Jan 1–Mar 31, Q2 Apr 1–Jun 30, Q3 Jul 1–Sep 30, Q4 Oct 1–Dec 31.
  - **Year**: January 1 through December 31 of the reference date's year.
- **Default on entry**: the current week (full Monday–Sunday), evaluated through today, because it gives immediate, actionable feedback without the user choosing anything. Days after today are shown and count only as planned ahead.
- **No day mode and no custom range**: these were explicitly removed in the interview. The API and UI must not expose `period=day` or arbitrary start/end selection; unknown values normalize to week (Section 4.1).
- **Performance window vs. calendar window**: a period may extend into the future (for example "this quarter"). Performance metrics are computed over the **elapsed part** of the period, from the period start through **today inclusive**. TODOs dated after today are reported only as **planned ahead** and are excluded from counts and rates. A period entirely in the future shows no rate, only planned-ahead counts.
- **Today is in progress**: today's pending TODOs count as pending and lower the rate, but the page labels today explicitly as "in progress" so the number is not read as failure. The streak is exempt while today is in progress and runs through yesterday until today is fully done (Section 4.5).
- **Comparison windows**:
  - **Previous equivalent period**: the immediately preceding period of the same mode (last week, last month, last quarter, last year).
  - **Same period last year**: take the reference date back one calendar year (clamping Feb 29 to Feb 28), then resolve the same period mode around that shifted date.
  - Both baselines use the **same elapsed length** as the selected period where the baseline is long enough; a shorter baseline is used in full, capped at its own end, and the actual compared windows are disclosed (D-17). Both are always shown except in year mode, where they coincide and are shown once (D-16).
  - A baseline with no evaluated TODOs is reported as "no data", never as a 0% delta.
- **Historical window**: past dates are fully evaluated. Editing a past TODO changes the report on the next request; there is no frozen history (Section 5).
- **No real-time requirement**: no websockets, polling, or live updates. Opening or reloading the page is the refresh mechanism; changing the period refreshes the results.

### 1.5 W4 — Where

- **Route**: `GET /reports` in the existing Axum app, rendered server-side with the shared layout and navigation.
- **Navigation**: a new **Reports** entry in the main menu, after `Todos` and `Categories`. The active entry is highlighted and marked with `aria-current="page"`, matching the existing nav behavior. `Todos` remains the default landing page.
- **URL contract** (shareable/bookmarkable): `GET /reports?period=week|month|quarter|year&date=YYYY-MM-DD`.
  - `period` selects the lapse; missing or unknown values normalize to `week`.
  - `date` is the reference date used to resolve the period; missing values default to today, and a malformed or impossible date falls back to today with an accessible inline notice.
  - No `start`, `end`, or custom-range parameters exist. Unknown query parameters are ignored.
  - The selected period is reflected in the URL so browser back/forward and bookmarks work.
- **Interaction model**: a native `<form method="get">` period selector is the baseline and works without JavaScript. HTMX enhances it by swapping only the report body (`hx-get`, `hx-target`, `hx-push-url="true"`), keeping the app's established pattern. This form is the feature's required accessible form.
- **Visual placement**: single page; summary card first (the focal element), then comparison and streak, then category breakdown, then trend, then weekday pattern and detail table. On narrow screens everything stacks; no horizontal scrolling at 360 px.
- **Not a route**: no JSON-only reporting API is required for this feature. If one is added later, it must still go through the service layer.

### 1.6 W5 — Why

- **Problem**: the app records daily execution but offers only a same-day gadget. The user cannot see whether performance is improving, which categories or weekdays are weak, or how the current week compares with the last one. Without that feedback, planning does not improve.
- **Value**: one screen answers "how am I doing this week/month/quarter/year, where is my effort going, and am I improving?" in seconds, using data the app already has.
- **Longer lapses matter**: week and month catch immediate execution; quarter and year reveal seasonal patterns, consistency, and whether habits actually changed. Comparison supplies the direction, not just the level.
- **Design intent**: inform and motivate, never punish. Therefore:
  - future-dated TODOs never count against the rate;
  - a day with no records is shown as "no records", not as 0% failure;
  - today is labeled in progress;
  - empty periods and empty baselines produce neutral states;
  - no badges, grades, or leaderboards.
- **Success looks like**: the user opens Reports weekly, understands the completion rate, comparison direction, and weakest category at a glance, and changes one planning decision as a result.

### 1.7 W6 — Which

- **Authoritative data**: the recorded TODO hashes only, `todo:YYYYMMDD:priority:N`. Untouched empty rows are not stored and therefore never counted.
- **Completion semantics**: a TODO is completed when its stored `is_done` is `true`. The report measures **planned-date adherence** ("of what I planned for that date, how much is done"), not the instant of completion, because the data model stores no completion timestamp.
- **Which metrics** (all in the first release; definitions in Section 4):
  - Summary: planned, completed, pending, completion rate, planned ahead.
  - Consistency: active days, perfect days, days without records.
  - Balance: category breakdown.
  - Direction: trend bars, comparison with both baselines.
  - Habit: weekday pattern, perfect-day streak.
- **Which categories**: the category value stored on each TODO at recording time. Empty string is reported as **Uncategorized**. Current catalog membership is irrelevant; renaming or deleting a category later must not rewrite history.
- **Which period**: the four modes above, with this week as the default.
- **Which trend granularity**: week and month use daily buckets; quarter uses Monday-based weekly buckets; year uses monthly buckets.
- **Which comparison**: previous equivalent period and same period last year, both matched to the selected period's elapsed length where possible (a shorter baseline is used in full and disclosed); year mode shows one combined baseline.
- **Which data is excluded**: malformed Redis keys, TODOs with blank descriptions (they are not recorded), future dates from performance metrics, and any data outside the selected and baseline windows.

### 1.8 W7 — How

- **Architecture**: strict MVC, unchanged. `Route/Axum handler → Reports controller → Reporting service → Repository`. No Redis command in the controller or the template. Aggregation happens in the service; the repository only fetches TODOs for a date range.
- **Data access**: add one whole-history read to the persistence boundary, `list_all()` returning `Result<Vec<Todo>, RepositoryError>`, implemented for both the Redis and in-memory repositories. The Redis implementation scans key names with `SCAN` (never `KEYS` on the Pi), parses the date from `todo:YYYYMMDD:priority:N`, deduplicates keys, ignores malformed keys, and fetches hashes in pipelined batches. The service filters the selected period, both baselines, and the streak in memory. No new index key and no write-path change, so existing data works immediately.
- **One whole-history read per request**: the selected window, both comparison baselines, and the global streak are all derived from one `list_all()` read. The service buckets the result in memory; there is no per-baseline or per-window scan (Section 7.3).
- **Why not an index**: the app is single-user and small. A year report with both baselines and an exact global streak reads the recorded history in one keyspace scan (roughly 6,500 hashes at six TODOs per day for three years). An index would need migration/backfill and would add a write on every save, which is a bigger risk than the scan. Revisit only if measured performance fails the target (Section 7.12).
- **Caching**: none. Compute per request. Target ≤ 350 ms for a year report with both baselines on the Raspberry Pi.
- **Frontend**: server-rendered HTML; HTMX handles the period change and no inline handlers are used, so no new JavaScript module is required. No chart library. The trend is a server-rendered SVG built once by `report_chart_view` and reused for the downloadable file, with a text-equivalent data table. Bars have text equivalents, tables have captions and scoped headers, and the rate is announced as text. No information relies on color alone.
- **Testing**: unit tests for the metric rules (Section 4), period boundaries, comparison matching, streak, and the whole-history scan; handler tests for defaults, normalization, invalid dates, empty states, fragment output, the 503 path, and the SVG export headers; manual accessibility and 360 px checks; UAT on macOS and the happy path on the Pi (Section 7.11).
- **New crates**: none expected. `chrono` already covers date math, including quarters. Any new crate needs its written justification in the PR.
- **Documentation**: `README.md` and `AGENTS.md` updated in the same change, as required by the definition of done.

### 1.9 Business Analyst timing record

The initial requirements session is tracked as a planning-only entry in `timing.csv`:

- Feature: `005_reporting_module_spec`
- Start: 2026-12-03 13:54:00
- End: 2026-12-03 14:00:00
- Elapsed: 6 minutes
- Model: DeepSeek V4.1 Flash Free
- Notes: Business Analyst interaction using the 7 W framework; requirements only, no code.

The follow-up interview that produced Section 0 is logged separately as `005_reporting_module_spec_followup`. Development estimates are in Section 14 and are **not** part of these planning entries.

---

## 2. Refined User Stories and Acceptance Scenarios

All five stories ship in the **first release**. The numbers indicate build order, not scope. The user explicitly chose the full scope, including comparison and streak.

### User Story 1 (Build order 1) — See my performance for a chosen time lapse

As the App User, I want to open a Reports page and choose a week, month, quarter, or year, so that I can get feedback on my performance for exactly the time lapse I care about.

**Why first**: this is the requested capability and the frame the other stories attach to.

**Independent test**: open `/reports`, confirm the current week is shown by default; switch to week, month, quarter, and year and confirm the header, totals, and rates match the resolved boundaries and the URL matches the selection.

**Acceptance scenarios**

1. **Given** the user opens Reports, **When** no period is specified, **Then** the current week (Monday–Sunday, evaluated through today) is selected, all seven days are shown, and days after today count only as planned ahead.
2. **Given** a week period, **When** the page renders, **Then** TODOs dated Monday through Sunday of that week are counted, including weeks that cross a month or year boundary.
3. **Given** a month period, **When** the page renders, **Then** only TODOs dated within that calendar month are counted.
4. **Given** a quarter period, **When** the page renders, **Then** the window is the calendar quarter containing the reference date, with fixed month boundaries.
5. **Given** a year period, **When** the page renders, **Then** the window is January 1 through December 31 of the reference year.
6. **Given** the user changes the period with JavaScript enabled, **When** the selection is applied, **Then** only the report body updates, the page title/URL reflects the selection, and no full reload is required.
7. **Given** JavaScript is disabled, **When** the user submits the period form, **Then** the same report is rendered as a full page.
8. **Given** any selected period, **When** the report renders, **Then** it contains no control that edits TODOs or categories and no day or custom-range mode.

### User Story 2 (Build order 2) — Understand where my effort goes

As the App User, I want a category breakdown for the selected period, so that I can see which areas of my life receive effort and which are neglected.

**Why second**: "performance feedback" is incomplete without knowing what the completed work belonged to; the data already exists.

**Independent test**: seed a period with TODOs across three categories, some done and some pending, plus one TODO with an empty category; open the report and confirm each row's planned/completed/rate values and the Uncategorized row.

**Acceptance scenarios**

1. **Given** a period with TODOs in several categories, **When** the report renders, **Then** each category appears once with planned, completed, and completion rate.
2. **Given** a TODO whose stored category is empty, **When** the breakdown renders, **Then** it is grouped under "Uncategorized".
3. **Given** a category that appears in the catalog but has no TODOs in the period, **When** the breakdown renders, **Then** it is omitted.
4. **Given** a TODO in a category later removed from the catalog, **When** the report renders, **Then** its stored category name is still shown (history is preserved).
5. **Given** two categories with the same planned count, **When** the breakdown renders, **Then** they are ordered by name for stable output.
6. **Given** a real category named "Uncategorized", **When** the breakdown renders, **Then** it is merged into the synthetic Uncategorized bucket with an accessible footnote explaining the merge.

### User Story 3 (Build order 3) — See the trend and my strongest weekdays

As the App User, I want a trend inside the period and a weekday pattern, so that I can spot good and bad days and understand which weekdays I usually perform best on.

**Why third**: these are the diagnostic layers that turn summary numbers into actionable insight.

**Independent test**: seed a month and a quarter with several active days, open each report, and confirm the trend buckets, weekday table, and underlying detail match the stored data; confirm days without records are marked as such, not as 0% failures.

**Acceptance scenarios**

1. **Given** a week or month period, **When** the trend renders, **Then** there is one bar per calendar day in that period, with elapsed days only carrying performance data.
2. **Given** a quarter period, **When** the trend renders, **Then** there is one bar per Monday-based week, clipped to the quarter and counting only TODOs dated inside the quarter.
3. **Given** a year period, **When** the trend renders, **Then** there is one bar per calendar month.
4. **Given** any trend, **When** it renders, **Then** every bar has a text equivalent and the same values are available in a table or list.
5. **Given** days with no records, **When** the trend and detail render, **Then** they are not presented as 0% failures; the report states how many elapsed days had no records.
6. **Given** a period with evaluated TODOs, **When** the weekday pattern renders, **Then** each weekday present is shown, Monday to Sunday, with planned, completed, and rate.
7. **Given** a screen reader or keyboard user, **When** they navigate the trend and weekday pattern, **Then** no information requires hover, pointer input, or color discrimination.
8. **Given** a rendered trend, **When** the user activates "Download chart (SVG)", **Then** a self-contained SVG file is saved with the period label, the completion rate, and accessible title and description text, and it contains no TODO descriptions.

### User Story 4 (Build order 4) — Know whether I am improving and how consistent I am

As the App User, I want to compare the selected period with the previous equivalent period and with the same period last year, and see my perfect-day streak, so that I can tell whether I am improving.

**Why fourth**: it converts level into direction and consistency, which is the core of "performance feedback".

**Independent test**: seed two consecutive weeks and the same week one year earlier with different rates; open the week report and confirm both comparisons, the comparison cap-and-disclosure rule, the year-mode single baseline, and the streak rule.

**Acceptance scenarios**

1. **Given** a selected period with evaluated TODOs, **When** the report renders, **Then** it shows the previous equivalent period's rate and the difference in percentage points, with both periods' planned and completed counts.
2. **Given** a selected period, **When** the report renders, **Then** it shows the same period last year with the same metrics.
3. **Given** year mode, **When** the comparison renders, **Then** the two baselines are identical and appear once, labeled as the previous year.
4. **Given** a baseline with no evaluated TODOs, **When** the comparison renders, **Then** it says there is no data instead of showing a misleading 0% delta.
5. **Given** a partially elapsed selected period, **When** the comparison renders, **Then** each baseline is truncated to the same number of elapsed days where it is long enough, a shorter baseline is used in full and capped at its own end, and the page states the actual compared windows.
6. **Given** a perfect-day streak, **When** a calendar day in the streak window has no recorded TODOs, **Then** the streak is broken and the rule is documented on the page.
7. **Given** today is active but not fully done, **When** the streak renders, **Then** today is treated as in progress and does not break the streak through yesterday.
8. **Given** a past period, **When** the streak renders, **Then** it is the streak as of the period's last day, not today's streak.
9. **Given** a period entirely in the future, **When** the report renders, **Then** comparison and streak are unavailable and no rate is shown.

### User Story 5 (Build order 5) — Trust the report and use it anywhere

As the App User, I want the report to be accurate, accessible, and honest about missing data, so that I can rely on it on my laptop or phone.

**Why last but mandatory**: a report that is wrong, inaccessible, or alarming about empty data is worse than no report.

**Independent test**: reconcile every displayed figure against `redis-cli` output for a seeded period; run the page keyboard-only at 360 px and with a screen reader; open an empty period and submit an invalid date.

**Acceptance scenarios**

1. **Given** a seeded period, **When** the metrics are compared with the raw hashes, **Then** totals, completed, pending, rates, comparisons, weekday values, and streak match exactly.
2. **Given** zero recorded TODOs in the elapsed window, **When** the report renders, **Then** evaluated totals are zero, the rate is shown as 0%/empty, any future TODOs appear only as planned ahead, an explicit "no TODOs recorded" message appears, and no error is produced.
3. **Given** a missing or unknown `period`, **When** the page renders, **Then** it normalizes to week without a server error.
4. **Given** a malformed or impossible `date`, **When** the page renders, **Then** it falls back to today with an accessible notice, and the response is not a server error.
5. **Given** a viewport of 360 px, **When** the report renders, **Then** no horizontal scrolling is required and all content is readable.
6. **Given** keyboard-only navigation, **When** the user changes the period, **Then** every control is reachable and operable with a visible focus indicator.
7. **Given** a screen reader, **When** the summary renders, **Then** the completion rate is announced as text and tables have captions and scoped headers.
8. **Given** the data store cannot be read, **When** the report is requested, **Then** an accessible 503 page explains the problem and offers a retry link, and no zeros or partial figures are shown.

---

## 3. Functional Requirements

### 3.1 Period selection and navigation

- **FR-001**: The system MUST expose a read-only Reports page at `GET /reports`.
- **FR-002**: The main navigation MUST include a Reports entry, rendered on every page, with the active entry highlighted and marked `aria-current="page"`; Todos MUST remain the default landing page.
- **FR-003**: The Reports page MUST offer exactly four period modes: week, month, quarter, and year.
- **FR-004**: The system MUST NOT expose a single-day mode or an arbitrary custom range.
- **FR-005**: The default period MUST be the current week, a full Monday–Sunday period whose metrics are evaluated through today.
- **FR-006**: Weeks MUST run Monday through Sunday, consistent with the app's Monday-based `weekday` convention, and MAY cross month and year boundaries.
- **FR-007**: Months MUST be calendar months.
- **FR-008**: Quarters MUST be calendar quarters with fixed boundaries: Q1 Jan 1–Mar 31, Q2 Apr 1–Jun 30, Q3 Jul 1–Sep 30, Q4 Oct 1–Dec 31.
- **FR-009**: Years MUST be calendar years, January 1 through December 31.
- **FR-010**: The selected period and reference date MUST be reflected in the URL so the view can be bookmarked and restored.
- **FR-011**: Changing the period MUST update only the report content via HTMX when JavaScript is available, and MUST fall back to a full-page GET form submission when it is not.
- **FR-012**: A missing or unknown `period` MUST normalize to week; a missing `date` MUST default to today; a malformed or impossible `date` MUST fall back to today with an accessible notice. None of these cases may produce a server error.

### 3.2 Metrics

- **FR-013**: For the selected period, the report MUST show the total number of recorded TODOs dated inside the elapsed window ("planned") and MUST show future-dated TODOs separately as "planned ahead".
- **FR-014**: The report MUST show completed TODOs (`is_done = true`) and pending TODOs (`is_done = false`) for the elapsed window.
- **FR-015**: The report MUST show a completion rate computed as completed divided by evaluated planned TODOs, rounded to the nearest whole percent, with the underlying counts always visible next to it.
- **FR-016**: The report MUST show the number of active days (distinct dates with at least one recorded TODO in the elapsed window) and perfect days (active days where every TODO is done).
- **FR-017**: The report MUST state how many elapsed calendar days in the period have no recorded TODOs, without presenting them as failures.
- **FR-018**: The report MUST show a category breakdown with planned, completed, and rate per stored category, including a synthetic "Uncategorized" bucket for empty categories and for a real category of that name (FR-046).
- **FR-019**: The report MUST show a trend with one bar per day for week and month, one bar per Monday-based week for quarter, and one bar per month for year.
- **FR-020**: Quarter weekly trend buckets MUST be clipped to the quarter and MUST count only TODOs dated inside the quarter; the first and last buckets may be partial.
- **FR-021**: The report MUST show a weekday pattern for Monday through Sunday with planned, completed, and rate for each weekday present in the evaluated data.
- **FR-022**: The report MUST show a comparison against the previous equivalent period and against the same period last year, using the same elapsed length as the selected period where the baseline is long enough, and the full baseline capped at its own end when it is shorter; the actual compared windows MUST be disclosed.
- **FR-023**: The comparison MUST show both periods' planned and completed counts, the completion rate, and the rate difference in percentage points.
- **FR-024**: In year mode, the comparison MUST show a single baseline (previous year) because both baselines coincide.
- **FR-025**: A baseline with no evaluated TODOs MUST be reported as "no data", with no percentage delta.
- **FR-026**: The report MUST show a perfect-day streak. A calendar day with no recorded TODOs, or with any pending TODO, breaks it, except an in-progress today, which does not break the streak through yesterday.
- **FR-027**: The streak MUST be current when the period includes today, and as of the period's last day when the period is entirely in the past.
- **FR-028**: Today's pending TODOs MUST be counted as pending and today MUST be labeled "in progress".
- **FR-029**: When the elapsed window has no recorded TODOs, the report MUST show zero evaluated totals, an empty rate state, the planned-ahead count when future TODOs exist, and an explicit empty-state message, with no error.
- **FR-030**: When the period is entirely in the future, the report MUST show planned-ahead counts, MUST NOT show a completion rate, and MUST mark comparison and streak as unavailable.
- **FR-031**: The report MUST show a detail table whose granularity matches the trend buckets (day for week/month, week for quarter, month for year), ordered ascending, with date range, planned, completed, and rate.

### 3.3 Presentation and accessibility

- **FR-032**: The report MUST follow the existing design system: single stylesheet, accent tokens defined once, no inline styles, one focal element per view, minimalist layout.
- **FR-033**: Every metric and every bar MUST have a textual representation; color and graphics MUST NOT be the only carrier of meaning.
- **FR-034**: Tables MUST have captions and scoped column headers; the completion visual and trend MUST expose accessible names and descriptions.
- **FR-035**: The page MUST be usable at 360 px width and with keyboard only, with visible focus states, consistent with WCAG requirements already adopted by the project.
- **FR-036**: The period selector MUST be a native HTML form with visible labels; any JavaScript MUST live in a reusable module with no inline handlers.
- **FR-037**: The Reports page MUST NOT contain any control that creates, edits, completes, deletes, clones, or categorizes TODOs.
- **FR-038**: The page MUST document the streak rule and the comparison-length rule (equal elapsed length where possible, shorter baseline used in full and disclosed) in accessible text.

### 3.4 Data and behavior

- **FR-039**: Reports MUST be computed only from recorded TODO hashes via the repository layer; no Redis access is permitted in controllers or templates.
- **FR-040**: The report MUST ignore malformed keys and any TODO outside the selected or baseline windows.
- **FR-041**: The report MUST read the category stored on each TODO, not the current category catalog.
- **FR-042**: Reports MUST be computed on request from the current stored state; no caching or historical snapshot is required.
- **FR-043**: The report MUST be read-only and MUST NOT write to Redis.
- **FR-044**: The range query MUST use `SCAN` or an equivalent incremental iteration and MUST NOT use `KEYS` in production paths.
- **FR-045**: The report MUST read the recorded TODO history with a single keyspace `SCAN` pass per request and MUST derive the selected window, both baselines, and the streak from that one read.
- **FR-046**: A user-created category named "Uncategorized" (case-insensitive) MUST be merged into the synthetic Uncategorized bucket, with an accessible footnote explaining that the bucket includes a real category of that name.
- **FR-047**: The trend chart MUST be downloadable as a standalone SVG file that includes the period label, the overall completion rate, and accessible `<title>`/`<desc>` metadata.
- **FR-048**: When the stored data cannot be read, the report MUST return HTTP 503 with an accessible explanation and a retry link, never zeros, a partial report, or a panic.

---

## 4. Reporting Definitions (authoritative rules)

These definitions are normative for implementation and tests.

### 4.1 Period resolution

| Mode | Window | Reference |
| :-- | :-- | :-- |
| Week | Monday of `D`'s week through Sunday | Monday-first; may cross month/year |
| Month | First through last day of `D`'s month | Calendar month |
| Quarter | Jan 1–Mar 31 / Apr 1–Jun 30 / Jul 1–Sep 30 / Oct 1–Dec 31 containing `D` | Calendar quarter |
| Year | Jan 1 through Dec 31 of `D`'s year | Calendar year |

- `D` = the `date` query parameter, or today when missing or invalid.
- `period` missing or unknown → `week`.
- There is no day mode and no custom range. Unknown parameters are ignored.
- A malformed or impossible `date` produces an accessible notice and resolves to today.

### 4.2 Evaluated window

Let `E = [period_start, min(period_end, today)]` and `F = [max(period_start, tomorrow), period_end]`.

- Metrics use TODOs **dated within `E`**.
- TODOs dated within `F` are counted only as **planned ahead**.
- If `E` is empty (period starts after today), no performance metrics are shown.
- "Today" is the server's local calendar date, the same value the Todos page uses for its default day.

### 4.3 Comparison windows

Let `L` be the number of calendar days in `E` (the elapsed length of the selected period).

| Baseline | Window | Rule |
| :-- | :-- | :-- |
| Previous equivalent | The period of the same mode immediately before the selected period, starting at its own first day, for `min(L, baseline length)` days | Week: previous Monday–Sunday. Month: previous calendar month. Quarter: previous calendar quarter. Year: previous calendar year. All are entirely past; a shorter baseline is used in full. |
| Same period last year | Shift `D` back one calendar year, resolve the same mode, then take `min(L, baseline length)` days from that window's start | Feb 29 clamps to Feb 28 in non-leap years. A week is the calendar week containing the shifted date, not an ISO week-number lookup. |

- Both baselines are always shown except in **year mode**, where the previous year is also the same period last year; show one baseline labeled "Previous year (same period last year)".
- Each baseline window is **capped at its own period end**: take `min(L, baseline period length)` days from the baseline's first day, and disclose both actual windows in the comparison label. A shorter baseline is used in full and never spills into the selected period (for example, a 31-day March compared with a 28-day February).
- When the baseline is shorter, the report states that the comparison is not equal-length; it never presents the delta as if both windows had the same length.
- If `E` is empty (future-only period), both comparisons are unavailable.
- A baseline with zero planned TODOs shows "no data" and no delta.
- Comparison windows are loaded together with the selected window in one repository read (FR-045).

### 4.4 Metric formulas

| Metric | Definition |
| :-- | :-- |
| Planned (evaluated) | Count of recorded TODOs dated in `E` |
| Planned ahead | Count of recorded TODOs dated in `F` |
| Completed | Count of evaluated TODOs with `is_done = true` |
| Pending | Planned (evaluated) − Completed |
| Completion rate | `round(Completed / Planned(evaluated) × 100)`; 0 when planned is 0 **and the period has an elapsed window**; no rate for a future-only period |
| Active days | Distinct dates in `E` with at least one recorded TODO |
| Perfect days | Distinct active days where every recorded TODO is done |
| Days without records | Calendar days in `E` minus active days |
| Trend bucket | Planned/completed/rate for one day (week, month), Monday-based week clipped to the quarter (quarter), or calendar month (year) |
| Weekday pattern | Planned/completed/rate grouped by the TODO's Monday-based weekday (1–7) over `E` |
| Comparison rate | Completion rate computed for the baseline window |
| Rate difference | Selected rate − baseline rate, in percentage points; whole numbers; "no data" when the baseline has 0 planned |
| Streak | Consecutive calendar days ending at the reference described in 4.5, each with ≥1 recorded TODO and 100% done. Any day with no records or any pending TODO breaks it, except an in-progress today (4.5). |
| Rate rounding | Nearest whole percent, halves rounded up; exact counts always shown |

### 4.5 Streak rule

- **Current streak (period includes today)**:
  - If today has at least one recorded TODO and is 100% done, the streak ends at today.
  - Otherwise the streak ends at **yesterday**. Today being partially done or empty does not break the streak; it simply does not extend it, and the page notes "today in progress".
  - Walk backwards from the end date one calendar day at a time. Each day must have at least one recorded TODO and be 100% done. The first day that is empty or has a pending TODO stops the count.
  - The result is the number of consecutive perfect days.
- **Past period (period ends before today)**: the streak ends at the period's last day and follows the same walk-back rule.
- **Future-only period**: no streak is shown.
- The streak is a global, date-based metric (Product Owner decision), not a count of perfect days inside the period. It may span beyond the selected period.
- **Today appears in the rate and the streak differently by design**: today's pending TODOs count in the completion rate, while an in-progress today does not break the streak. The UI labels this explicitly (FR-028).
- The rule MUST be documented on the page (FR-038).

### 4.6 Ordering and granularity

- Category breakdown: planned descending, then category name ascending, with "Uncategorized" last if tied.
- Weekday pattern: Monday through Sunday.
- Detail table and trend: chronological ascending.
- Detail and trend granularity: week/month → day; quarter → Monday-based week clipped to the quarter; year → calendar month.
- Weekday pattern shows only weekdays with at least one evaluated TODO; missing weekdays are explained by the "days without records" note.

---

## 5. Data Reality and Constraints Discovered

These findings constrain what "performance" can mean and must be reflected in the UI wording.

1. **No completion timestamp.** A TODO stores only its planned `date` and a current `is_done` flag. The report therefore measures adherence to the planned date, not the moment of completion. Wording must say "completed for that day", never "completed on time at 14:32". The Product Owner accepted this as the definition of performance for this release; completion-time analytics remain out of scope (Section 9).
2. **No creation/edit history.** Editing a past day changes the report immediately; there is no audit trail. The report is a live view, not an immutable historical record.
3. **No deletion.** TODOs cannot be deleted today, so there is no "cancelled" state to exclude. Only recorded hashes exist; untouched empty rows are not persisted.
4. **Cloning creates independent TODOs.** A cloned TODO has no link to its source, so recurring-task performance across clones cannot be measured. Clones are correctly counted on the target date as newly planned work.
5. **No day index.** Dates are discoverable only by scanning key names. This is acceptable at the current scale and is an explicit decision (Section 11, D-09).
6. **Single database.** Reports cover the whole configured Redis database; there is no per-user partition.
7. **Category history.** Because the category is stored on each TODO, removing a category from the catalog does not rewrite old reports; the stored name remains authoritative.
8. **Comparisons span up to three calendar years.** A year report with both baselines needs the earliest baseline start through the selected period end. The service must fetch this once and bucket it; a per-baseline scan would triple the work.

---

## 6. Non-Functional Requirements

- **NFR-001 — Performance**: a year report with both baselines (up to about three years of data, roughly 6,500 hashes) MUST render in ≤ 350 ms on the Raspberry Pi (excluding network), using one `SCAN` pass with batched pipelined reads and no per-key round trip.
- **NFR-002 — Reliability**: no user input (missing/unknown period, malformed date, empty database, malformed keys, future-only period) may produce a 5xx response or a panic. A data-store failure is the only sanctioned 5xx and MUST be the documented 503 page with a retry link.
- **NFR-003 — Accessibility**: WCAG 2.1 AA for contrast, focus, labels, and non-color-dependent meaning; verified at 360 px and keyboard-only.
- **NFR-004 — Consistency**: reuse the existing layout, nav, stylesheet, accent tokens, and HTMX patterns; no second design system and no chart dependency.
- **NFR-005 — Maintainability**: strict MVC, one service responsible for period resolution and metric computation, repository isolated from presentation, unit tests for every formula in Section 4.
- **NFR-006 — Privacy**: no external analytics, no third-party requests, no data leaves the server.
- **NFR-007 — Portability**: must build for `armv6l` and `x86_64`; no dependency that breaks the Pi cross-compilation.
- **NFR-008 — Documentation**: README and AGENTS.md updated in the same change with the new routes, period rules, comparison rule, streak rule, chart-export rule, and manual test steps.
- **NFR-009 — Export safety**: the SVG download MUST be self-contained (no scripts, no external references, no TODO descriptions), served as `image/svg+xml` with `nosniff`, and MUST NOT expose any capability beyond the report page.

---

## 7. Technical Specification (Sr Software Architect, 2026-12-03)

This section is binding on implementation. It replaces the earlier "architecture notes" sketch. Where it disagrees with a draft bullet elsewhere, this section wins unless a Product Owner decision supersedes it.

### 7.1 Stack and dependency decisions

**No new crate is added.** Everything required already exists in `Cargo.toml`:

| Concern | Choice already in the tree | Why it is sufficient |
| :-- | :-- | :-- |
| HTTP, routing, extractors, responses | `axum` 0.8 | `RawQuery`, `State`, `HeaderMap`, `Html`, `IntoResponse`, and custom headers cover both HTML and SVG responses. |
| Async runtime | `tokio` 1 | Standard server runtime; no new scheduler or worker pool is needed. |
| Key iteration and batched reads | `redis` 0.32 (`tokio-comp`) | `SCAN` via `cmd` plus `redis::pipe()` gives one-pass iteration and one round trip per batch. |
| Date math and weekdays | `chrono` 0.4 | `NaiveDate`, `Datelike`, `Months`, `Weekday` cover windows, quarters, and leap-day shifts. |
| Repository abstraction | `async-trait` 0.1 | One new async method on the existing trait; no new pattern. |
| HTML/SVG rendering | existing `format!` + `views::html::escape` | The project already renders server-side HTML and an inline SVG ring this way. |
| Chart library | **Rejected** | A JS or Rust chart crate adds weight, breaks the Pi/32-bit story, and cannot beat a server-rendered SVG for accessibility and zero client JS. |
| Template engine | **Rejected** | The codebase renders with `format!` and `escape`; introducing one crate would rewrite every view. |
| Serialization | **Rejected** | Nothing in the feature is JSON; the SVG is markup and the export is a response body. |
| Error crate (`thiserror`) | **Rejected** | One small enum with hand-written `Display`/`Error` is cheaper than a dependency. |
| CSV crate | **Out of scope** | No data export (D-32). |

### 7.2 Modules and dependency direction

Strict flow: `Route → Controller → Service → Repository → Redis`. The service and the views take plain data; only the repository touches Redis.

| File | Status | Responsibility |
| :-- | :-- | :-- |
| `src/models/report.rs` | new | `Period`, `Window`, `Report`, `Bucket`, `Comparison`, `DayStats`, `Notice` (typed, no HTML). |
| `src/models/mod.rs` | edit | Register `report`. |
| `src/services/report_period.rs` | new | Pure period math: parse, `resolve(period, reference, today)` returning the window (`start`, `end`, `elapsed_end`) plus both baseline windows, trend bucket boundaries, leap-day shift. No I/O. |
| `src/services/report_service.rs` | new | Pure aggregation: build `Report` from `(Period, reference, today, &[Todo])`. All Section 4 rules, rounding, grouping, ordering, streak, comparisons, notices. |
| `src/services/mod.rs` | edit | Register both modules. |
| `src/data/error.rs` | new | `RepositoryError` with `Display` + `std::error::Error`; no panic, no `anyhow`. |
| `src/data/traits.rs` | edit | Add `list_all` to `TodoRepository`; document the error contract. |
| `src/data/redis_todo_repository.rs` | edit | Implement `list_all`: `SCAN` loop, key validation, dedupe, pipelined `HGETALL`. |
| `src/data/memory_repository.rs` | edit | Implement `list_all` over the in-memory map for tests. |
| `src/data/mod.rs` | edit | Register `error`. |
| `src/controllers/report_controller.rs` | new | `show` and `trend_svg`: validate input, call the repository once, call the service, map errors, choose page/fragment/SVG. |
| `src/controllers/mod.rs` | edit | Register `report_controller`. |
| `src/main.rs` | edit | Two routes: `GET /reports`, `GET /reports/trend.svg`. |
| `src/views/report_view.rs` | new | Page shell, period form, summary, comparison, streak, category table, weekday table, detail table, notices. |
| `src/views/report_chart_view.rs` | new | The single SVG renderer used by both the inline chart and the download. |
| `src/views/mod.rs` | edit | Register both view modules. |
| `src/views/nav_view.rs` | edit | `Active::Reports`, third nav entry, updated tests. |
| `src/views/layout.rs` | edit | No new asset; nothing to change unless a JS module is added (none is). |
| `static/styles.css` | edit | `.report-*` rules, chart, download row, 360 px and focus states. |
| `tailwind.css` | edit | Mirror any new design token only; no structural duplicate. |

`AppState` does not change: the reporting feature reuses `todos` and `categories` types, and no second repository is introduced.

### 7.3 Read contract — one whole-history scan

The streak is global and can extend arbitrarily before the selected period (D-20, and the architect decision D-27). A windowed read cannot answer it without a second read and an arbitrary cap. Therefore the report performs **one keyspace scan per request**:

```rust
// src/data/traits.rs
async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError>;
```

This supersedes the earlier `list_between(start, end)` sketch. The service filters windows in memory, so the same read serves the selected period, both baselines, the trend buckets, and the streak.

**Redis implementation (`list_all`):**

1. Loop `SCAN cursor MATCH todo:*:priority:* COUNT 500` with `redis::cmd("SCAN")`, parsing the reply as `(String, Vec<String>)`, until the returned cursor is `"0"`. `COUNT` is explicit: the default is 10, which would cost hundreds of round trips. The pattern excludes the internal `todo:YYYYMMDD:next` counter.
2. Validate each key strictly: split on `':'` into exactly `["todo", YYYYMMDD, "priority", N]`; require eight ASCII digits for the date and a positive integer `N`. Reject silently (counted as malformed, never fatal). A glob match alone is not validation.
3. Deduplicate keys in a `std::collections::HashSet<String>` because `SCAN` may return duplicates (FR-040, Section 8).
4. Fetch in chunks of **256** keys with a single `redis::pipe()` of `HGETALL` commands per chunk, `query_async::<Vec<Vec<(String, String)>>>`. A hash that disappeared between the scan and the fetch returns an empty array and is skipped; it is not an error.
5. Build `Todo::from_fields(&key_date, priority, &fields)` and skip `None`. The stored `date` field remains authoritative, matching existing behavior (Section 8).
6. Any Redis error becomes `RepositoryError::Backend(String)`; it is never swallowed into `Vec::new()`. Constants `SCAN_COUNT = 500` and `FETCH_BATCH = 256` live next to the implementation.
7. Log one line to `stderr` when a scan exceeds 20,000 keys or 200 ms, so a future scale problem is visible without adding a logging crate.

**Cost at the documented ceiling** (about 6,500 hashes ≈ three years of six TODOs a day): ~13 `SCAN` calls + ~26 pipelined batches ≈ 39 network round trips, a few milliseconds of Redis CPU, and a transient allocation of roughly 2–3 MB. No cache, no index, no write-path change (D-27, D-34).

**Memory repository:** `list_all` returns all rows sorted by `(date, priority)`; it must not filter, so tests exercise the same service path as production.

### 7.4 Error contract

```rust
pub enum RepositoryError { Backend(String) }
```

`Display` produces a short operator-facing message; no Redis URL or credentials are ever included. The controller maps any `Err` to an accessible **503** page (not a redirect, not zeros) with a retry link to the same URL and a `Retry-After: 5` header. This is the only sanctioned 5xx; every user-input problem still resolves to a normal 200 with a notice (NFR-002, D-33).

### 7.5 Pure service API

```rust
pub fn build(period: Period, reference: NaiveDate, today: NaiveDate, todos: &[Todo]) -> Report;
```

- Everything here is pure and synchronous: no Redis, no clock reads (`today` is injected), no HTML. This makes every Section 4 rule testable without a server.
- `report_period::resolve(period, reference, today)` returns the `Window { start, end, elapsed_end }` and the two baseline windows, including the `min(L, baseline length)` cap and the Feb 29 shift. `today` is what makes `elapsed_end` and the capped baselines well-defined. It is the only place that computes boundaries; the controller, view, and SVG never recompute dates.
- `Report` exposes typed `Notice` values (`TodayInProgress`, `InvalidDate`, `BaselineLengthDiffers { .. }`, `NoTodos`, `PlannedAheadOnly`, `UncategorizedMerged`, `FutureOnly`) instead of preformatted sentences, so wording stays in the view layer and is escaped once.
- `Report.rate` is `None` only for a future-only period (no elapsed window); an elapsed window with zero planned TODOs is `Some(0)` (§4.4, D-11). Baseline and bucket rates are `None` when their own planned count is zero.
- Ordering and granularity from Section 4.6 are applied here, not in the template.

### 7.6 Controller and routes

| Method and path | Behavior |
| :-- | :-- |
| `GET /reports` | Reads `period` and `date` from the query. Returns the full page normally; when `hx-request` is present, returns only `<main id="report-body">` (or the body fragment). |
| `GET /reports/trend.svg` | Same validation, same service, returns the standalone SVG with attachment headers. |

- Query handling: `period` whitelist `week|month|quarter|year`, default `week`; `date` parsed with `NaiveDate::parse_from_str(_, "%Y-%m-%d")`, invalid → today plus a notice; `date` absent → today. `RawQuery` + the existing `parse_form` helper keep the style consistent.
- HTMX detection uses `headers.contains_key("hx-request")`, exactly like `day_controller`.
- The form is a real `method="get" action="/reports"` form with a submit button; HTMX adds `hx-get`, `hx-target="#report-body"`, `hx-swap="outerHTML"`, `hx-push-url="true"`. With JavaScript disabled the full page still works (Section 8).
- No other routes, no POST, no state change.
- The controller is the only layer that calls `state.todos.list_all()`; the service and views never see `AppState`.

### 7.7 Views and the SVG chart

- One renderer, `report_chart_view::render(&Report, Mode) -> String`, produces the inline chart and the downloadable file. `Mode` differs only in the root `width`/`height` attributes and the presence of the summary caption; geometry, ordering, colors, and text are identical by construction.
- Root element: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 260" role="img" aria-labelledby="...">`, with `<title>` and `<desc>`. The inline chart also gets `aria-describedby` pointing at the trend data table.
- The download includes a summary caption inside the image: period label, overall completion rate, planned and completed counts (architect decision D-31). The inline version does not repeat it; the summary card already shows those numbers.
- **No TODO description or category text is ever drawn in the chart.** Bars carry dates, counts, and percentages only. This avoids XML escaping of arbitrary user text in a downloaded file and keeps the image readable. Labels are still passed through `views::html::escape`.
- Geometry: left gutter 56 px for the 0/50/100 % gridlines, baseline at y = 210, one bar per bucket with a minimum 4 px gap, bar height `rate/100 × 150`. Buckets with zero planned render a muted stub and an accessible label "no TODOs recorded". For month granularity label every fifth day to avoid overlap; weekday/month labels are always shown.
- Standalone SVG cannot use CSS variables, so the module defines `const ACCENT: &str = "#1d4ed8";` and `const MUTED: &str = "#475569";` in one place, with a unit test asserting they still match the token values documented in `static/styles.css`. Presentation attributes are used, not `style=` attributes, so the download can carry `Content-Security-Policy: default-src 'none'`.
- Text equivalent: the page renders a `<details>` "Trend data" table (bucket range, planned, completed, rate) with a caption and scoped headers. The SVG is decorative for screen readers (`role="img"` plus a short `<desc>`); the table carries the full data (FR-033, FR-034).
- Download control: a real `<a href="/reports/trend.svg?…" download>` with a visible label and an accessible name that includes the period, for example "Download trend chart as SVG, week of 30 Nov to 6 Dec 2026". It is not a button and needs no JavaScript.
- The page structure is: period form → notices → summary card (rate, planned, completed, pending, planned ahead, active/perfect days, streak) → comparisons → category table → trend + download → weekday table → detail table.

### 7.8 SVG export contract

| Header | Value |
| :-- | :-- |
| `Content-Type` | `image/svg+xml; charset=utf-8` |
| `Content-Disposition` | `attachment; filename="todoers-trend-{period}-{start}_{end}.svg"` |
| `Cache-Control` | `no-store` |
| `X-Content-Type-Options` | `nosniff` |
| `Content-Security-Policy` | `default-src 'none'` |

- The filename is built only from the resolved period and ISO dates (ASCII, no user input). Example: `todoers-trend-week-2026-11-30_2026-12-06.svg`.
- The endpoint re-runs validation and the same read; there is no shared cache and no snapshot. It is acceptable for the page and a subsequent download to scan twice.
- A failed read returns the same 503 page (HTML) rather than a broken image; the link is same-origin, so the user sees the message.
- This is an **image** export only. No CSV, no PDF, no data dump, no public link (D-32).

### 7.9 Stylesheet and visual rules

- All new rules go in `static/styles.css` under a clearly commented `.report-*` block; no per-page file and no inline `style` attribute (FR-032).
- Reuse the existing tokens; add at most `--color-muted-strong` if contrast on the chart gridline text demands it, mirrored in `tailwind.css`.
- **Build note:** `tailwind.css` currently contains only tokens and directives, while `static/styles.css` contains the served rules and custom utilities. Running `npx tailwindcss` today would drop those rules, so this feature must not regenerate the stylesheet. Edit both files consistently and record the inconsistency as a follow-up, not as part of this story.
- Responsive: below 640 px the chart keeps its viewBox and scales, the detail table becomes stacked rows with the date as the row heading, and the download link stays in the normal flow. No horizontal scrolling at 360 px (NFR-003).
- States: today in progress, empty period, future-only period, baseline with no data, and truncated comparison are all text, not color; each has a visible note and no red.

### 7.10 Performance and operational budget

- Budget: ≤ 350 ms server time for a year report with both baselines at ~6,500 hashes on the Pi (NFR-001, SC-004).
- Measurement: `curl -w '%{time_total}\n' -o /dev/null 'http://pi:3000/reports?period=year&date=2026-12-03'`, three runs, after a warm Redis; compare against the budget.
- No cache, no background job, no scheduled work (D-34).
- The scan is read-only; `MULTI` is not used, because a consistent snapshot is not required for a single-user app and `EXEC` would add cost.
- Failure behavior is the 503 page; there is no retry inside the request and no partial report.

### 7.11 Test strategy

| Layer | What is tested | Fake / fixture |
| :-- | :-- | :-- |
| Period | Week/month/quarter/year edges, Monday/Sunday, quarter clipping, leap day 2028-02-29, Feb 29 baseline shift, future-only window, elapsed length and cap | none (pure) |
| Service | Every Section 4 rule: aggregate rate, pending today, planned ahead, active/perfect days, category ordering and Uncategorized merge, weekday map, trend buckets, streak including today exemption and past-period end, comparison deltas and "no data" | `Vec<Todo>` fixtures |
| Repository | Key parse accept/reject, dedupe, inclusive date authority, batch boundaries, error propagation | Redis is not required: parsing helpers are unit-tested; `list_all` is integration-tested against the memory repo |
| Memory repo | `list_all` returns everything sorted | in-memory map |
| Controller | Default week, unknown period, invalid date, HTMX fragment vs full page, 503 on repository error, SVG content type/disposition/nosniff, nav active state | `MemoryTodoRepository` and a small failing double |
| Chart | `<title>`/`<desc>` present, one bar per bucket, zero-planned stub, escaping of generated labels, accent constant matches the stylesheet token, filename shape | `Report` fixture |
| Accessibility | Static assertions on captions, scopes, labels, `aria-current`, and download link name; manual keyboard + 360 px pass | manual |
| Pi | Happy path: open a week, switch to year, download the SVG, restart the service | manual UAT |

No live Redis is needed for `cargo test`; the memory repository and the failing double cover the paths.

### 7.12 Risks and mitigations

| Risk | Impact | Mitigation |
| :-- | :-- | :-- |
| Whole-history scan grows with years of data | Slower reports on a large history | Batching, explicit `COUNT`, the documented ceiling, stderr warning at 20k keys/200 ms; revisit an index only if the ceiling is exceeded |
| Standalone SVG colors drift from tokens | Exported chart looks off-brand | Single constants block plus a test against the documented token values |
| `SCAN` duplicates or concurrent writes | Double counting or a skipped row | Key dedupe before fetching; empty fetch results skipped; single-user writes are not expected mid-report |
| Two reads when the user downloads after viewing | Extra load | Acceptable per D-34; no cache complexity |
| `tailwind.css` no longer reproduces `styles.css` | A future build wipes report CSS | Documented build note; do not regenerate in this feature; follow-up ticket |
| 32-bit Pi | New dependency breaks the target | No new dependency; only `SCAN`, `pipe`, `chrono`, and `format!` |
| Long streak vs. data volume | Memory grows with history | Day-level aggregation in the service keeps output small; the raw `Vec<Todo>` is the only large allocation and is bounded by the scan |

### 7.13 Implementation order (maps to the stories)

1. `RepositoryError` + `list_all` (Redis and memory) + tests.
2. `report_period` + tests, then `report_service` + tests (this is the critical-path work).
3. Routes, controller, HTMX/full-page split, 503 page.
4. Report view: form, summary, comparisons, streak, tables.
5. SVG chart + download endpoint + tests.
6. Nav entry, stylesheet, accessibility pass, README/AGENTS, UAT on macOS and the Pi.

---

## 8. Edge Cases

- No TODOs at all in the period → zeros, 0%, explicit empty message, no error.
- Period entirely in the future → planned-ahead count only, no rate, no comparison, no streak.
- Period partially in the future (this week/month/quarter/year) → future TODOs shown only as planned ahead; rate uses elapsed days.
- Current week default → all seven days are shown; days after today are marked and their TODOs count only as planned ahead.
- Today has TODOs still pending → counted as pending and labeled in progress; today does not break the streak through yesterday.
- Today is fully done → today extends the streak.
- Yesterday had no records → current streak is 0 unless today is active and perfect.
- A week crosses a month or year boundary → all seven dates count for the week.
- A quarter's first or last week is partial → the clipped week bucket counts only dates inside the quarter.
- Leap year → 2028 has 366 days; Feb 29 is a valid reference date.
- "Same period last year" for Feb 29 → clamp to Feb 28 in the non-leap year; never panic.
- A baseline period is shorter than the selected period's elapsed length (for example, March 1–31 vs. February) → use the whole baseline, capped at its own end; never borrow days from the selected period. The comparison label discloses the actual windows and states that the lengths differ.
- A baseline period has no records → "no data", no delta.
- Year mode → previous year and same period last year coincide; render one baseline.
- Partially elapsed period → both baselines truncated to the same number of elapsed days; the page says so.
- A custom range or `period=day` is requested via URL → normalize to week and do not error.
- A malformed or impossible date → fall back to today with an accessible notice.
- Custom/preset parameters (`start`, `end`, rolling days) → ignored.
- A category named "Uncategorized" (any case) → merged into the synthetic Uncategorized bucket, with a footnote explaining that the bucket includes a real category of that name.
- TODOs with a stored date that disagrees with the key date → the stored `date` is authoritative for the report, consistent with `Todo::from_fields`.
- Malformed keys or hashes → ignored, never counted, never fatal.
- Duplicate hashes returned by `SCAN` → deduplicated by key before fetching and counting.
- Redis is unreachable or a read fails → accessible 503 page with a retry link and `Retry-After`; never an empty report, partial numbers, or a panic.
- The SVG download is requested while Redis is failing → the same 503 page is returned, not a corrupt image.
- A very long history or an unusually large database → the scan and batching still complete; one warning is logged past 20,000 keys or 200 ms, and the documented 350 ms budget applies at the 6,500-hash ceiling.
- A huge number of TODOs in one day (added rows) → all counted; no priority cutoff.
- Empty category → Uncategorized bucket.
- Deleted category still present on old TODOs → still reported under its stored name.
- Very narrow viewport (360 px) → tables and trend collapse to readable stacked content without horizontal scroll.
- JavaScript disabled → full-page form submission works; active nav remains correct.
- A weekday with no evaluated TODOs → omitted from the weekday table; the days-without-records note explains empty days.
- A period with only future TODOs and no elapsed TODOs → planned-ahead counts, no rate, no comparison, no streak.

---

## 9. Out of Scope (explicit non-goals)

- Editing, completing, deleting, or cloning TODOs from the Reports page.
- A single-day report mode and an arbitrary custom date range.
- Rolling 7/30-day presets.
- Overdue/carry-over analysis of unfinished TODOs from earlier days.
- Goals, targets, quotas, scoring, grades, badges, or gamification.
- Notifications, reminders, scheduled emails, or background report generation.
- CSV/PDF data export, data dumps, printing-specific layouts, or shareable public links. Downloading the trend chart as an image is **in scope** (Section 7.8, D-31, D-32).
- Time tracking, duration estimates, or time-of-day analytics.
- Historical snapshots, audit logs, or "as of" reporting other than the period-end streak rule.
- Multi-user, team, or comparative reporting.
- Mobile app, offline mode, or public API.
- Changes to the TODO data model, including adding completion timestamps. If completion-time analytics are later required, they need their own feature and migration.

---

## 10. Assumptions

- The user is the single owner of the data; no authentication or authorization is needed for `/reports`.
- "Performance" means completion of the TODOs planned for each date, measured against the elapsed part of the chosen period.
- The server's local date is the single source of "today" for all period math, matching the Todos page.
- Recorded TODOs are the only unit of work; empty rows are placeholders and are not reported.
- Data volume stays in the low thousands of hashes; a whole-history scan is acceptable even across three years, and the streak is exact rather than capped.
- The existing visual language (progress ring, single accent, neutral states) is the reference for the report's design.
- Existing categories and TODOs may be edited retroactively; the report reflects the latest state by design.
- Comparison baselines are meaningful to the user even when their volume differs from the selected period, because both are matched to the same elapsed length where possible (a shorter baseline is used in full and disclosed) and both show counts.
- All five stories are delivered together; the build order is a sequencing aid, not a scope split.

---

## 11. Decisions

| ID | Decision | Rationale |
| :-- | :-- | :-- |
| D-01 | Derive all metrics from existing TODO hashes; no schema change. | Delivers the request with zero migration risk and no write-path change. |
| D-02 | Completion means `is_done = true` for the TODO's planned date. | It is the only completion signal stored. |
| D-03 | Exclude future-dated TODOs from rates and report them as planned ahead. | Prevents a partially elapsed period from looking like failure and keeps the feedback honest. |
| D-04 | Support exactly week, month, quarter, and year. No day and no custom range. | The user's explicit choice; custom ranges were dropped to keep the model fixed and testable. |
| D-05 | Default period is the current week. | Immediate feedback with no setup; month, quarter, and year remain one click away. |
| D-06 | Quarters are calendar quarters with fixed month boundaries. | Matches month and year views and is unambiguous. |
| D-07 | Empty stored category is reported as "Uncategorized"; categories come from the TODO, not the catalog. | Preserves history and avoids silently dropping work. |
| D-08 | The completion rate is aggregate completed ÷ planned, not an average of daily rates. | The user's explicit choice; it reflects total workload. |
| D-09 | Range reads use `SCAN` with no index or cache. | Single-user scale; avoids backfill and extra writes; keeps the Pi safe from `KEYS`. |
| D-10 | Reports are read-only and computed per request. | Simple, predictable, and consistent with the app's server-rendered model. |
| D-11 | A period with an elapsed window but zero TODOs shows zeros and a neutral empty state, not an error; a future-only period shows no rate. | Matches the gadget's existing empty behavior and avoids false failure signals while keeping US-1's future-only rule. |
| D-12 | Missing/unknown period normalizes to week; invalid date falls back to today with a notice. | Predictable, accessible failure handling with no 5xx. |
| D-13 | No new crate expected; visuals are HTML/CSS/SVG in the single stylesheet. | Fits the project's dependency and design rules. |
| D-14 | All five user stories ship in the first release. | The user chose the full scope; no deferral is planned. |
| D-15 | Comparison shows both the previous equivalent period and the same period last year. | The user's explicit choice; direction over time is the point of the report. |
| D-16 | Year mode shows a single combined baseline. | Previous year and same period last year are identical; duplicating them is noise. |
| D-17 | Comparison baselines are truncated to the selected period's elapsed length, capped at each baseline's own length, and the actual windows are disclosed. | Comparing a Tuesday with a full previous week would be misleading; the cap prevents a 31-day March from spilling into a 28-day February, and disclosure prevents a mismatched delta from looking equal-length. |
| D-18 | A baseline with no data shows "no data", not a 0% delta. | Avoids inventing performance where none was recorded. |
| D-19 | Streak breaks on any empty or imperfect calendar day; today is exempt while in progress. | Honest consistency metric that does not punish an unfinished today. |
| D-20 | Streak is contextual: current for periods including today, as of period end for past periods. | Keeps the metric relevant to the period being viewed. |
| D-21 | Trend granularity is day for week/month, week for quarter, month for year; bars with text equivalents. | Keeps charts readable and accessible at every span. |
| D-22 | Today is labeled in progress and counts as pending. | The user's explicit choice; pending today is not failure. |
| D-23 | No CSV export, no overdue panel, no rolling presets. | Explicit non-goals from the interview; keeps the module read-only and date-scoped. |
| D-24 | Week periods are full Monday–Sunday; evaluation runs through today, and future days are shown and counted only as planned ahead. | Resolves the FR-005/FR-006 contradiction and keeps the week definition consistent with the other calendar periods. |
| D-25 | A real category named "Uncategorized" merges into the synthetic bucket, with an accessible footnote. | Keeps the breakdown complete without duplicating a confusing label; disclosure preserves transparency. |
| D-26 | Planned-date adherence is the accepted definition of performance for this release. | The schema has no completion timestamp; adding one is a separate migration and feature. |
| D-27 | One whole-history `SCAN` per report request; the streak is exact and is not capped. | The global streak can extend before the selected period, so a windowed read would need a second read plus an arbitrary cap; the single-user keyspace is small. |
| D-28 | Extend `TodoRepository` with `list_all() -> Result<Vec<Todo>, RepositoryError>`; do not add a second repository. | The read belongs to TODOs, the memory mock stays singular, and `AppState` does not change. |
| D-29 | `SCAN` uses an explicit `COUNT 500` and `HGETALL` runs in pipelined batches of 256 with key deduplication. | The default `SCAN` count of 10 would cost hundreds of round trips; pipelining cuts thousands of fetches to tens. |
| D-30 | The reporting service is a pure function `build(period, reference, today, &[Todo]) -> Report`; the controller owns I/O. | Every Section 4 rule is testable without Redis or a clock, and the MVC boundary stays intact. |
| D-31 | The trend is a server-rendered SVG built by one renderer and offered as a downloadable SVG with a summary caption and `<title>`/`<desc>`. | One code path keeps screen and file identical; SVG is vector, printable, dependency-free, and needs no client JavaScript. |
| D-32 | "No data export" replaces "no export": the chart image download is in scope, CSV/PDF/dumps and public links are not. | Resolves the contradiction between the export non-goal and the downloadable chart without turning the feature into a reporting export tool. |
| D-33 | A failed Redis read returns an accessible 503 page with a retry link; it never renders zeros. | Silent zeros would turn an outage into a false performance report. |
| D-34 | No cache; every page and download recomputes from the current state. | At ~6,500 hashes the scan is a few milliseconds; invalidation would add risk for no user-visible gain. |
| D-35 | The chart draws only dates, counts, and rates; no TODO description or category text. | Avoids embedding arbitrary user text in a downloaded XML file and keeps the image legible. |

---

## 12. Open Questions (non-blocking)

1. **Streak display when it is zero**: show "0 days" or a neutral "No active streak"? Proposed: "0 days" with the rule note, to stay consistent with the numeric summary.
2. **Comparison delta formatting**: show "+12 pts" / "−5 pts" or "12 percentage points"? Proposed: "12 pts" with an accessible full-text equivalent. Cosmetic; decide during UI implementation.

---

## 13. Success Criteria

- **SC-001**: For a seeded data set, 100% of displayed totals, completed, pending, active days, perfect days, category figures, weekday figures, comparisons, and streak values match the raw Redis hashes under the Section 4 rules.
- **SC-002**: Week, month, quarter, and year boundaries are correct in 100% of tested cases, including Monday/Sunday week edges, quarter edges, year edges, and leap day.
- **SC-003**: Future-dated TODOs never reduce the completion rate for a partially elapsed period.
- **SC-004**: A year report with both baselines renders in ≤ 350 ms on the Pi with about 6,500 hashes.
- **SC-005**: Empty periods, future-only periods, empty baselines, and invalid dates never produce an error page; each shows a clear, accessible state.
- **SC-006**: The page is keyboard-operable and readable at 360 px, with no horizontal scrolling and no color-only meaning.
- **SC-007**: 100% of the metric rules in Section 4 are covered by automated tests.
- **SC-008**: The user can answer "how did this period go, am I improving, and where did my effort go?" within 10 seconds of opening the page.
- **SC-009**: Comparison deltas use the same elapsed length where the baseline is long enough; when it is shorter, the full baseline is used and the actual windows are disclosed in 100% of tested cases.
- **SC-010**: A real category named "Uncategorized" is merged into the synthetic bucket and disclosed in 100% of cases.
- **SC-011**: A current-week report shows all seven days and counts future TODOs only as planned ahead in 100% of cases.
- **SC-012**: The trend SVG download is a valid, self-contained image with the period label, completion rate, `<title>`, and `<desc>`, served with `image/svg+xml` and an attachment filename, in 100% of tested periods.
- **SC-013**: A data-store failure produces the documented 503 page with a retry link, never zeros or a panic, in 100% of injected-failure tests.

---

## 14. Development Estimate

**Estimated effort: 575 minutes** for the full agreed scope (week/month/quarter/year, category breakdown, trend with downloadable SVG, weekday pattern, dual comparison, streak, accessibility, docs, UAT). Requirements, Product Owner, and architect specification time are excluded.

| Work item | Minutes |
| :-- | --: |
| Repository whole-history read (`SCAN` + pipelined `HGETALL`, dedupe, error type, memory repo) and tests | 70 |
| Reporting service: period/quarter resolution, metrics, comparison windows, streak, weekday pattern, trend buckets, tests | 165 |
| Controller, two routes, normalization, invalid-date handling, HTMX/full-page split, 503 page | 45 |
| Reports view: period form, summary card (including streak), comparison and category tables, detail table, responsive/a11y | 100 |
| Trend: server-rendered SVG, text-equivalent table, download endpoint and headers, tests | 85 |
| Empty, future-only, and invalid states | 25 |
| Nav integration, active state, URL/HTMX behavior | 25 |
| Docs (README, AGENTS, technical notes) and manual UAT (macOS + Pi happy path) | 60 |
| **Total** | **575** |

Delta from the earlier 500-minute estimate: **+75 minutes**, covering the pipelined and fallible history read (+25), the 503 path and second route (+15), the SVG chart and its export (+30), and the extra documentation/UAT (+5). No P2/P3 deferral: the user chose the full scope. CSV/PDF data export, overdue analysis, day mode, and custom ranges remain excluded; the chart image download is included.

---

## 15. Definition of Done for the Feature

- [ ] All five user stories' acceptance scenarios pass on macOS; happy path verified on the Pi.
- [ ] `cargo fmt`, `cargo clippy` (no warnings), `cargo test`, and the release build are green.
- [ ] Cross-compilation for `arm-unknown-linux-gnueabihf` succeeds.
- [ ] Metric, period-boundary, comparison, streak, and bucket rules in Section 4 have automated tests.
- [ ] Week-default full-period display, comparison-window disclosure, and the "Uncategorized" merge have automated tests.
- [ ] The whole-history read is tested for key parsing, deduplication, batching, and error propagation; no live Redis is required for `cargo test`.
- [ ] The SVG download is tested for its content type, attachment filename, `<title>`/`<desc>`, summary caption, and absence of TODO text.
- [ ] The 503 path is tested with an injected repository failure and renders the retry link.
- [ ] No new crate was added; the stack remains Axum, Tokio, redis, chrono, and async-trait.
- [ ] Single stylesheet, no inline styles, no per-page scripts, no chart library, no client-side chart code.
- [ ] `tailwind.css` and `static/styles.css` were not regenerated; the documented build note in Section 7.9 was respected.
- [ ] README and AGENTS.md updated with both routes, periods, comparison rule, streak rule, chart-export rule, and manual test steps.
- [ ] Accessibility and 360 px checks completed.
- [ ] No 5xx for missing/unknown periods, malformed dates, empty periods, future-only periods, or empty baselines; the only 5xx is the documented 503 page.

---

## 16. Implementation Document — Report Time Window Placement (UI/UX)

**Date**: 2026-12-05  
**Author role**: Sr Software Architect  
**Status**: Proposed (implementation-ready)  
**Related feature**: 005 Reporting Module  
**Triggered by**: User request — "I want to see the time window either in the summary section or beside the View report button."

### 16.1 Recommendation (selected)

**Place the selected report time window in the Summary section (primary location), directly under the “Summary” heading and above the metrics grid. Do not place it beside the “View report” button.**

This is the first UI/UX recommendation and is the chosen option for implementation.

#### Rationale

| Criterion | Summary section (selected) | Beside “View report” button (rejected) |
| :-- | :-- | :-- |
| Meaning/context | Keeps the window next to the numbers it qualifies (rate, planned/completed/pending, streak). Users interpret metrics in the same visual block. | Separates context (form) from results (summary), forcing eye travel back to controls. |
| Post-action visibility | Remains visible after period changes/HTMX swaps because users scan the results card first. | Easy to miss once attention moves to metrics; feels like control metadata, not report metadata. |
| Mobile (360 px) | Summary header has room to stack a metadata line without crowding controls. | The form row (`label + select + hidden date + button`) is already tight; a date range will wrap awkwardly and compete with the primary action. |
| Information hierarchy | The form is the control; Summary is the report focal result. The resolved window is part of the result. | Treats the window as a button annotation rather than report scope. |
| Accessibility/scanability | Read in logical reading order before metrics; announced in context of the Summary region. | Can be skipped when keyboard/screen-reader users jump to the summary region. |

**Optional secondary (not required):** a compact confirmation line under the form (e.g. `Showing: Week, 2026-11-30–2026-12-06`) may be added later, but it must not replace the Summary placement. If only one location is implemented, implement Summary.

### 16.2 Scope

In scope:
- Render the selected period time window in the report Summary section.
- Keep the existing period form behavior unchanged (GET `/reports`, HTMX fragment swap, `period` + `date` inputs).
- Ensure the window is visible in both full-page and HTMX body-fragment renders (both use `render_body`/`render_summary`).
- Add/adjust view tests and CSS in the single stylesheet.

Out of scope:
- Moving or duplicating the window beside the “View report” button.
- Changing period resolution rules, comparison windows, trend buckets, or service/model calculations.
- Adding a date-range picker or custom range (non-goal remains in force).
- New crates, client-side JS, or per-page styles.

### 16.3 UX / Content Specification

#### What to display

Display the **selected report window** (the resolved period window shown by the report), not only the reference date.

- **Label:** period name (`Week` / `Month` / `Quarter` / `Year`).
- **Range:** `window.start` to `window.end` in ISO date format `YYYY-MM-DD` (consistent with existing app date formatting and unambiguous).
- **Example:** `Week · 2026-11-30 to 2026-12-06`

Notes:
- This is the selected calendar window (D-24/F R-005): for the current week it includes all seven Monday–Sunday days; existing notices already explain “today in progress” / future-only / planned-ahead semantics. The window line does not replace those notices.
- Do not show “evaluated through today” as a replacement for the window; the full selected window is what the user asked to see. Elapsed/future handling remains explained by existing summary/notice copy.

#### Placement and layout

Inside the Summary section (`<section class="report-summary" aria-labelledby="summary-heading">`):

1. `<h2 id="summary-heading">Summary</h2>`
2. **New window metadata line** (new element)
3. Existing `<dl class="report-summary-grid">...</dl>`

Visual treatment:
- Muted, secondary text (`--color-muted`), smaller than metric values and slightly smaller/same as body text.
- Clear label/value reading order; no color-only meaning.
- Sits on its own line (block) so it wraps naturally at 360 px.
- No extra card/border; it is metadata for the existing Summary card.

### 16.4 Markup / Accessibility Specification

Recommended markup:

```html
<section class="report-summary" aria-labelledby="summary-heading">
  <h2 id="summary-heading">Summary</h2>
  <p class="report-window">
    <span class="report-window-label">Time window</span>:
    <span class="report-window-period">Week</span>
    <span aria-hidden="true">·</span>
    <time datetime="2026-11-30">2026-11-30</time>
    <span aria-hidden="true">to</span>
    <time datetime="2026-12-06">2026-12-06</time>
  </p>
  <dl class="report-summary-grid">...</dl>
</section>
```

Accessibility requirements:
- Use semantic `<time datetime="YYYY-MM-DD">` for both dates.
- Keep text readable in plain linear order (“Time window: Week 2026-11-30 to 2026-12-06”).
- Decorative separators (`·`, `to` visual spacing) must not create confusing screen-reader output; if punctuation is used, keep it simple and textual.
- Do not rely on color alone.
- No new keyboard interaction is introduced (content is static text).
- The element must be present in the HTMX fragment response because `#report-body` is swapped.

Responsive requirement:
- At 360 px width the line wraps without horizontal scrolling and without pushing layout past the viewport.
- The form remains usable and the “View report” button keeps its existing placement/behavior.

### 16.5 Implementation (MVC)

#### Files to change

| File | Change |
| :-- | :-- |
| `src/views/report_view.rs` | Add time-window markup in `render_summary(report: &Report)` (primary). Use existing `escape()` for any string values; dates come from `chrono::NaiveDate` formatting. No I/O. |
| `static/styles.css` | Add minimal styles for `.report-window` (and optional child classes) in the existing Reports section of the single stylesheet. No inline styles, no new stylesheet. |
| `src/views/report_view.rs` (tests) or controller/view test location used by project | Add/extend tests asserting the window is rendered with correct period + start/end dates. |

Files not expected to change:
- `src/controllers/report_controller.rs` (no new data needed; `Report` already contains `period` and `window`).
- `src/services/report_service.rs` / `src/models/report.rs` (data already present).
- `src/main.rs` routes.

#### View change (exact intent)

In `render_summary`, compute:

```rust
let window_text = format!(
    "{} to {}",
    report.window.start.format("%Y-%m-%d"),
    report.window.end.format("%Y-%m-%d")
);
```

Render a metadata line before the `<dl>`:

```html
<p class="report-window">
  <span class="report-window-label">Time window</span>:
  <span class="report-window-period">{period}</span>
  <span aria-hidden="true"> · </span>
  <time datetime="{start_iso}">{start_iso}</time>
  <span> to </span>
  <time datetime="{end_iso}">{end_iso}</time>
</p>
```

(Exact spacing/punctuation may be simplified, but the semantic `<time>` elements and visible start/end dates are required.)

#### CSS (single stylesheet)

Add near existing report styles:

```css
.report-window { margin: 0 0 1rem; color: var(--color-muted); font-size: 0.95rem; }
.report-window-label { font-weight: 600; color: var(--color-text); }
.report-window-period { font-weight: 600; }
```

Use existing tokens only (`--color-muted`, `--color-text`, spacing variables). No new color tokens.

### 16.6 Test Plan

Automated (view/unit):
- `render_summary`/`render_body` output contains `class="report-window"`.
- Output contains the selected period label and both window dates.
- Output contains `<time datetime="YYYY-MM-DD">` for start and end.
- A week report for reference `2026-12-03` shows `2026-11-30` to `2026-12-06` (matches D-24/period resolver).
- HTMX fragment path (`render_body`) includes the window (covered by using `render_summary`).

Manual (macOS, then Pi happy path):
- Open `/reports?period=week&date=2026-12-03`: Summary shows the week window.
- Change period to month/quarter/year and submit: window updates to the selected period.
- Confirm with keyboard-only navigation and 360 px viewport: no horizontal scroll, window readable.
- Confirm HTMX period change (if enabled in UI) updates the Summary window without full-page reload.

### 16.7 Acceptance Criteria

- [ ] The report Summary section displays the selected time window for the current report.
- [ ] The window shows period + start date + end date, with both dates as semantic `<time>` elements.
- [ ] The window appears under the “Summary” heading and above the metrics grid (not beside the “View report” button).
- [ ] The window is correct for week/month/quarter/year and updates when period/date changes.
- [ ] The window is present in full-page and HTMX fragment responses.
- [ ] Layout remains readable at 360 px with no horizontal scroll; no color-only meaning.
- [ ] `cargo fmt`, `cargo clippy -- -D warnings`, and `cargo test` pass.

### 16.8 Risks / Notes

- **Low risk**: view-only change using data already present in `Report`.
- **Consistency**: use the same ISO date format already used by the report form/download links (`YYYY-MM-DD`) to avoid locale ambiguity.
- **Do not duplicate confusion**: keep the single authoritative window in Summary; avoid adding a competing format near the button.
