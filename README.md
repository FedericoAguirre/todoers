# todoers

A small server-side rendered daily TODO application. Five pages are reachable from the navigation menu: **Todos** (the default landing page) for picking a day, filling in up to six priority-ordered tasks, assigning categories, recording the minutes dedicated to each task and marking tasks done; **Categories** for creating, listing and deleting the shared category catalog; **Reports** for reading completion performance over a week, month, quarter or year; **Import** for loading monthly Markdown history; and **Export** for downloading a date range of TODOs as CSV. Every TODO edit is saved immediately — there is no save button.

Data lives in Redis: each TODO is a hash at `todo:YYYYMMDD:priority:N`, and the shared category catalog is the unique set `category:list`. Each TODO hash stores its description, priority, done state, weekday, category and `time_minutes` (self-reported minutes dedicated to the task, `0` by default).

## Monorepo workspace

The repository is a Cargo workspace with two independently deployable binaries over one shared contract crate:

```text
todoers/
  Cargo.toml                 # virtual workspace: members, shared deps, release profile
  crates/
    todo-domain/             # shared Todo model + CDC ChangeEvent schema v1 + stream key
  apps/
    todoers/                 # Axum + HTMX web app (the original app)
    cdc-consumer/            # reads todo:changes and sinks it into SQLite
```

Apps never depend on apps: `apps/todoers` and `apps/cdc-consumer` share only `crates/todo-domain`. The domain crate has no Axum, HTTP or Redis-client dependency. Schema changes start there so producer and consumer compile against the same types and change in the same pull request. Each app keeps its own package version, release artifact and deploy path: shipping the consumer does not redeploy the web app on the Pi, and vice versa.

Run both locally against the Docker Redis in Database 1:

```bash
docker compose up -d redis
export REDIS_URL=redis://127.0.0.1:6379
export REDIS_DB=1

cargo run --release -p todoers        # web app on http://localhost:3000
cargo run -p cdc-consumer             # CDC consumer in a second terminal
```

### CDC sink (`apps/cdc-consumer` → SQLite `todos_log`)

The consumer is the analytical sink of the change stream. The path of one TODO change:

```text
todoers web app (ChangeLogRepository decorator, feature 018)
  → XADD todo:changes                Redis Stream, event schema v1
    → XREADGROUP GROUP cdc-sqlite    at-least-once delivery
      → SqliteHandler buffer         parsed events + malformed dead letters
        → one SQLite transaction     todos_log + todos_log_dead_letter
          → XACK                     exactly the committed stream IDs
```

The consumer reads the `todo:changes` stream through the Redis consumer group `cdc-sqlite` and persists every event into SQLite (`todos_log`) in batch checkpoints. The group changed from 020's `cdc-consumer` because that group already ACKed the historical stream; `cdc-sqlite` starts at `CDC_START_ID` (default `0`) so first deployment replays the full history into the analytical store.

#### Schemas

`todos_log` holds one row per stream entry, mirroring event schema v1 plus ingestion metadata:

| Column | Type | Source |
| - | - | - |
| `stream_id` | TEXT PRIMARY KEY | Redis stream entry ID (the idempotency key) |
| `v` | INTEGER | event schema version (always `1`) |
| `ts_ms` | INTEGER | event `ts`, epoch milliseconds UTC |
| `op` | TEXT | `created` / `updated` / `completed` / `reopened` / `deleted` / `baseline` |
| `todo_id` | INTEGER | stable TODO id |
| `date` | TEXT | planned date `YYYY-MM-DD` |
| `priority` | INTEGER | priority after the change |
| `todo` | TEXT | description after the change |
| `category` | TEXT | category after the change |
| `is_done` | INTEGER | `0` / `1` |
| `time_minutes` | INTEGER | `0..=10080`, exactly as emitted |
| `cloned_from` | INTEGER NULL | source TODO id for clone events, else NULL |
| `source` | TEXT | `app` / `clone` / `import` |
| `ingested_at_ms` | INTEGER | consumer wall clock at checkpoint time |

Indexes: `idx_todos_log_todo_id_ts` on `(todo_id, ts_ms)` for per-task history and `idx_todos_log_op_ts` on `(op, ts_ms)` for BI filters. There is no current-state table: state is derived from the log.

`todos_log_dead_letter` holds entries that failed schema-v1 validation, so nothing is silently dropped:

| Column | Type | Source |
| - | - | - |
| `stream_id` | TEXT PRIMARY KEY | Redis stream entry ID |
| `raw_fields` | TEXT | the entry's fields as `key=value` lines, sorted by field name |
| `reason` | TEXT | the validation error |
| `ingested_at_ms` | INTEGER | consumer wall clock at checkpoint time |

`schema_version` is a one-row table holding the current schema version (`1`). The database is opened with WAL journal mode, `synchronous=NORMAL` and a 5 s busy timeout, so a reader (a future BI tool) can read while the consumer writes; the schema is created idempotently at open (`CREATE TABLE IF NOT EXISTS`). Only SQLite 3.34.1-compatible features are used, because the Pi links its system `libsqlite3` (no `bundled`).

#### Configuration

Every setting comes from the environment and is validated at startup:

| Variable | Default | Meaning |
| - | - | - |
| `REDIS_URL` | `redis://127.0.0.1:6379` | Redis URL |
| `REDIS_DB` | `0` | Redis database index (`1` development, `0` Pi production) |
| `CDC_STREAM_KEY` | `todo:changes` | Stream key (overridable for tests) |
| `CDC_CONSUMER_NAME` | hostname | Consumer name inside group `cdc-sqlite` |
| `CDC_START_ID` | `0` | Group starting position on first creation (`0` replays all history; `$` skips history) |
| `CDC_BATCH_SIZE` | `100` | Maximum entries per `XREADGROUP` |
| `CDC_BLOCK_MS` | `5000` | `BLOCK` timeout in milliseconds |
| `CDC_SQLITE_PATH` | `~/todos_log.db` | SQLite database path (parent directory must exist; fail-fast if it cannot open) |
| `CDC_CHECKPOINT_SECS` | `10` | Checkpoint interval in seconds from the first buffered entry |
| `CDC_BATCH_MAX` | `100` | Maximum entries buffered before a size-triggered checkpoint |

`CDC_START_ID` only applies when the group is first created (`XGROUP CREATE ... MKSTREAM`); an existing group keeps its cursor. Delete the group or use a fresh stream key to change the starting position.

