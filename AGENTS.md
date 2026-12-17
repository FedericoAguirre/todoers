# AGENTS.md — Todoers app

Source of truth for AI agents and developers working on the Todoers app.

## 1\. System overview

- **What it is:** a single-user TODO application. One day at a time: pick a day in the calendar, manage that day's TODOs (description, priority 1–6, category, `is_done`), and track progress.  
- **Stack:** Rust \+ Axum, server-side rendered frontend, HTMX, Tailwind, Redis (unauthenticated). No client-side router, no SPA framework.  
- **Dev machine:** macOS, MacBook Pro M3. Development Redis runs in Docker (`docker compose up -d redis`): Redis 6.2 pinned, `127.0.0.1:6379` localhost-only, Database 1, data in the named volume `todoers_redis-data`.  
- **Production server:** Raspberry Pi 2 Model B, Raspbian 11 (bullseye) armv6l, 32-bit, kernel 6.1.21+. Local system Redis 6.2.6 on the default port, Database 0. Deploy with `scripts/deploy.sh` (cross-compile, `scp` to the Pi's `$HOME`, systemd service install/update + restart), driven by a git-ignored `.env` (template: `.env.example`). A GitHub workflow cross-compiles for Raspberry Pi and x86\_64. Docker is development-only and never part of the deployed artifact.  

## 2\. Architecture — non-negotiable

- **Strict MVC at all times**, including a dedicated data-access layer. No Redis call from a controller or a template. Flow: `Route (Axum handler) → Controller → Service → Repository (Redis) → Template`.

- **Server-side rendering \+ HTMX.** Pages are rendered on the server. HTMX is used only for partial updates (autosave, toggle `is_done`, gadget refresh, clone). Never introduce a client-side router.

- **Routes:**

| Route | Purpose |
| :---- | :---- |
| `GET /` | Todos page (default landing page) |
| `GET /categories` | Categories page |
| `GET /reports` | Reports page; returns the report body fragment when `hx-request` is present |
| `GET /reports/trend.svg` | Downloadable trend chart, served as an SVG attachment |
| `GET /import` | Import page |
| `POST /import` | Import 1–3 Markdown files from the web page; HTMX appends the per-file summary |
| `POST /api/import` | Same import service as the page, returning a JSON summary for the REST API |
| `GET /todos/export.csv` | Export the TODOs of a date range as a CSV download (the Export page's form) |
| `GET /export` | Export page with the date-range form |
| `GET /api/todos/export` | Same export service, returning the CSV or a JSON error |
| `POST /todos/clone` | Clone the selected day's TODOs to a target date; re-renders the Todos view for the target date |
| HTMX fragments | Autosave field edits (description, category, `time_minutes`), `is_done` toggle, progress gadget refresh, report period/date change, import result append |

- **Navigation:** one shared layout partial with the menu (`Todos`, `Categories`, `Reports`, `Import`, `Export`), rendered on every page, active entry highlighted. `Todos` is first and is the default landing page.

- **New crates must be fully justified.** Prefer the standard library and what is already in the project. A new dependency needs a one-line reason recorded in the PR (what it does, why nothing in the tree already does it). **Approved:** `tower-http` (015-07) — HTTP response compression via `CompressionLayer` (gzip/deflate/br, pure Rust); nothing else in the tree compresses HTTP responses. Justification recorded in `ai/features/015_performance/015-07-http-compression-tower-http.md`; constitution PATCH 1.0.1.

- **Every new feature ships with its own accessible form** in the app. No feature without a UI form; no hidden-only API behavior.

## 3\. Data model — Redis conventions

- **TODO — Redis Hash**, key `todo:YYYYMMDD:priority:N`: `date` (YYYY-MM-DD), `todo` (string), `priority` (int, 1–6 by default, increments by 1 when more than 6 are added), `is_done` (bool, default `false`), `weekday` (int, 1–7 starting Monday), `category` (optional string, default empty), `time_minutes` (int, self-reported minutes dedicated to the task, default `0`, capped at `10080` = one week).  
- **Category — Redis Set**, key `category:list`. Unique by construction, e.g. `SADD category:list "Wellness", "Work", "Education", "Familiar", "Personal", "Alternative", "Other"`.  
- **Rules:**  
  - Autosave: description/category edits persist immediately on change.  
  - **`time_minutes` (017):** a self-reported integer of minutes dedicated to the task, stored on every TODO hash and editable at any time (done or not). `0` is the default; empty input means `0`; valid values are whole numbers `0..=10080`. Invalid input writes nothing, keeps the previous value and shows the standard error notice. Editing minutes never changes description, category, priority or `is_done`; toggling done never changes minutes. Each TODO row reads **priority, description, category, done, minutes** in that order; `0` renders as `0` in the minutes input. `MemoryTodoRepository` mirrors the same model.  
  - **`time_minutes` backfill:** a one-time startup migration writes `time_minutes = 0` onto every TODO hash that lacks the field, then sets the marker key `todo:time_minutes:backfill` (string `1`). Existing values are never overwritten, so a crash before the marker only re-runs a safe migration. Reads also tolerate a missing field as `0`. Redis does the scan with `SCAN` + pipelined `HGETALL` and writes with pipelined `HSET` batches of 256 (015-05); the marker does not collide with `todo:*:priority:*`.  
  - **Clone/import zero minutes:** a cloned TODO is a new occurrence and an imported TODO starts fresh, so both are constructed with `time_minutes = 0` regardless of the source. The zeroing lives in the clone and import services, never in the repository. Export still carries the column for analysis.  
  - Empty rows are allowed, but a day must have at least one TODO recorded.  
  - The category dropdown on the Todos page always reads from `category:list` on render, so categories created on the Categories page are available immediately. The Todos page keeps the dropdown only — category creation/maintenance lives on the Categories page.  
  - **Clone:** copies description, priority, category; recomputes `weekday` from the target date; forces `is_done = false` and `time_minutes = 0`. Source day untouched. If the target date already has TODOs, append after the highest existing priority (never overwrite). Cloning is not deduplicated — running it twice creates two copies; the UI confirms count \+ source and target dates. After cloning, the calendar selection follows the target date. The source is always the **selected** day (past, today or planned): the form wording and the confirmation message name the source date explicitly so it is never mistaken for "today" (decided 2026-12-07, 014).  
  - **Import:** accepts 1–3 UTF-8 `.md`/`.markdown` monthly files (`# TODOS YYYYMM`; `## YYYYMMDD - Weekday`; `- [ ] N. Description | Category`, with `[x]`/`[X]` for done). The day-heading date is authoritative and `weekday` is recomputed (Monday = 1); a Spanish weekday-name mismatch is a warning. Priorities are positive and unique per date, and are preserved even when non-contiguous. A malformed file is rejected with line-level errors and writes nothing; valid files in the same request still import. Import is **day-scoped**: each imported date replaces that date's TODOs (`delete_for_date` then write), dates absent from the upload are untouched, and re-importing the same file is idempotent. Non-empty categories are added to `category:list` case-insensitively. The page and `POST /api/import` share one parser and one service. Imported TODOs always carry `time_minutes = 0`; the Markdown format has no minutes column to preserve.
  - **Export:** a dedicated **Export** page (`GET /export`, `export_view.rs`) with its own nav entry holds the date-range GET form; the Import page keeps only the import form. `GET /todos/export.csv` (Export page form) and `GET /api/todos/export` share one pure service (`export_service`) and one range validation. A missing end date defaults to today; a missing start date, an invalid date or an inverted range is a 400 (web notice page / JSON error code). The CSV is UTF-8 without BOM, `text/csv; charset=utf-8`, `Content-Disposition: attachment; filename="todos_YYYYMMDD_YYYYMMDD.csv"` (always both dates), header `key,date,weekday,priority,description,category,is_done,time_minutes`, one row per TODO ordered by date then priority, fields escaped per RFC 4180. Empty range: web notice, API `404 {"error":"no_todos_in_range"}`. Store failure: web 503 retry page, API 503 JSON. No range length limit. Read with `list_all` and filter in the service; no new repository method, no index, no cache. No authentication: same access model as the rest of the app.  
  - **Reports are read-only and scan-based:** one `SCAN` pass (`COUNT 500`, pattern `todo:*:priority:*`) followed by pipelined `HGETALL` batches; never `KEYS`, never one round trip per key, no index. The service filters periods in memory. Reports never write to Redis.  
  - **Reports history cache (decided 2026-12-08, 015-06):** `CachedTodoRepository` wraps the Redis repository in `AppState` and holds at most one `list_all()` result, shared by the reports page, the trend SVG and the CSV export. Every successful TODO write through the trait — `save`, `save_many`, `set_done`, `delete_for_date`, and every operation built on them (clone, import) — clears it; a failed write does not. No TTL: correctness comes from invalidation. The app is single-user and single-process, so an in-process cache is sound. A failed scan is never cached and the 503 behaviour is unchanged. Day reads are never cached; no per-period or per-date caching.  
  - **Day reads are pipelined too:** `list_for_date` scans the day's keys (`COUNT 100`) and fetches hashes with pipelined `HGETALL` batches of 256, validating keys and deduplicating first. `list_for_date` keeps its tolerant contract (a failed scan or hash read yields an empty result); only `list_all` surfaces `RepositoryError`.  
  - **Bulk writes are pipelined (decided 2026-12-08, 015-05):** `save_many` on `TodoRepository` writes many TODOs in pipelined `HSET` batches of at most 256, mirroring the read batches. `clone_day` uses one `save_many` for the whole clone; import uses one per date after `delete_for_date`. An empty slice is a no-op; on the first failing batch it returns `Err` and the caller aborts as before. A pipeline is not atomic — a failed batch may have written part of its keys. The single `save` stays for single writes; no pool, no schema change.  
  - **The connection holder is a `ConnectionManager`:** `redis_client::connect` returns `redis::aio::ConnectionManager` and both Redis repositories hold it, cloning it per call (Arc-backed, exactly like the old `MultiplexedConnection`). Never hold a bare connection again. Enabled the existing `connection-manager` feature of the `redis` crate; it adds no new direct dependency.  
- **Decided (2026-12-05):** Redis reconnect robustness lives in the connection holder. The configured database is encoded in the Redis client (`ConnectionInfo::redis.db`), not sent as a one-off `SELECT`, so it is re-selected after every reconnect. Startup issues an explicit `PING` so an unreachable Redis still aborts the process. The manager caps each command at two bounded connection attempts (one short retry, 2 s timeout per attempt) so requests fail within seconds while Redis is down instead of hanging; the next request retries the reconnect. Failures surface as errors (`list_all` → `RepositoryError`, writes → `Err`), and `list_for_date` keeps its tolerant empty result. No pool, no Sentinel/Cluster, no repository trait changes.  
  - **No completion timestamp:** a TODO stores its planned `date` and `is_done` only, so reports measure planned-date adherence. Completion-time analytics need their own feature and migration.  
- **Decided (2026-11-29):** the Redis database index is configured **per environment via environment variable** (`REDIS_URL` / `REDIS_DB`) — Database 1 in development (local Docker Redis at 127.0.0.1:6379), Database 0 is production Redis. One configuration value, no hard-coded index per module.  
- **Decided (2026-12-05):** development Redis runs **locally in Docker** (`docker-compose.yml` at the repository root, `redis:6.2-alpine` pinned to match the Pi's 6.2.6). Start with `docker compose up -d redis`, stop with `docker compose stop redis` (data kept), and reset with `docker compose down -v` — which deletes every local TODO and category. The port is bound to `127.0.0.1` only because Redis is unauthenticated. Switching between the Docker Redis and the Pi Redis uses only `REDIS_URL` / `REDIS_DB`; no repository, controller, or template code may depend on which one is running.  
- **Decided (2026-11-29):** deleting a category is **blocked while any TODO uses that category**. The Categories page shows a message explaining why it cannot be deleted. No cascade, no silent clearing — the user must reassign or remove those TODOs first.

## 4\. Design guide

- **One main stylesheet** for all CSS/Tailwind. No per-page stylesheets, no inline `<style>` blocks.  
- **Assets:** embedded in the binary and served with `Cache-Control: immutable`; every asset URL in the layout carries a compile-time content fingerprint (`?v=…`, FNV-1a over the embedded bytes). Never link an unversioned `/static/...` URL — a changed asset must get a new URL or browsers keep the stale bytes.  
- **Minimalist, striking design** (the progress gadget sets the tone): generous whitespace, one bold accent color, one focal element per view (the gadget's completion percentage). Define accent tokens once in the main stylesheet and reuse them; do not invent new colors per page.  
- **Progress gadget** (Todos screen, in the day toolbar left of the day navigation — decided 2026-12-06, relocated from above the list so the TODOs fit without scrolling): total, completed, pending \+ a progress ring/bar with percentage, scaled down by toolbar-scoped CSS while keeping the same partial, ids and `aria-live` body. Counts are computed server-side from the day's hashes and rendered as a reusable partial. Toggling `is_done` re-renders the gadget via HTMX out-of-band swap. The gadget is read-only — no editing controls inside it. Empty day: zero totals, empty progress state, no error.  
- **Responsive \+ WCAG on every form and page:** labels on all inputs, visible focus states, keyboard-operable controls, sufficient contrast, meaningful `aria` where the visual alone carries meaning (progress ring, checkboxes). Test at 360 px width and with keyboard only before marking a page done.  
- **JavaScript:** own module/folder, reusable wherever possible. No inline `onclick` handlers in templates; no duplicated per-page scripts.
- **Charts:** server-rendered inline SVG from one view module, styled with the existing tokens. No chart library and no client-side chart code. A chart may be offered as a downloadable standalone SVG, but that file must be self-contained (no scripts, no external references, no TODO descriptions), served as an image attachment with `nosniff`. The CSV TODO export is a data export served from the Import page and the REST API; PDF/Excel exports and scheduled exports remain out of scope.

### Accessibility — native HTML first

- Prefer native HTML elements with built-in semantics and ARIA behavior (`<dialog>` for modals, `<input type="date">` for date pickers, `<nav>` with real links for navigation, `<details>` for disclosures). They carry the ARIA patterns (focus management, keyboard support, screen-reader announcements) for free, with no dependency.  
- Use ARIA attributes and the WAI-ARIA APG patterns only when no native element covers the need, and follow the APG pattern exactly (keyboard interaction, focus, roles and states).  
- Do **not** introduce Headless UI or Radix: both require React (Headless UI also Vue) and this stack is server-rendered HTML \+ HTMX with no JS framework. Adding one would mean adopting a whole framework just for components. Any exception needs explicit approval and a written justification.

## 5\. Development workflow

1. Start the development Redis with `docker compose up -d redis` (Database 1, 127.0.0.1:6379), export `REDIS_URL=redis://127.0.0.1:6379` and `REDIS_DB=1`, then `cargo run`. Verify the Todos page renders with 6 default rows for today.  
2. Implement one user story at a time, in spec order: core single page → split pages \+ menu → clone → gadget → reports.  
3. Keep a change small and shippable: route \+ service \+ repository \+ template  
   + test, then move on. Do not stack unrelated stories in one change.  
4. Before pushing: `cargo fmt`, `cargo clippy`, `cargo test`, and a manual pass of the story's acceptance criteria (§7).  
5. Cross-compile check: the GitHub workflow builds for Pi (armv6l) and x86\_64. A change that builds on macOS but breaks the Pi target is not done.  
6. Deploy: run `scripts/deploy.sh` (reads `.env`; builds the armv6l binary — or downloads the CI artifact with `--from-ci` — `scp`s it to the Pi's `$HOME`, installs/updates the `todoers` systemd service via `scripts/pi/install-service.sh`, restarts it and health-checks `/health`), then smoke-test `GET /` plus one autosave edit against the Pi's Redis. See README → "Raspberry Pi / Service Deployment". The helper keeps the previous binary at `/usr/local/bin/todoers.prev` for rollback.

## 6\. Testing

- **Automated:** unit tests for the repository layer (key formats, clone priority appending, `is_done` default, category Set uniqueness); handler tests for each route and HTMX fragment (status \+ fragment content).  
- **Manual / user testing (UAT):** walk the acceptance criteria of the story under test (§7) on macOS first, then repeat the happy path on the Pi — the Pi is 32-bit armv6l and is where regressions hide.  
- **Seed data for UAT:** a script or endpoint that seeds one day with 6 TODOs (mixed done/pending, mixed categories) and a few categories, so a tester starts from a known state in seconds. Never seed against the Pi's production database.  
- **Regression rule:** a bug found in UAT gets a failing test first, then the fix. No fix without the test.

## 7\. Acceptance checklists (from the spec — run these before calling a story done)

- **Split pages \+ menu:** menu on every page (`Todos`, `Categories`); `/` is the landing page; Todos page has no category management controls; Categories page has no TODO editing controls; switching pages loses no state; active menu entry highlighted.  
- **Clone:** "Clone day" control only when the day has TODOs; date picker validates YYYY-MM-DD; clones copy description/priority/category with `is_done = false` and `time_minutes = 0`; source unchanged; target collisions append, never overwrite; empty day cannot be cloned; after cloning, the screen shows the target date and its cloned TODOs; the form and confirmation name the selected day as the source explicitly (past, today or planned — never implicitly today).  
- **Minutes:** each TODO row reads priority, description, category, done and minutes in that order (minutes last); the minutes cell is a compact number input with a visible `min` label and the accessible label names the task; `0` renders as `0`; valid values `0..=10080` autosave on change and reload persists them; empty stores `0`; invalid input (negative, decimal, text, over cap) writes nothing, keeps the previous value and shows the error notice; editing minutes preserves description/category/priority/done; toggling done preserves minutes; the gadget and counts are unaffected; keyboard-only use works and the row fits at 360 px.  
- **Gadget:** shows total/completed/pending \+ percentage visual; updates immediately on toggle without full reload; empty day shows zeros, no error; read-only.  
- **Reports:** menu entry active on `/reports`; week/month/quarter/year resolve to the documented calendar windows; the period selector and date picker default to the current week and today, and any selected date resolves the whole period containing it (older periods included) with the report refreshing via HTMX; today is counted in the rate and exempted from the streak while in progress; both baselines are disclosed with their actual windows; the trend has a text equivalent and a working SVG download for the selected period and date; a store failure shows the 503 page, never zeros.
- **Import:** menu entry active on `/import`; 1–3 files accepted, 4 refused; each file's status, month, day/TODO counts, categories added, warnings and errors are visible and the processed files stay listed in the current view; malformed file rejected with line numbers and writes nothing; valid files in the same request still import; imported dates replace stored TODOs while other dates stay untouched; weekday mismatches warn; categories appear immediately; the REST API returns the documented JSON for success, partial and request errors; keyboard-only use works at 360 px.
- **Export:** menu entry active on `/export`; the Export page holds the date-range GET form and the Import page has no export form; a valid range downloads `todos_YYYYMMDD_YYYYMMDD.csv` as `text/csv; charset=utf-8` with the header row (`key,date,weekday,priority,description,category,is_done,time_minutes`) and RFC 4180 escaping, ordered by date then priority; a missing end defaults to today; missing start / invalid date / inverted range return 400 (web notice page, API JSON); an empty range shows a web notice and the API returns 404 `no_todos_in_range`; a store failure returns the 503 retry page (web) and JSON (API); keyboard-only use works at 360 px.
- **Local Redis in Docker:** `docker compose up -d redis` starts a Redis 6.2 container reachable only on `127.0.0.1:6379`; the app runs with `REDIS_URL=redis://127.0.0.1:6379` and `REDIS_DB=1` and behaves exactly as before, with no code change; data survives `docker compose restart redis` and `docker compose down`; `docker compose down -v` erases it; the Pi deployment, its Redis 6.2.6 and Database 0 are untouched.
- **Raspberry Pi deploy:** README has a "Raspberry Pi / Service Deployment" section with installation and update instructions; `scripts/deploy.sh` builds the armv6l binary, `scp`s it to the Pi's `$HOME`, updates/restarts the `todoers` systemd service and health-checks `/health`; `--from-ci` downloads the `todoers-armv6l` artifact from the latest successful `release.yml` run (or a specific `--run-id`) and deploys it without a local build; `scripts/pi/install-service.sh` is idempotent (first install and update) and keeps `/usr/local/bin/todoers.prev` for rollback; every `.env` variable is documented in the README and `.env.example` is committed while `.env` stays git-ignored; `--dry-run` prints the full plan without touching the Pi; `shellcheck` passes on both scripts.

## 8\. Definition of done

- [ ] Acceptance checklist (§7) for the story passes on macOS and the happy path passes on the Pi.  
- [ ] No new crate without a written justification.  
- [ ] Single stylesheet, no inline styles, no per-page scripts, no chart library.  
- [ ] Day and range reads use `SCAN` \+ pipelined `HGETALL`, never `KEYS`; no index or cache was added without a decision (the 015-06 reports history cache is such a decision: one shared `list_all` result, invalidated on every successful write).  
- [ ] Any downloadable chart is a self-contained server-rendered SVG; no data export was introduced.  
- [ ] `cargo fmt`, `cargo clippy` (no warnings), `cargo test` green.  
- [ ] Spec updated if behavior changed (the README.md and AGENTS.md are updated in the same change, not later).  
- [ ] AGENTS.md updated if a rule, decision, or workflow changed.
- [ ] `timing.csv` row logged per §9 and `python3 scripts/validate_timing.py` passes.
## 9\. Time logging (timing.csv)

Every story logs one row in `timing.csv` (repository root) when the work is done. The file is the project's measurement record: estimates are conventional human-team minutes, times are wall clock. Schema:

`Feature,Kind,MinutesEstimation,AIModel,Start,End,HumanReviewStart,HumanReviewEnd,SpecMisses,FixesStart,FixesEnd,Fixes,Notes`

Rules:

- **Log `Start` when work begins** (when the branch is created), not from memory at the end. `End` is when the implementation is done. `End` must be after `Start`: zero durations are invalid. If one session covers several tasks, each task gets its own real (approximate is fine) start and end.
- **`Kind`** is one of `spec`, `implementation`, `fix`, `deploy`, `docs`. Spec writing and refinement are `spec`, never mixed into an implementation row.
- **`AIModel`** comes from this closed list, exactly as written: `hy4-flash`, `deepseek-v4.1-flash`, `big-pickle`, `claude-whatsapp`, `qwen4-max`. A new model is added to this list and to `scripts/validate_timing.py` in the same change that first uses it.
- **`HumanReviewStart` / `HumanReviewEnd`** bracket the human review of the result (reading the diff, UAT, acceptance pass). Fill both or leave both empty; a rough bracket is enough — the point is separating human time from session wall clock.
- **`SpecMisses` is always filled**, `0` when there were none. Empty means "not checked" and is invalid for new rows.
- **Fixes** done in the same session go in `FixesStart` / `FixesEnd` / `Fixes` on the same row. A fix done later (another day, another PR) gets its own row with `Kind=fix` naming the feature it fixes; never edit a closed row's times.
- **Validation:** `python3 scripts/validate_timing.py` must pass. CI runs it on every push and pull request that touches `timing.csv`. Rows started before 2026-12-13 are grandfathered (warnings only): their zero durations and empty `SpecMisses` are historical fact and must not be backfilled with invented times.
