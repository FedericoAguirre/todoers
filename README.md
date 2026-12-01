# todoers

A small server-side rendered daily TODO application. Two dedicated pages are reachable from the navigation menu: **Todos** (the default landing page) for picking a day, filling in up to six priority-ordered tasks, assigning categories and marking tasks done, and **Categories** for creating, listing and deleting the shared category catalog. Every TODO edit is saved immediately — there is no save button.

Data lives in Redis: each TODO is a hash at `todo:YYYYMMDD:priority:N`, and the shared category catalog is the unique set `category:list`.

## Tech stack

- **Language**: Rust (edition 2024)
- **Web framework**: Axum 0.8 (server-side rendered HTML), Tokio runtime
- **Storage**: Redis 6.2+ via the `redis` crate (async/Tokio)
- **Frontend**: HTMX 2 (vendored), Tailwind CSS (single generated stylesheet), ES modules in `static/js/`
- **Other crates**: `chrono` (dates and Monday-based weekdays), `async-trait` (repository trait objects)
- **Deployment target**: Raspberry Pi 2 Model B (32-bit Raspbian Bullseye, armv6l); CI cross-compiles armv6l and x86_64 release binaries

The data layer is the only place that talks to Redis; controllers and views never issue Redis commands. All styles live in one stylesheet, and all JavaScript lives in reusable ES modules.

## Setup

### Prerequisites

- Rust stable with edition 2024 support
- A Redis server (no authentication required)
- Optional: Node.js/npm only if you want to rebuild the Tailwind stylesheet

### Configure Redis

The app reads two environment variables:

| Variable | Default | Development example | Raspberry Pi example |
| - | - | - | - |
| `REDIS_URL` | `redis://127.0.0.1:6379` | `redis://192.168.100.254:6379` | `redis://127.0.0.1:6379` |
| `REDIS_DB` | `0` | `1` | `0` |

On startup the app connects to Redis and seeds the catalog with `Shopping`, `Home`, `Personal`, and `Work`, so Redis must be reachable before launch.

### Build and run

```bash
# Optional: regenerate the single stylesheet from tailwind.css
npx tailwindcss -i tailwind.css -o static/styles.css --minify

# Build and run (listens on 0.0.0.0:3000)
export REDIS_URL=redis://192.168.100.254:6379
export REDIS_DB=1
cargo run --release
```

Then open <http://localhost:3000>. The root path renders the Todos page for today; a specific day can be opened directly at `/?date=YYYY-MM-DD` or `/day/YYYY-MM-DD` (for example <http://localhost:3000/day/2026-11-26>). The Todos page is the default landing page.

Use the date picker in the page header to filter to any day — past or future. Changing the date automatically filters to that day via HTMX; the "View day" button is kept as a no-JavaScript fallback. Both go through `/day?date=YYYY-MM-DD` and land on that day's view, so only that day's TODOs are shown. The Previous day / Today / Next day links provide quick navigation.

Below the TODO list, the **Clone day** control copies the selected day's TODOs to another date chosen with a date picker. Each copy keeps its description, priority and category, recomputes the weekday for the target date and starts with `is_done = false`. The source day is untouched; on a target day that already has TODOs the copies are appended after the highest existing priority, so nothing is overwritten. The clone is not deduplicated: running it twice creates two copies, and the confirmation message reports the number of TODOs cloned and the target date. After cloning, the view and the date picker follow the target date. The control is disabled with an explanation when the selected day has no TODOs.

Above the TODO list, the **progress gadget** shows the selected day's total, completed and pending TODOs next to a completion ring with the percentage in the middle. The figures stay neutral and Completed carries a check mark, so the states do not rely on color alone; the ring and percentage remain the only accent color. The counts are computed on the server from the day's recorded TODOs, and adding, clearing or completing a TODO refreshes the gadget immediately through an HTMX out-of-band swap — no full page reload. The gadget's live region announces count changes to screen readers. A day with no recorded TODOs shows zeros and an empty ring instead of an error.