**At-least-once / batch checkpoint contract.** The handler buffers parsed events and malformed dead letters, then commits the buffer in one SQLite transaction when `CDC_BATCH_MAX` entries are reached, `CDC_CHECKPOINT_SECS` elapse since the first buffered entry, or on graceful shutdown. The `XACK` for exactly the committed stream IDs happens only after the commit; inserts use `INSERT OR IGNORE` on `stream_id`, so redelivery after a crash between commit and ACK is absorbed without duplicates. On startup the consumer drains its own pending entries with `XREADGROUP` history IDs (paging through the PEL with a cursor, since uncommitted entries stay pending) before reading new entries (`>`), and a checkpoint failure keeps the buffer intact, ACKs nothing, pauses new reads and retries until SQLite accepts the transaction. A malformed entry that fails schema-v1 validation is logged with its stream ID and reason and written to `todos_log_dead_letter` in the same checkpoint transaction, then ACKed with the batch, so a poison entry never blocks valid entries. Each checkpoint logs batch size, inserted vs duplicate-ignored counts, dead-lettered count and duration. Entries are processed sequentially in stream-ID order. SIGINT/SIGTERM cancels a blocking read, checkpoints the partial batch, prints final counters, and exits 0. The consumer never modifies TODO data or appends to the stream: its only Redis writes are consumer-group bookkeeping (`XGROUP` and `XACK`).

**Freshness bound.** A checkpoint fires at most `CDC_CHECKPOINT_SECS` (10 s by default) after the first buffered entry, so a reader of `todos_log` sees data up to ~10 s behind the stream. That is by design: the interval bounds analytical freshness, not correctness — correctness comes from commit-before-ACK plus idempotent inserts.

#### Run it locally

Against the development Redis in Database 1, with the database file in a directory that already exists (the consumer fails fast if it cannot open the file; the default is `~/todos_log.db`):

```bash
docker compose up -d redis
export REDIS_URL=redis://127.0.0.1:6379
export REDIS_DB=1
export CDC_SQLITE_PATH="${TMPDIR:-/tmp}/todos_log.db"   # keep it out of the repo

cargo run --release -p todoers        # terminal 1 — web app on http://localhost:3000
cargo run -p cdc-consumer             # terminal 2 — the sink
```

The first run creates group `cdc-sqlite` at `0` and replays the whole stream (one-time catch-up); later runs resume from the group's committed position. Create, edit, complete or reopen a TODO in the web app — or delete one by importing a Markdown file that replaces its day, which is the app's only deletion path — and, within one checkpoint interval, a `checkpoint batch_size=… inserted=…` line appears and the rows land in `todos_log`.

#### Operate, verify, back up, reset

```bash
# What the sink holds (read-only, safe while the consumer writes — WAL)
sqlite3 -readonly "$CDC_SQLITE_PATH" 'SELECT COUNT(*) FROM todos_log;'
sqlite3 -readonly "$CDC_SQLITE_PATH" 'SELECT op, COUNT(*) FROM todos_log GROUP BY op ORDER BY op;'
sqlite3 -readonly "$CDC_SQLITE_PATH" 'SELECT stream_id, reason FROM todos_log_dead_letter;'
sqlite3 -readonly "$CDC_SQLITE_PATH" 'SELECT version FROM schema_version;'

# What Redis holds
redis-cli -n 1 XLEN todo:changes
redis-cli -n 1 XPENDING todo:changes cdc-sqlite        # must be 0 after a checkpoint
redis-cli -n 1 XINFO GROUPS todo:changes
```

After a catch-up or a restart, `todos_log` row count equals `XLEN todo:changes` minus the rows in `todos_log_dead_letter`, and `XPENDING` is `0`.

**Backup.** WAL mode means the database is three files (`todos_log.db`, `todos_log.db-wal`, `todos_log.db-shm`). Copy `todos_log.db` together with `todos_log.db-wal` while the service is stopped, or take a consistent online copy with `sqlite3 "$CDC_SQLITE_PATH" ".backup /tmp/todos_log-backup.db"`; the `-shm` file is regenerated. No rotation or automated backup exists in this feature.

**Reset the group / force a full replay.** The group cursor is what decides what is still to be delivered; `todos_log` itself is never truncated by the consumer. To replay the whole stream into SQLite again (after a restore, or to prove idempotency):

```bash
# Pi
sudo systemctl stop cdc-consumer
redis-cli -n 0 XGROUP SETID todo:changes cdc-sqlite 0
sudo systemctl start cdc-consumer
```

Locally, stop the consumer with Ctrl-C and run the same `XGROUP SETID` against Database 1 before starting it again. Every entry is redelivered and absorbed by `INSERT OR IGNORE`, so the row count does not change (the journal shows `duplicates=` equal to the batch size). Deleting the group instead (`XGROUP DESTROY todo:changes cdc-sqlite`) makes the next start recreate it at `CDC_START_ID` — which is also how to skip history deliberately (`CDC_START_ID=$`). Deleting rows from `todos_log` by hand is the only way to lose history, and it is not a routine operation.

**Dead letters.** A malformed entry is logged as `malformed_entry stream_id=… reason=… acked=true`, stored in `todos_log_dead_letter` with its raw fields and reason, and ACKed with its batch, so it never blocks valid entries. Inspect the table before deciding anything; re-adding a corrected entry to the stream is a producer-side operation, not a consumer one.

