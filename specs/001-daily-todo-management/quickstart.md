# Quickstart & Validation Guide: Daily TODO Management

**Branch**: `001-daily-todo-management` | **Date**: 2026-11-28

Use this guide to prove the feature works end to end in development and on the Raspberry Pi. Implementation details live in [plan.md](../plan.md), entity rules in [data-model.md](../data-model.md), and the request/response surface in [contracts/http-ui.md](../contracts/http-ui.md).

## Prerequisites

- Rust stable 1.85+ with edition 2024 support (`rustup` recommended).
- Node.js only for the Tailwind CLI build step (build-time only; not needed on the Pi).
- Development Redis reachable at `192.168.100.254:6379` with database `1` available, or a local Redis for smoke tests.
- For deployment: a Raspberry Pi 2 Model B running 32-bit Raspbian Bullseye with local Redis 6.2.6 (database `0`) and SSH access.

## 1. Build the frontend assets

```bash
npx tailwindcss -i tailwind.css -o static/styles.css --minify
```

Expected: a single `static/styles.css` exists; no other stylesheet files are produced. HTMX is served from the vendored `static/htmx.min.js`.

## 2. Run automated tests

```bash
cargo test
```

Expected: unit tests for model rules (Monday-based weekday, priority increment, category uniqueness) and router-level tests using in-memory repository fakes all pass without a running Redis.

## 3. Run the app locally

```bash
export REDIS_URL=redis://192.168.100.254:6379
export REDIS_DB=1
cargo run --release
```

Expected: the server starts, `GET /health` returns `200 OK`, and `GET /` redirects to `/day/{today}`.

## 4. Validate the primary user journeys

Use a browser or issue requests as described in [contracts/http-ui.md](../contracts/http-ui.md).

1. **Empty day**: Open `/day/2026-11-26` on a day with no TODOs. Expect the date, weekday "Thursday" (value 4), and six empty rows for priorities 1–6.
2. **Auto-save**: Type a description in row 1 and select a category, without pressing any save button. Re-select the day. Expect the description and selected category to persist.
3. **Add category**: Add a new category such as `Errands`, then try adding `Shopping` again. Expect `Errands` to appear in all dropdowns and only one `Shopping` entry to exist.
4. **Done state**: Toggle a row's checkbox and re-select the day. Expect the checkbox state to match the last edit.
5. **More than six rows**: Add three rows after the defaults. Expect priorities 7, 8, 9 with no manual priority entry, and all rows to reappear in order.
6. **Canonical example**: Load the fixture from [data-model.md](../data-model.md) (`todo:20261126:priority:1`) and open `/day/2026-11-26`. Expect "Buy supplies for the Raspberry Pi", priority 1, unchecked, weekday 4, category `Shopping`.

## 5. Verify constitution gates at runtime

- Confirm only `static/styles.css` is served; no component CSS and no inline `style` attributes beyond runtime-computed values.
- Confirm JavaScript loads only as ES modules from `/static/js/` with no inline `<script>` blocks.
- Keyboard-only pass: tab through description inputs, category selects, checkboxes, add-category field, and add-row button; every control shows a visible focus indicator and has a programmatic label.
- Narrow viewport check: layout reflows without horizontal scrolling.

## 6. Cross-compile and deploy to the Raspberry Pi

```bash
# CI produces both targets via .github/workflows/release.yml
cross build --release --target arm-unknown-linux-gnueabihf
cargo build --release --target x86_64-unknown-linux-gnu
```

Expected: both release binaries build successfully. Copy the arm binary to the Pi over SSH:

```bash
scp target/arm-unknown-linux-gnueabihf/release/todoers pi@<pi-host>:/home/pi/todoers
ssh pi@<pi-host> 'REDIS_URL=redis://127.0.0.1:6379 REDIS_DB=0 ./todoers'
```

Expected on the Pi: `GET /health` returns `200`, the day view renders, and edits persist into local Redis database `0` (verified with `redis-cli -n 0 HGETALL todo:20261126:priority:1` and `SMEMBERS category:list`).

## Performance acceptance targets

On the Raspberry Pi 2 over the LAN: day view for up to 20 TODOs renders in under 500 ms, auto-save is acknowledged in under 300 ms, and a category add is reflected in selectors in under 300 ms. Measure with browser developer tools or a simple timing client during step 6.