The navigation menu is rendered on both pages. The active entry is highlighted and marked with `aria-current="page"`. The Categories link opens `/categories`, where categories can be added and removed. The most recently viewed day is remembered, so clicking Todos after visiting Categories returns to the same day with its saved TODOs. The Todos page no longer contains add-category controls; its dropdown reads `category:list` on render.

For a quick local Redis without touching a shared instance:

```bash
redis-server --port 6390 --save "" --appendonly no
REDIS_URL=redis://127.0.0.1:6390 REDIS_DB=0 cargo run --release
```

## Testing the implemented workflows locally

### Automated checks

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

Cross-compilation check for the Raspberry Pi target:

```bash
rustup target add arm-unknown-linux-gnueabihf
cargo check --release --target arm-unknown-linux-gnueabihf
```

### Manual end-to-end check

With Redis and the app running, open a day with no TODOs (for example `/day/2026-11-26`):

1. **Initial view** — the page shows the selected date, the weekday name with its numeric value (2026-11-26 is Thursday, weekday 4), and exactly six empty rows for priorities 1–6. The category dropdowns contain Shopping, Home, Personal, and Work.
2. **Auto-save** — type a description in row 1 and choose a category. Without pressing save, re-select the day; the description and selected category are still there.
3. **Done state** — tick the row's checkbox and re-select the day; the checkbox stays checked.
4. **Add categories** — open the Categories page, add `Errands`, and confirm it appears in the list and in every Todos dropdown. Adding `shopping` again is rejected as a duplicate (HTTP 409). Deleting a category removes it from the list and from future dropdowns.
5. **More than six TODOs** — click "Add another TODO" three times; new rows get priorities 7, 8, and 9. Type a description into row 7, re-select the day, and confirm it persists while the untouched rows remain empty.
6. **Clone a day** — on a day with at least one recorded TODO, use the "Clone day" date picker to choose a future date and submit. Confirm the header, date picker and nav now show the target date; the copies keep description, priority and category but are unchecked (`is_done = false`). Return to the source day and confirm it is unchanged. Clone onto a day that already has TODOs and confirm the new rows start after the highest existing priority. Clone again to confirm the operation is not deduplicated and the message reports the new count.
7. **Canonical example** — store the reference record and open its day:

   ```bash
   redis-cli -n 0 HSET todo:20261126:priority:1 \
     date 2026-11-26 todo "Buy supplies for the Raspberry Pi" \
     priority 1 is_done false weekday 4 category Shopping
   ```

   The day view shows the task with priority 1, an unchecked box, weekday 4, and Shopping pre-selected.
8. **Progress gadget** — open a day with recorded TODOs and confirm the gadget above the list shows the total, completed and pending counts plus the completion ring and percentage. Check a row and confirm the gadget updates without a page reload; uncheck it and confirm the counts return. Add a description to an empty row and confirm the total increases immediately; clear it and confirm the total drops. Open a day with no TODOs and confirm the gadget shows zeros and an empty ring.

### Verify persistence directly in Redis

```bash
redis-cli -n 0 HGETALL todo:20261126:priority:1
redis-cli -n 0 SMEMBERS category:list
```

The stored hash contains `date`, `todo`, `priority`, `is_done`, `weekday`, and `category`. Added-row priorities are tracked in the internal key `todo:YYYYMMDD:next`.

### HTTP contract examples

```bash
curl http://localhost:3000/health
curl http://localhost:3000/                       # Todos page (today)
curl 'http://localhost:3000/?date=2026-11-26'     # Todos page for a specific day
curl http://localhost:3000/day/2026-11-26
curl http://localhost:3000/categories             # Categories page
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

## Deployment note

The release workflow in `.github/workflows/release.yml` builds binaries for `arm-unknown-linux-gnueabihf` and `x86_64-unknown-linux-gnu`. Copy the armv6l binary to the Raspberry Pi over SSH and run it with `REDIS_URL=redis://127.0.0.1:6379` and `REDIS_DB=0`. Redis is unauthenticated in both environments, so keep port 6379 on a trusted private network.
