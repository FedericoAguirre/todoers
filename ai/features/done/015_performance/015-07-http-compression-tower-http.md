# User Story: HTTP Response Compression With tower-http

**Feature:** 015-07 · **Branch:** `015_07_http_compression` · **Estimated Development Time: 150 minutes** (45 implementation + 45 tests + 30 verification + 30 documentation)

## Context

The performance analysis of 2026-12-08 (codebase at `main` v1.2.0) found that all HTML responses — full pages, HTMX fragments, the reports page with its tables, and the trend SVG — are sent uncompressed. There is no compression middleware on the router in `src/main.rs`, and nothing in the current dependency tree can compress responses: the standard library has no HTTP compression, and neither Axum nor the `redis` crate provides it. The only way to add it is a new crate.

## Justification for the new crate (recorded here, as Principle II requires)

- **Concrete need:** compress HTTP responses (`gzip`, and `deflate`/`br` if the client offers them) so full pages and the SVG chart transfer fewer bytes.
- **Why nothing in the tree does it:** the standard library has no HTTP compression; Axum 0.8 does not bundle a compression layer; the `redis`, `chrono`, `tokio`, and `async-trait` crates are unrelated to HTTP bodies.
- **Why `tower-http`:** it is the standard middleware crate for the Tower/Axum ecosystem, maintained alongside Axum, and its `CompressionLayer` is the documented way to add compression to an Axum router. One dependency, no new system library, pure Rust (no native build step, so the armv6l cross-compile is unaffected).

## User Story

As a user loading the app (including from outside the local network), I want pages and the trend chart to arrive compressed when my browser supports it, so they load faster — with identical content and no change to the URLs or behaviour.

## Acceptance Criteria

- `tower-http` (with the `compression-gzip` feature, plus `compression-deflate` and `compression-br` if they need no extra system dependency) is added to `Cargo.toml`, and `CompressionLayer::new()` is applied to the router in `src/main.rs`.
- A request with `Accept-Encoding: gzip` receives `Content-Encoding: gzip` on HTML pages and on the trend SVG; a request without that header receives the response unchanged (no `Content-Encoding`).
- The SVG download keeps its existing headers (`Content-Type: image/svg+xml; charset=utf-8`, `Content-Disposition: attachment`, `Cache-Control: no-store`, `nosniff`, `Content-Security-Policy: default-src 'none'`); compression does not alter them.
- Static assets served by `asset()` (015-03) are still served correctly; if their `Cache-Control: immutable` is already in place, compression applies to them the same as to any other response (do not stack this story with 015-03 — each is independently shippable).
- `cargo test`, `cargo fmt`, and `cargo clippy` (no warnings) stay green, and the CI cross-compile for armv6l and x86_64 still passes.
- AGENTS.md and `.specify/memory/constitution.md` are amended as specified below, in the same change.

## Amendments to AGENTS.md and constitution.md (part of this story)

- **AGENTS.md §2** ("New crates must be fully justified"): add `tower-http` as an approved dependency with its one-line reason — response compression via `CompressionLayer`; nothing in the tree compresses HTTP responses.
- **AGENTS.md §8** (Definition of Done): the "No new crate without a written justification" item is satisfied for `tower-http` by the justification recorded in this spec; do not remove the rule.
- **`.specify/memory/constitution.md`**, Principle II (Justified Rust Dependencies): the justification recorded in this spec satisfies the principle as written, so no principle is redefined. Record the change per the constitution's Governance procedure as a PATCH amendment: version `1.0.0` → `1.0.1`, `Last Amended` set to the merge date, with a before/after note stating that `tower-http` is approved for HTTP response compression only, with the rationale above. No other principle changes.

## Architectural Notes

- This is a wiring change only: `Cargo.toml` + `src/main.rs` (one `.layer()` call) + the two documentation files. No handler, service, repository, or view changes.
- Apply the layer to the whole router; do not carve out routes. If a future measurement shows the SVG attachment compresses poorly, that is a follow-up, not part of this story.
- Do not enable the `compression-zstd` feature: it would add a native dependency to the build. `gzip` is the baseline every browser supports.

## Tests

- All existing tests stay green.
- Add a test asserting a request with `Accept-Encoding: gzip` to `/` returns `Content-Encoding: gzip` with a body that decompresses to the same HTML, and a test asserting a request without the header returns no `Content-Encoding` and the same body.

## Verification

- Run the full suite (`cargo test`), `cargo fmt`, `cargo clippy` (no warnings).
- Manual pass on macOS: `curl -H "Accept-Encoding: gzip" -I` on `/` and `/reports/trend.svg` and confirm `Content-Encoding: gzip`; confirm the pages render identically in the browser. Repeat the happy path on the Pi.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 015_07_http_compression
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in the `timing.csv` file (repository root) when the work is done: one row for this story with the columns `Feature,MinutesEstimation,AIModel,Start,End,SpecMisses,FixesStart,FixesEnd,Fixes,Notes`. Use `Feature=015_07_http_compression`, `MinutesEstimation=150`, and record the actual start/end timestamps plus any spec misses or fixes.