On the Pi the consumer is a systemd service (`cdc-consumer`) installed by `scripts/deploy.sh --component cdc-consumer` into `/usr/local/bin/cdc-consumer` with unit `/etc/systemd/system/cdc-consumer.service`. It runs as the SSH user, sets `HOME`, `REDIS_URL`, `REDIS_DB=0` and `CDC_SQLITE_PATH=<service user's home>/todos_log.db` (overridable in `.env`), uses `Restart=on-failure`, and logs to the journal — `journalctl -u cdc-consumer -f` shows each `checkpoint batch_size=… inserted=…` line. See [Raspberry Pi / Service Deployment](#raspberry-pi--service-deployment) for first-deploy catch-up, row-count verification against `XLEN todo:changes`, rollback and database backup notes.

CI (`.github/workflows/ci.yml`) runs `cargo fmt --check`, workspace `cargo clippy`, workspace `cargo test`, and release builds of both binaries on every pull request. Releases (`.github/workflows/release.yml`) build each package for armv6l (Pi) and x86_64 and upload separately named artifacts: `todoers-armv6l`, `todoers-x86_64`, `cdc-consumer-armv6l`, `cdc-consumer-x86_64`. The armv6l `cdc-consumer` build links the system `libsqlite3` dynamically (`Cross.toml` installs `libsqlite3-dev:armhf` in the cross container; the workflow verifies `libsqlite3.so.0` in `readelf -d` output; the `bundled` feature is never enabled). `scripts/deploy.sh` consumes `todoers-armv6l` by default and `cdc-consumer-armv6l` with `--component cdc-consumer`.

## Tech stack

- **Language**: Rust (edition 2024)
- **Web framework**: Axum 0.8 (server-side rendered HTML), Tokio runtime
- **Storage**: Redis 6.2+ via the `redis` crate (async/Tokio), held through `redis::aio::ConnectionManager` so dropped connections and server restarts recover automatically
- **Local development Redis**: Docker Compose (`docker-compose.yml`, `redis:6.2-alpine`, localhost only); the Raspberry Pi keeps its own system Redis, and Docker is never part of the deployed artifact
- **Frontend**: HTMX 2 (vendored), Tailwind CSS (one served stylesheet, `static/styles.css`), ES modules in `static/js/`, and an SVG favicon (`static/favicon.svg`); charts are server-rendered SVG with no chart library
- **Other crates**: `chrono` (dates and Monday-based weekdays), `async-trait` (repository trait objects)
- **Deployment target**: Raspberry Pi 2 Model B (32-bit Raspbian Bullseye, armv6l); CI cross-compiles armv6l and x86_64 release binaries, and `scripts/deploy.sh` automates the service deployment (see [Raspberry Pi / Service Deployment](#raspberry-pi--service-deployment))

The data layer is the only place that talks to Redis; controllers and views never issue Redis commands. All styles live in one stylesheet, and all JavaScript lives in reusable ES modules. A day's TODOs are read with one `SCAN` pass (`COUNT 100`) plus pipelined `HGETALL` batches of 256, and Reports read the whole history with one `SCAN` pass (`COUNT 500`) plus the same pipelined batches — never `KEYS` and never one round trip per hash. For example, loading a 300-TODO day costs 5 network round trips (3 `SCAN` calls plus 2 batches) instead of 303. Bulk writes pipeline too: clone and import write through `save_many`, one pipelined `HSET` round trip per batch of 256 TODOs instead of one round trip per TODO. Reports compute every metric per request with no index; the full-history read is shared by the reports page, the trend chart and the CSV export through an in-process cache that is invalidated on every successful TODO write (no TTL). Vendored assets are embedded in the binary, served zero-copy, and cached by the browser with `Cache-Control: public, max-age=31536000, immutable`; every page links each asset with a compile-time content fingerprint (`?v=…`), so a deploy that changes the stylesheet, scripts or favicon yields a new URL and the browser cannot pair fresh HTML with stale cached assets. HTTP responses are compressed (gzip, deflate or brotli) when the client's `Accept-Encoding` offers them, via `tower-http`'s `CompressionLayer`; clients that send no such header receive the response unchanged. Category membership checks ask Redis directly with `SISMEMBER` (O(1) for the stored spelling), falling back to a case-insensitive scan so variant spellings keep matching.

## Setup

### Prerequisites

- Rust stable with edition 2024 support
- Docker (development only) for the local Redis, or any reachable Redis server (no authentication required)
- Optional: Node.js/npm only if you want to rebuild the Tailwind stylesheet

### Configure Redis

The app reads two environment variables:

| Variable | Default | Development (local Docker) | Raspberry Pi |
| - | - | - | - |
| `REDIS_URL` | `redis://127.0.0.1:6379` | `redis://127.0.0.1:6379` | `redis://127.0.0.1:6379` |
| `REDIS_DB` | `0` | `1` | `0` |

Development and the Pi differ only by `REDIS_DB` (and the host in `REDIS_URL` if Redis lives elsewhere). Nothing in the code changes between environments.

On startup the app connects to Redis and seeds the catalog with `Shopping`, `Home`, `Personal`, and `Work`, so Redis must be reachable before launch: if the connection or the startup `PING` fails, the process exits instead of starting lazily.

The data layer holds a `redis::aio::ConnectionManager`, not a bare connection, so a Redis restart or a dropped connection recovers on its own — no app restart. The database is encoded in the Redis client, so it is re-selected on every reconnect (Database 1 in development stays Database 1, Database 0 on the Pi stays Database 0). Each command makes at most two bounded connection attempts (2 s timeout each, one short retry), so a request fails within seconds while Redis is down instead of hanging: the Reports page returns its 503 page, writes return an error, and `list_for_date` keeps its documented tolerant empty result. The next request after Redis returns triggers the reconnect and normal service resumes.

On startup the app also runs a one-time `time_minutes` migration: every existing TODO hash that lacks the field gains `time_minutes = 0`, and the marker key `todo:time_minutes:backfill` is set so later startups skip it. Existing non-zero values are never overwritten, and reads already treat a missing field as `0`, so a skipped migration only delays the explicit stored value. A failure is logged and does not stop the server.

### Local Redis in Docker (development)

Development uses a local Redis container instead of a shared or remote instance, so you can work offline and keep development data separate from production:

```bash
docker compose up -d redis     # start Redis in the background
docker compose stop redis      # stop it, keeping the stored data
docker compose down            # stop and remove the container, keeping the named volume
docker compose down -v         # stop and delete the volume — this erases all local TODOs and categories
```

The container pins `redis:6.2-alpine` (the same 6.2 major as the Pi's Redis 6.2.6), listens only on `127.0.0.1:6379` — never on the local network, since it is unauthenticated — and stores its data in the named volume `todoers_redis-data`. Data survives container restarts, including `docker compose down`; only `docker compose down -v` deletes it.

Run the app against it with:

```bash
export REDIS_URL=redis://127.0.0.1:6379
export REDIS_DB=1
cargo run --release -p todoers
```

Reset the local data at any time by recreating the volume:

```bash
docker compose down -v && docker compose up -d redis
```

The Raspberry Pi is unaffected: it keeps its own system Redis 6.2.6 on Database 0, and Docker is not part of the deployed artifact.

### Build and run

```bash
# Caution: tailwind.css currently holds only tokens and directives, while
# static/styles.css also holds the project's custom rules. Regenerating today
# would drop those rules, so edit static/styles.css (and mirror new tokens in
# tailwind.css) until the two sources are reconciled.
# npx tailwindcss -i tailwind.css -o static/styles.css --minify

# Build and run (listens on 0.0.0.0:3000)
export REDIS_URL=redis://127.0.0.1:6379
export REDIS_DB=1
cargo run --release -p todoers
```

Then open <http://localhost:3000>. The root path renders the Todos page for today; a specific day can be opened directly at `/?date=YYYY-MM-DD` or `/day/YYYY-MM-DD` (for example <http://localhost:3000/day/2026-11-26>). The Todos page is the default landing page.

Use the date picker in the page header to filter to any day — past or future. Changing the date automatically filters to that day via HTMX; the change is debounced (500 ms) and replaces any in-flight request, so typing a year with the keyboard is not interrupted mid-edit. The "View day" button is kept as a no-JavaScript fallback. Both go through `/day?date=YYYY-MM-DD` and land on that day's view, so only that day's TODOs are shown. The Previous day / Today / Next day links provide quick navigation.

Every TODO row lists its attributes in a fixed order: **priority, description, category, done, minutes**. The minutes cell comes last, after the done checkbox, as a compact number input with a visible `min` unit. It holds the self-reported minutes dedicated to that task. The input is a native number field (`0`–`10080`, whole numbers) labelled with the task description, always visible and editable whether the task is done or not. Typing and leaving the field — or pressing Enter — autosaves through `PATCH /todos/{date}/{priority}/minutes`; clearing it stores `0`, and a stored `0` renders as `0`. Invalid input (negative, decimal, text or over the one-week cap) writes nothing, keeps the previous value and announces the standard error notice. Editing minutes never changes the description, category, priority or done state, and toggling done never changes minutes. The fields are sized so all five attributes remain reachable without horizontal scrolling at 360 px (where they stack in order).

Below the TODO list, the **Clone day** control copies the selected day's TODOs to another date chosen with a date picker. The source is always the day currently on screen — past, today or planned — and the form says so explicitly, so navigate to any day first to clone it. Each copy keeps its description, priority and category, recomputes the weekday for the target date and starts with `is_done = false` and `time_minutes = 0`. The source day is untouched; on a target day that already has TODOs the copies are appended after the highest existing priority, so nothing is overwritten. The clone is not deduplicated: running it twice creates two copies, and the confirmation message reports the number of TODOs cloned, the source day and the target date. After cloning, the view and the date picker follow the target date. The control is disabled with an explanation when the selected day has no TODOs.

In the toolbar row above the TODO list, the compact **progress gadget** sits to the left of the day navigation controls (date picker and Previous day / Today / Next day links), so the TODO list starts higher up and fits on screen without scrolling. It shows the selected day's total, completed and pending TODOs next to a completion ring with the percentage in the middle. On narrow screens the gadget stays a compact horizontal card and the navigation wraps below it. The figures stay neutral and Completed carries a check mark, so the states do not rely on color alone; the ring and percentage remain the only accent color. The counts are computed on the server from the day's recorded TODOs, and adding, clearing or completing a TODO refreshes the gadget immediately through an HTMX out-of-band swap — no full page reload. The gadget's live region announces count changes to screen readers. A day with no recorded TODOs shows zeros and an empty ring instead of an error.

The navigation menu is rendered on every page. The active entry is highlighted and marked with `aria-current="page"`. The Categories link opens `/categories`, where categories can be added and removed, the Reports link opens `/reports`, and the Export link opens `/export`. The most recently viewed day is remembered, so clicking Todos after visiting Categories returns to the same day with its saved TODOs. The Todos page no longer contains add-category controls; its dropdown reads `category:list` on render.

The **Reports** page summarizes completion performance for a week, month, calendar quarter or calendar year, defaulting to the current week and today. A period selector and a date picker choose what to report on: pick any date and the report covers the whole week (Monday–Sunday), month, quarter or year containing it, so older periods are one selection away. It shows planned, completed and pending counts, a completion rate, active and perfect days, the perfect-day streak, a category breakdown, a weekday pattern, a trend and a comparison against the previous equivalent period and the same period last year. Future-dated TODOs count only as "planned ahead"; today's pending TODOs lower the rate but are labeled "in progress" and do not break the streak. Changing the period or the date refreshes the report through HTMX (the URL stays shareable); with JavaScript disabled the form still works. The trend is a server-rendered SVG with a text-equivalent data table, and **Download chart (SVG)** saves a self-contained image for the selected period and date.

The **Import** page (`/import`) loads 1 to 3 monthly Markdown files through a multi-file picker (or the same service through the REST API). A file declares its month with `# TODOS YYYYMM` and each day with `## YYYYMMDD - Weekday`; every TODO is `- [ ] N. Description | Category`, where `[x]`/`[X]` means done and the category is optional. The day date is authoritative: the weekday is recomputed, and a Spanish weekday-name mismatch is only a warning. A file with any syntax error is rejected as a whole with line-level messages and writes nothing, while valid files in the same request still import. Importing a date replaces that date's stored TODOs (the source is not merged, so re-importing a corrected month is idempotent); dates absent from the upload are untouched. New categories are added to the shared catalog. Imported TODOs always start at `time_minutes = 0`: the Markdown format has no minutes column, so an export → import round-trip resets minutes (the CSV export still carries them for analysis). The page lists every file processed in the current view with its status, month, day/TODO counts, categories added, warnings and errors.

The **Export** page (`/export`) has its own navigation entry and a date-range form: pick a start and an end date (the end defaults to today) and download every TODO in the range as a CSV file. The file has one header row (`key,date,weekday,priority,description,category,is_done,time_minutes`) and one row per recorded TODO ordered by date then priority; the last column is the self-reported minutes (`0` when none). Descriptions are escaped per RFC 4180, and the download is named `todos_YYYYMMDD_YYYYMMDD.csv`. An empty range downloads nothing and shows a notice instead. The same export is available from the REST API. The Import page keeps only the import form.

## Testing the implemented workflows locally

### Automated checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p todoers
cargo build --release -p cdc-consumer
```

The release profile (`[profile.release]` in `Cargo.toml`) enables link-time optimisation, a single codegen unit and stripped symbols, so the deployed binary is smaller and marginally faster on the Pi; the trade-off is longer release builds, including the CI cross-compile. Panic behaviour stays the default `unwind`.

The Redis repository's live tests are ignored by default so `cargo test` never needs a server. With the development Redis running, verify the pipelined day read, the `ConnectionManager` reconnect and the database selection against Database 15:

```bash
cargo test -- --include-ignored
```

All live Redis tests acquire one process-wide lock before connecting, so they run one at a time even under the default parallel test harness. This keeps the reconnect test's `CLIENT KILL` (which drops every normal server connection; the killer survives via `SKIPME yes`) and the tests that flush a database or use fixed keys from interfering with each other. `REDIS_TEST_URL` overrides the default `redis://127.0.0.1:6379`; the tests use Databases 14 and 15 and never touch the development data in Database 1. Without a live Redis, `cargo test` still covers the fail-fast path: a connection to `redis://127.0.0.1:1` must error within seconds instead of hanging.

Cross-compilation check for the Raspberry Pi target:

```bash
rustup target add arm-unknown-linux-gnueabihf
cargo check --release -p todoers --target arm-unknown-linux-gnueabihf
```

### Manual end-to-end check

With Redis and the app running, open a day with no TODOs (for example `/day/2026-11-26`):

1. **Initial view** — the page shows the selected date, the weekday name with its numeric value (2026-11-26 is Thursday, weekday 4), and exactly six empty rows for priorities 1–6. The category dropdowns contain Shopping, Home, Personal, and Work.
2. **Auto-save** — type a description in row 1 and choose a category. Without pressing save, re-select the day; the description and selected category are still there. Each row shows priority, description, category, done, then minutes. Type `45` into row 1's minutes field (last in the row) and press Enter or leave the field; reload the day and confirm it shows `45`. Clear the field and confirm it stores `0` and shows `0`. Try `1.5`, `-5`, `abc` and `10081`: each keeps the previous value and shows the error notice. Tick the row and confirm the minutes stay; change the minutes and confirm the done state stays. When re-selecting, type a four-digit year into the "Show TODOs for" picker with the keyboard and confirm all four digits are kept and the view only filters after you finish typing (no navigation mid-year).
3. **Done state** — tick the row's checkbox and re-select the day; the checkbox stays checked.
4. **Add categories** — open the Categories page, add `Errands`, and confirm it appears in the list and in every Todos dropdown. Adding `shopping` again is rejected as a duplicate (HTTP 409). Deleting a category removes it from the list and from future dropdowns.
5. **More than six TODOs** — click "Add another TODO" three times; new rows get priorities 7, 8, and 9. Type a description into row 7, re-select the day, and confirm it persists while the untouched rows remain empty.
6. **Clone a day** — on a day with at least one recorded TODO, use the "Clone day" date picker to choose a future date and submit. Confirm the header, date picker and nav now show the target date; the copies keep description, priority and category but are unchecked (`is_done = false`) with `time_minutes = 0`, and the confirmation names both the source day and the target date. Return to the source day and confirm it is unchanged. Repeat the clone starting from a past day and from a planned future day (navigate to it first) and confirm the same behavior — the clone source is the selected day, never automatically today. Clone onto a day that already has TODOs and confirm the new rows start after the highest existing priority. Clone again to confirm the operation is not deduplicated and the message reports the new count.
7. **Canonical example** — store the reference record and open its day:

   ```bash
   redis-cli -n 1 HSET todo:20261126:priority:1 \
     date 2026-11-26 todo "Buy supplies for the Raspberry Pi" \
     priority 1 is_done false weekday 4 category Shopping time_minutes 45
   ```

   The day view shows the task with priority 1, an unchecked box, `45` in its minutes field, weekday 4, and Shopping pre-selected.
8. **Progress gadget** — open a day with recorded TODOs and confirm the compact gadget sits in the toolbar row to the left of the day navigation (date picker and Previous/Today/Next links), showing the total, completed and pending counts plus the completion ring and percentage, with the TODO list visible without scrolling. Check a row and confirm the gadget updates without a page reload; uncheck it and confirm the counts return. Add a description to an empty row and confirm the total increases immediately; clear it and confirm the total drops. Open a day with no TODOs and confirm the gadget shows zeros and an empty ring.
9. **Reports** — record TODOs on a few days of the current week (some done, some pending, at least one empty category) and on the same week one year earlier. Open `/reports` and confirm it defaults to the current week with today's date selected, showing the summary, day-by-day trend, category breakdown, weekday pattern and both comparisons. Pick a date in an older week and confirm the report updates to that Monday–Sunday window without a reload; repeat with a date in an older month, quarter and year, confirming the trend granularity changes (day, day, Monday-based week, month) and the year mode shows a single baseline. Check that future-dated TODOs appear only under "planned ahead", that today is labeled in progress, and that a category named `Uncategorized` is merged with a footnote. Use the keyboard only to change the period and the date, then activate **Download chart (SVG)** and open the saved file: it must show the selected period's window, the completion rate and the bars with no missing text.
10. **Import** — open `/import` and choose `ai/features/done/006_import_todos/TODOS - 202511.md`. Confirm the summary reports one imported file, 30 days, 139 TODOs and the categories added, and that the file list shows those figures. Open `/day/2025-11-01` and confirm the imported rows and done states, with every imported row showing `0` minutes. Change one imported TODO in Redis, re-import the same file, and confirm the date was replaced (no duplicate) and other dates were untouched. Upload a file with a broken TODO line and confirm it is rejected with a line number, reports zeros, and writes nothing; then upload it together with a valid file and confirm only the valid file imports. Try four files and confirm the request is refused with a clear message. Repeat the import with keyboard only at 360 px width.
11. **Export** — open `/export` (its own nav entry, highlighted) and pick a start and end date that contain TODOs (one of them with a comma or a quote in its description), then press **Download CSV**. Open the file: header row ending in `time_minutes`, one row per TODO ordered by date then priority with the minutes in the last column, RFC 4180 escaping, `todos_YYYYMMDD_YYYYMMDD.csv` as the name. Leave the end date empty and confirm it defaults to today. Pick an empty range and confirm no file downloads and the page shows a notice. Submit an inverted range and confirm the 400 page. Confirm `/import` no longer shows an export form. Repeat with `curl` against `/api/todos/export`: valid range returns the same CSV, empty range returns 404 `no_todos_in_range`, missing start/invalid date/inverted range return 400 JSON. Use the form with keyboard only at 360 px width.

### Verify persistence directly in Redis

These commands read the development database (`-n 1`). On the Pi the same data lives in Database 0.

```bash
redis-cli -n 1 HGETALL todo:20261126:priority:1
redis-cli -n 1 SMEMBERS category:list
```

The stored hash contains `date`, `todo`, `priority`, `is_done`, `weekday`, and `category`. Added-row priorities are tracked in the internal key `todo:YYYYMMDD:next`.

### Verify Redis reconnect and database selection

With the app running against the Docker Redis on Database 1, stop and start Redis underneath it:

```bash
# 1. Write through the app and keep the value.
curl -s -X PATCH -d 'todo-1=Before restart' \
  http://localhost:3000/todos/2026-12-05/1/description

# 2. Stop Redis. Requests fail promptly, never hang.
docker compose stop redis
curl -s -o /dev/null -w '%{http_code}\n' http://localhost:3000/reports   # 503
curl -s -o /dev/null -w '%{http_code}\n' -X PATCH \
  -d 'todo-1=While down' http://localhost:3000/todos/2026-12-05/1/description  # 500

# 3. Start Redis again. No app restart.
docker compose up -d redis
curl -s -o /dev/null -w '%{http_code}\n' http://localhost:3000/reports   # 503 on the first try, 200 after
curl -s -X PATCH -d 'todo-1=After restart' \
  http://localhost:3000/todos/2026-12-05/1/description
redis-cli -n 1 HGET todo:20261205:priority:1 todo   # After restart
redis-cli -n 0 HGET todo:20261205:priority:1 todo   # empty: still Database 1
```

The first request after Redis returns may still fail because it is the one that discovers the new connection; the following request succeeds. Startup keeps failing fast: with Redis stopped, `./target/debug/todoers` exits immediately with `failed to connect to Redis`.

### HTTP contract examples

```bash
curl http://localhost:3000/health
curl http://localhost:3000/                       # Todos page (today)
curl 'http://localhost:3000/?date=2026-11-26'     # Todos page for a specific day
curl http://localhost:3000/day/2026-11-26
curl http://localhost:3000/categories             # Categories page
curl 'http://localhost:3000/reports?period=week'   # Reports page (current week)
curl -OJ 'http://localhost:3000/reports/trend.svg?period=month&date=2026-11-15'
curl http://localhost:3000/import                  # Import page
curl http://localhost:3000/export                  # Export page
curl -OJ 'http://localhost:3000/todos/export.csv?start=2026-12-01&end=2026-12-05'  # Export CSV
curl http://localhost:3000/api/todos/export?start=2026-12-01&end=2026-12-05      # Export CSV (API)
curl -L 'http://localhost:3000/day?date=2026-11-27'

curl -X PATCH -d 'todo=Buy+supplies+for+the+Raspberry+Pi' \
  http://localhost:3000/todos/2026-11-26/1/description
curl -X PATCH -d 'category=Shopping' \
  http://localhost:3000/todos/2026-11-26/1/category
curl -X PATCH -d 'is_done=on' \
  http://localhost:3000/todos/2026-11-26/1/done

curl -X POST http://localhost:3000/day/2026-11-26/todos
curl -X POST -d 'source=2026-11-26&target=2026-12-01' http://localhost:3000/todos/clone
curl -X POST -d 'name=Errands' http://localhost:3000/categories
curl -X DELETE 'http://localhost:3000/categories/Home%20%26%20Garden'
```

### Import REST API

`POST /api/import` accepts `multipart/form-data` with 1 to 3 `files` parts. Each part must be a `.md` or `.markdown` file (UTF-8, at most 2 MB). The multipart body is capped at 10 MB. The web page posts to `POST /import` and renders the same per-file result; both entry points share one parser and one import service.

```bash
curl -F 'files=@TODOS - 202511.md;type=text/markdown' \
     -F 'files=@TODOS - 202602.md;type=text/markdown' \
     http://localhost:3000/api/import
```

Upload a full quarter from `~/Documents/Mapas/TODOS`. Quote each `-F` value so the spaces in the file names are kept, and use `$HOME` so the shell expands the home directory:

```bash
curl -F "files=@$HOME/Documents/Mapas/TODOS/TODOS - 202601.md;type=text/markdown" \
     -F "files=@$HOME/Documents/Mapas/TODOS/TODOS - 202602.md;type=text/markdown" \
     -F "files=@$HOME/Documents/Mapas/TODOS/TODOS - 202603.md;type=text/markdown" \
     http://localhost:3000/api/import
```

Successful and partially successful responses use this shape (line-level problems are listed in `errors`):

```json
{
  "status": "imported",
  "imported_files": 2,
  "rejected_files": 0,
  "days_imported": 58,
  "todos_imported": 236,
  "categories_added": 7,
  "files": [
    {
      "name": "TODOS - 202511.md",
      "status": "imported",
      "month": "2025-11",
      "days": 30,
      "todos": 139,
      "categories_added": 7,
      "warnings": [],
      "errors": []
    }
  ]
}
```

`status` is `imported` when every file was written, `partial` when some files were rejected, and `rejected` when none were. HTTP status is `200` when all files import, `422 Unprocessable Entity` when any file is rejected (valid files are still imported), and `400 Bad Request` for request-level problems such as no file, more than 3 files, a non-Markdown/UTF-8 file, or an oversized file. Request-level failures return `{"error":"..."}`.

Import semantics: each imported date replaces that date's stored TODOs; dates not present in the upload are untouched. The day-heading date is authoritative, weekday is recomputed (Monday = 1), and a Spanish weekday-name mismatch is reported as a warning. Priorities are preserved, must be positive and unique within a date. Non-empty categories are added to `category:list` when missing. A file is parsed in full before it is written, so a malformed file writes nothing.

### Export REST API

`GET /api/todos/export?start=YYYY-MM-DD&end=YYYY-MM-DD` returns the TODOs in the range as a CSV attachment named `todos_YYYYMMDD_YYYYMMDD.csv` (`text/csv; charset=utf-8`). The web form on `/export` submits the same request to `GET /todos/export.csv`; both entry points share one range validation and one CSV service.

```bash
curl -OJ 'http://localhost:3000/api/todos/export?start=2026-12-01&end=2026-12-05'
```

A missing `end` defaults to today; a missing `start`, an invalid date, or a range whose start is after its end returns `400` with `{"error":"missing_start"}`, `{"error":"invalid_date"}` or `{"error":"inverted_range"}`. When the range has no TODOs the API returns `404` with `{"error":"no_todos_in_range"}` (the web page shows a notice instead of a file). A store failure returns `503` with `{"error":"store_unavailable"}` on the API and a retry page on the web route. There is no limit on the length of the range.

The CSV has one header row, `key,date,weekday,priority,description,category,is_done,time_minutes`, and one row per recorded TODO ordered by date then priority. `key` is the Redis key (`todo:YYYYMMDD:priority:N`), `weekday` is Monday-based (1-7), `is_done` is `true`/`false`, `time_minutes` is the self-reported minutes (`0` when none), and every field is escaped per RFC 4180. The file is UTF-8 without BOM: Excel on Windows may misrender accented characters, a tradeoff accepted in favor of the standard format.

## Change history (CDC)

Every TODO change is recorded as a timestamped event in the Redis Stream
`todo:changes` (feature 018), so task execution times can be measured from
real history instead of guesses. Each TODO carries a stable `id` (allocated
from `todo:id:seq`, never changed) and a schema `version` (always `1`);
pre-existing TODOs entered the log through a one-time `baseline` event at
first startup after the feature deployed, marked by the
`todo:changes:baseline` key. Baseline timestamps are migration time, never
creation time, and cycle-time metrics report baseline-origin tasks
separately.

Events carry the full after-state, including `time_minutes`: the canonical
self-reported whole minutes dedicated to the task (integer `0..=10080`,
always present in every event). Missing or invalid values are rejected —
never clamped or defaulted — and abort the write. There is no
`hours`/`minutes`/`duration`/`elapsed` duplicate; wall-clock metrics
(lead/active time, lateness) are derived from event timestamps, while
effort statistics come from `reported_minutes`, the completion event's
`time_minutes`. Clone and import events carry `time_minutes = 0`.

Inspect the log and read model:

```bash
redis-cli XLEN todo:changes
redis-cli XRANGE todo:changes - + COUNT 5
redis-cli GET todo:changes:baseline
curl 'http://localhost:3000/api/todos/history/1'
curl 'http://localhost:3000/api/reports/cycle-times?from=2026-12-01&to=2026-12-31'
```

Operational rules: the stream is append-only and must be included in any
Redis backup/restore procedure; `MAXLEN ~ 100000` on append is a safety
cap, not a retention policy; deleting `todo:changes:baseline` re-runs
baseline assignment safely but is not a routine operation; restoring an old
Redis snapshot without the stream (or vice versa) breaks history continuity
and must be treated as a data-loss event, not a routine rollback. Take a
snapshot (`BGSAVE`) before deploying this feature to production.

The stream is also the source of the analytical store: `apps/cdc-consumer`
sinks every event into SQLite `todos_log` in batch checkpoints — see the
**CDC sink** section near the top of this README for the schemas, the
at-least-once contract, and how to operate, back up and force a full replay.

## Raspberry Pi / Service Deployment

The Pi runs two independent systemd services over the same local Redis 6.2.6 (Database 0): **`todoers`** (the web app) and **`cdc-consumer`** (the SQLite stream sink). The release binaries are self-contained except that `cdc-consumer` links the Pi's system `libsqlite3` (SQLite 3.34.1, no `bundled`). `scripts/deploy.sh` automates the whole process for one component at a time: cross-compile (or download the CI artifact) → `scp` to the Pi's `$HOME` → install/update the service helper → restart → health check. Deploying one component never touches the other service or its data.

### Prerequisites

- **Raspberry Pi**: Raspberry Pi 2 Model B (Raspbian Bullseye, armv6l), reachable over the network, with a sudo-capable user (the default `pi` qualifies), systemd, `curl`, `sqlite3` (system SQLite 3.34.1, also the CLI used by the consumer health check), and a running local Redis (`sudo apt install redis-server`). Redis is unauthenticated: keep it on a trusted private network.
- **Dev machine**: Rust stable with the Pi target installed, and one cross-build path (the script auto-detects them in this order):
  1. `cross` with Docker running — the same toolchain CI uses (`cargo install cross --locked`);
  2. `cargo-zigbuild` with `zig` (`cargo install cargo-zigbuild`, `brew install zig`);
  3. plain `cargo build -p todoers --target arm-unknown-linux-gnueabihf` with a configured `arm-linux-gnueabihf` linker.

  ```bash
  rustup target add arm-unknown-linux-gnueabihf
  ```
- **Authentication**: SSH keys are recommended (`ssh-copy-id pi@<host>`). For password auth, install `sshpass` (`brew install sshpass` on macOS, `sudo apt install sshpass` on Linux) and set `RASPBERRY_PASSWORD` in `.env`; without `sshpass` the script falls back to interactive password prompts.
- **GitHub CLI (optional)**: `brew install gh` (or `apt install gh`) and `gh auth login` — only needed for `--from-ci`, which downloads the CI-built artifact instead of compiling locally.

### Configuration (`.env`)

Copy `.env.example` to `.env` (git-ignored — never commit real credentials) and fill in your values. Every variable:

| Variable | Required | Default | Purpose |
| - | - | - | - |
| `RASPBERRY_USER` | yes | — | SSH user on the Pi; must have sudo rights |
| `RASPBERRY_HOST` | yes | — | The Pi's IP address or hostname |
| `RASPBERRY_PORT` | no | `22` | SSH port |
| `RASPBERRY_PASSWORD` | no | empty | SSH password for non-interactive `scp`/`ssh` via `sshpass`. Empty means SSH keys or interactive prompts |
| `REDIS_URL` | no | `redis://127.0.0.1:6379` | Redis the systemd services connect to (the Pi's own Redis) |
| `REDIS_DB` | no | `0` | Redis database index; production is `0`, development is `1` |
| `CDC_SQLITE_PATH` | no | empty → `<service home>/todos_log.db` | Only used by `--component cdc-consumer`: absolute SQLite database path on the Pi; leave empty for the service user's home. Deploy never overwrites or deletes it |

The app always listens on `0.0.0.0:3000` (fixed in `apps/todoers/src/main.rs`); there is no port variable.

### First-time installation

```bash
cp .env.example .env    # then edit with your Pi's details
./scripts/deploy.sh                            # web app (todoers)
./scripts/deploy.sh --component cdc-consumer   # SQLite CDC sink (separate service)
```

What the script does for `todoers` (the default component), in order:

1. **Build** — cross-compiles `target/arm-unknown-linux-gnueabihf/release/todoers` (ELF 32-bit ARM, armhf).
2. **Transfer** — `scp`s the binary to `~/todoers` and the helper to `~/install-service.sh` on the Pi (password auth through `sshpass` when configured).
3. **Service update** — runs the helper over SSH. The helper backs up any installed binary to `/usr/local/bin/todoers.prev`, installs the new one to `/usr/local/bin/todoers`, writes `/etc/systemd/system/todoers.service` (runs as the SSH user, `Environment=REDIS_URL`/`REDIS_DB`, `Restart=on-failure`, ordered after `redis-server.service`), then `daemon-reload` + `enable` (boot persistence) + `restart`.
4. **Health check** — waits for `GET /health` on the Pi (on failure it prints the journal tail and a rollback hint), then checks `http://<host>:3000/health` from the dev machine.

Finish with the smoke test: open `http://<pi-host>:3000/`, confirm the Todos page renders, and make one autosave edit against the Pi's Redis.

What the script does for `--component cdc-consumer`:

1. **Build** — cross-compiles `target/arm-unknown-linux-gnueabihf/release/cdc-consumer` (or downloads `cdc-consumer-armv6l` with `--from-ci`). The `Cross.toml` pre-build installs `libsqlite3-dev:armhf` in the cross container so `rusqlite` links the system `libsqlite3` dynamically (no `bundled`); the release workflow verifies `libsqlite3.so.0` in the binary's `NEEDED` entries with `readelf -d`.
2. **Transfer** — `scp`s the binary to `~/cdc-consumer` and the helper to `~/install-cdc-consumer-service.sh` on the Pi.
3. **Service update** — the helper backs up any installed binary to `/usr/local/bin/cdc-consumer.prev`, installs the new one to `/usr/local/bin/cdc-consumer`, writes `/etc/systemd/system/cdc-consumer.service` (same service user, `Environment=HOME`, `REDIS_URL`, `REDIS_DB=0`, `CDC_SQLITE_PATH=<service home>/todos_log.db`, `Restart=on-failure`, ordered after `redis-server.service`), then `daemon-reload` + `enable` + `restart`. It never writes to or deletes `todos_log.db`.
4. **Health check** — waits for `systemctl is-active` plus a `cdc-consumer starting` journal line since the restart and a readable `todos_log` table, then prints `todos_log rows=<N>` (on failure it prints the journal tail and a rollback hint).

**First production run catch-up:** the consumer group is `cdc-sqlite`, created with `CDC_START_ID=0`, so the first deploy replays the whole `todo:changes` stream into SQLite. On the Pi this is a one-time catch-up (checkpoint log lines with `batch_size=100` in the journal); later restarts resume from the group's committed position. Verify the result against the stream length:

```bash
redis-cli -n 0 XLEN todo:changes
sqlite3 -readonly ~/todos_log.db 'SELECT COUNT(*) FROM todos_log;'
sqlite3 -readonly ~/todos_log.db 'SELECT COUNT(*) FROM todos_log_dead_letter;'
```

After catch-up, `todos_log` row count equals `XLEN` minus the dead-lettered entries (`todos_log_dead_letter` count), and `XPENDING todo:changes cdc-sqlite` is `0`. New TODO changes appear in `todos_log` within one checkpoint interval (~10 s).

**Backup:** SQLite runs in WAL mode, so a backup is a file copy of `todos_log.db` together with `todos_log.db-wal` (stop the service first, or use `sqlite3 ~/todos_log.db ".backup /tmp/todos_log-backup.db"`); the `-shm` file is regenerated. No rotation or automated backup in this feature.

### Updating an existing installation

The same command — the helper is idempotent, and Redis/SQLite data is untouched by updates:

```bash
./scripts/deploy.sh               # rebuild + redeploy + restart (todoers)
./scripts/deploy.sh --component cdc-consumer       # rebuild + redeploy + restart (consumer)
./scripts/deploy.sh --from-ci     # download the CI artifact and deploy it (no local build)
./scripts/deploy.sh --component cdc-consumer --from-ci
./scripts/deploy.sh --skip-build  # reuse the existing binary
./scripts/deploy.sh --dry-run     # print the plan without touching anything
./scripts/deploy.sh --env-file PATH  # use an alternative .env file
```

To deploy the CI-built binary instead of compiling locally, use `--from-ci`: it downloads the component's artifact (`todoers-armv6l` by default, `cdc-consumer-armv6l` with `--component cdc-consumer`) from the latest successful run of the release workflow (`.github/workflows/release.yml`, which builds armv6l and x86_64 on every `v*` tag or manual dispatch), verifies it is a 32-bit ARM executable, and deploys it without a local build. Requires the GitHub CLI (`gh`), authenticated. Pin a specific run with `--run-id`:

```bash
./scripts/deploy.sh --from-ci                      # latest successful release run
./scripts/deploy.sh --component cdc-consumer --from-ci --run-id 1234567890
```

Manual fallback: download the artifact from the run's page, place it at `target/arm-unknown-linux-gnueabihf/release/<binary>`, and run `./scripts/deploy.sh --skip-build` (adding `--component cdc-consumer` for the sink).

### Service management (on the Pi)

```bash
systemctl status todoers
sudo systemctl restart todoers
sudo systemctl stop todoers
journalctl -u todoers -f           # live logs

systemctl status cdc-consumer
sudo systemctl restart cdc-consumer
journalctl -u cdc-consumer -f      # startup + checkpoint batch lines
```

Both units are enabled, so they start on boot; the consumer resumes from its committed group position with idempotent inserts absorbing any redelivered batch.

### Rollback

Every update keeps the previous binary at `/usr/local/bin/<service>.prev`:

```bash
# todoers
sudo install -m 0755 /usr/local/bin/todoers.prev /usr/local/bin/todoers
sudo systemctl restart todoers

# cdc-consumer — todos_log.db and the cdc-sqlite group position stay untouched
sudo install -m 0755 /usr/local/bin/cdc-consumer.prev /usr/local/bin/cdc-consumer
sudo systemctl restart cdc-consumer
```

### Manual deployment (without the script)

```bash
cargo zigbuild --release -p todoers --target arm-unknown-linux-gnueabihf   # or: cross build --release -p todoers --target ...
scp target/arm-unknown-linux-gnueabihf/release/todoers pi@<host>:~/todoers
scp scripts/pi/install-service.sh pi@<host>:~/install-service.sh
ssh -t pi@<host> 'REDIS_URL=redis://127.0.0.1:6379 REDIS_DB=0 bash ~/install-service.sh ~/todoers'

cross build --release -p cdc-consumer --target arm-unknown-linux-gnueabihf
scp target/arm-unknown-linux-gnueabihf/release/cdc-consumer pi@<host>:~/cdc-consumer
scp scripts/pi/install-cdc-consumer-service.sh pi@<host>:~/install-cdc-consumer-service.sh
ssh -t pi@<host> 'REDIS_URL=redis://127.0.0.1:6379 REDIS_DB=0 bash ~/install-cdc-consumer-service.sh ~/cdc-consumer'
```

### Security notes

- Prefer SSH keys over a password in `.env`. `sshpass -e` keeps the password out of the process argument list, but `.env` is still a plaintext secret — it is git-ignored; keep it that way.
- Redis is unauthenticated in both environments: keep port 6379 on a trusted private network, bound to localhost on the Pi.
- The service runs as a non-root user with `NoNewPrivileges=true`, `PrivateTmp=true` and `ProtectSystem=full`.
