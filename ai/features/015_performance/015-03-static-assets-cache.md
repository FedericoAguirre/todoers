# User Story: Static Assets Without Per-Request Copy and With Immutable Caching

**Feature:** 015-03 · **Branch:** `015_03_static_assets_cache` · **Estimated Development Time: 60 minutes** (20 implementation + 15 tests + 15 verification + 10 documentation)

## Context

The performance analysis of 2026-12-08 (codebase at `main` v1.2.0) found that `asset()` in `src/views/layout.rs` serves the vendored assets (CSS, `htmx.min.js`, three JS modules) from `include_str!` / `include_bytes!` statics — already embedded in the binary, no disk I/O — but copies the full bytes on every request (`.to_vec()`), and sends no `Cache-Control` header, so the browser re-downloads them on every full page load.

## User Story

As a user navigating the app, I want the stylesheet and scripts to be downloaded once and reused from the browser cache, so every page after the first loads without re-fetching assets — with the same bytes served as today.

## Acceptance Criteria

- `asset()` returns the embedded bytes without copying them (e.g. `Bytes::from_static` or an equivalent zero-copy body); no `.to_vec()` on the asset bytes in the request path.
- Every successful asset response carries `Cache-Control: public, max-age=31536000, immutable`.
- The `Content-Type` values are unchanged (`text/css; charset=utf-8`, `application/javascript; charset=utf-8`).
- Unknown paths still return 404 with no `Cache-Control` header.
- No change to the asset contents, the HTML that references them, or the routes.

## Architectural Notes

- This is a view-layer change only: `src/views/layout.rs` (`asset()`).
- `immutable` is safe here because the assets are embedded at compile time: their bytes change only when a new binary is deployed, and a deploy changes the served content atomically with the HTML that references it. There is no versioned filename to keep in sync.
- Do not add `ETag` or `Last-Modified` handling: with `immutable` + one-year `max-age` the browser will not revalidate within the year, so conditional-request support adds nothing.

## Tests

- Existing layout/view tests stay green.
- Add a test asserting an asset response has the `Cache-Control: public, max-age=31536000, immutable` header and the exact embedded bytes, and a test asserting an unknown path returns 404 without that header.

## Verification

- Run the full suite (`cargo test`), `cargo fmt`, `cargo clippy` (no warnings).
- Manual pass on macOS: load `/` twice and confirm in the browser network tab (or with `curl -I`) that `styles.css` and `htmx.min.js` are served from cache on the second load with the new header. Repeat the happy path on the Pi.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 015_03_static_assets_cache
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in the `timing.csv` file (repository root) when the work is done: one row for this story with the columns `Feature,MinutesEstimation,AIModel,Start,End,SpecMisses,FixesStart,FixesEnd,Fixes,Notes`. Use `Feature=015_03_static_assets_cache`, `MinutesEstimation=60`, and record the actual start/end timestamps plus any spec misses or fixes.
