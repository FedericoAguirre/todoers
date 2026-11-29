# Research: Daily TODO Management

**Branch**: `001-daily-todo-management` | **Date**: 2026-11-28

All Technical Context decisions below are resolved; no `NEEDS CLARIFICATION` markers remain.

## Development Environment

- **Decision**: Develop on macOS (MacBook Pro M3, arm64) using stable Rust 1.85+ with edition 2024, matching the existing `Cargo.toml` (`todoers`).
- **Rationale**: The repository is already a Rust edition-2024 crate; staying on stable avoids toolchain surprises and satisfies the constitution's technology stack.
- **Alternatives considered**: Switching edition or using nightly — rejected (no requirement, adds instability).

## Web Framework and Runtime

- **Decision**: Use `axum` for HTTP routing and SSR responses, with `tokio` as the async runtime.
- **Rationale**: Axum is explicitly required by the requester, integrates cleanly with `tokio`, and makes it straightforward to return either a full HTML page or a small HTMX fragment from the same handler.
- **Alternatives considered**: `actix-web` (different ecosystem, no advantage here); `warp` (less ergonomic routing); a synchronous framework (would not meet the required stack).

## Redis Client and Data Access Boundary

- **Decision**: Use the `redis` crate with its async/Tokio feature, instantiated only in `src/data/redis_client.rs`. Repository implementations in `src/data/` are the only modules that send commands. Expose `TodoRepository` and `CategoryRepository` traits; provide in-memory fakes for tests.
- **Rationale**: Satisfies Constitution Principle I by giving Redis a single, replaceable boundary and allows unit/integration tests without a live server. The `redis` crate speaks the Redis 6.2.6 RESP protocol used by both environments.
- **Alternatives considered**: `deadpool-redis` (extra pooling crate unnecessary for a single-user app), `fred` (larger API surface), direct Redis calls in controllers (explicitly forbidden by the constitution).

## Date and Weekday Handling

- **Decision**: Use the `chrono` crate to parse `YYYY-MM-DD` and compute the weekday with `number_from_monday()`, producing the required 1–7 value.
- **Rationale**: The standard library has no date type; correct ISO parsing and Monday-based numbering are core to the data model ("weekday: 1–7 starting on Monday"). The supplied example (2026-11-26 → weekday 4, Thursday) is verified by this method.
- **Alternatives considered**: `time` crate (equivalent but no advantage and different API churn); manual calendar arithmetic (error-prone around leap years).

## Server-Side Rendering Approach

- **Decision**: Render HTML with typed functions in `src/views/` that build markup strings and use a small internal `escape_html` helper. No template-engine crate is added.
- **Rationale**: The UI is small and mostly fixed-structure pages/rows; hand-built typed views avoid an extra dependency while keeping all markup generation in the view layer (Constitution Principle I). HTML escaping is centralized so user-entered descriptions and category names cannot inject markup.
- **Alternatives considered**: `tera` or `minijinja` template crates (would add a dependency that this small UI does not need); client-side rendering (conflicts with the SSR requirement).

## HTMX Interaction Pattern

- **Decision**: Use HTMX attributes for all edits: `hx-patch` on description inputs with `hx-trigger="change"` (and `keyup changed delay:300ms` for responsiveness), `hx-patch` on category selects with `hx-trigger="change"`, `hx-patch` on done checkboxes, `hx-post` for add-row and add-category. Responses are small HTML fragments or empty 200s with out-of-band (OOB) swaps for refreshed category options.
- **Rationale**: This directly implements "persist immediately upon editing" with no explicit save button and keeps behavior declarative in the markup. It also minimizes custom JavaScript (Constitution Principle VI).
- **Alternatives considered**: A full single-page app (rejected: violates SSR requirement and adds a large JS surface); hand-written `fetch` calls in a JS module (more code and duplicated state handling).

## Styling

- **Decision**: Keep Tailwind as a build-time CLI step. `tailwind.css` is the input containing Tailwind directives, resets, theme tokens, and custom utilities; the build emits exactly one shipped stylesheet, `static/styles.css`. No CDN, no per-component CSS files, no inline `style` attributes except runtime-computed values.
- **Rationale**: Satisfies Constitution Principle III and works offline on the Raspberry Pi. A single file is simple to review and cache.
- **Alternatives considered**: Tailwind CDN at runtime (rejected: needs internet and violates single-stylesheet governance); separate CSS per view (forbidden by constitution).

## JavaScript Modules

- **Decision**: Ship `static/js/dom.js`, `todo-form.js`, and `category-picker.js` as ES modules with named exports, loaded from the layout with `<script type="module" src="/js/...">`. No inline `<script>` blocks.
- **Rationale**: Satisfies Constitution Principle VI and keeps shared helpers reusable. Module behavior is limited to progressive enhancement (client-side validation feedback and focus management); persistence stays server-side via HTMX.
- **Alternatives considered**: Inline scripts (forbidden); a bundled framework (unnecessary and would add build tooling).

## Redis Environments and Configuration

- **Decision**: Read `REDIS_URL` (default `redis://127.0.0.1:6379/0`) and `REDIS_DB` from the environment. Development targets `192.168.100.254:6379` database `1`; production targets the Pi's local Redis `127.0.0.1:6379` database `0`. The same binary is used in both; only environment values differ.
- **Rationale**: The requester specified different database indexes per environment. Externalizing configuration prevents hardcoded addresses and lets the CI-built binary be deployed unchanged.
- **Alternatives considered**: Hardcoded URLs per build profile (would require separate binaries and risk deploying the wrong endpoint); a config file bundled with the binary (extra deployment artifact).

## Redis Command Compatibility

- **Decision**: Use only `HSET`, `HGETALL`, `HEXISTS`, `SADD`, `SMEMBERS`, and `SISMEMBER`, all available in Redis 6.2.6.
- **Rationale**: TODO records are hashes keyed by `todo:YYYYMMDD:priority:N`; categories are a set at `category:list` with unique elements. These commands cover create/read/update and duplicate prevention without extra features.
- **Alternatives considered**: JSON documents or sorted sets (would add serialization complexity and are not needed for numeric priority lookup via the key).

## Cross-Compilation and Deployment

- **Decision**: GitHub Actions builds release binaries for `arm-unknown-linux-gnueabihf` (armv6l, 32-bit) and `x86_64-unknown-linux-gnu`. Use a Docker-based cross-build helper (`cross`) on an Ubuntu runner for the armv6l target; upload both artifacts. Deploy by copying the arm binary to the Pi over SSH, where it runs against local Redis.
- **Rationale**: The Pi is armv6l with 32-bit Raspbian Bullseye and cannot compile a Rust project comfortably; cross-compiling in CI keeps the Pi runtime-only. A containerized cross toolchain avoids installing an armhf linker on macOS.
- **Alternatives considered**: Native compilation on the Pi (very slow and fragile), installing an armhf linker manually on every developer Mac (inconsistent), interpreted runtime (contradicts the single-binary deployment requirement).

## Security Posture of Unauthenticated Redis

- **Decision**: Treat both Redis instances as trusted-LAN-only services. Document that the development host and the Pi must not expose port 6379 to untrusted networks; the app binds to the local LAN interface and performs no user authentication because it is a single-user local tool.
- **Rationale**: The requester explicitly specified Redis without authentication. This is acceptable only with a network-boundary assumption; making that assumption explicit prevents accidental public exposure.
- **Alternatives considered**: Adding Redis AUTH or application login (out of scope and contradicts the supplied deployment description); exposing the Pi directly to the internet (rejected as unsafe).

## Performance Targets

- **Decision**: Targets are: day page for up to 20 TODOs renders in <500 ms on the Raspberry Pi 2 over the LAN, auto-save acknowledged in <300 ms, category add reflected in <300 ms.
- **Rationale**: The requester gave no explicit numbers; these are modest, measurable targets appropriate for a small single-user app on armv6l hardware and serve as release gates in `quickstart.md`.
- **Alternatives considered**: Leaving performance unmeasured (would make the success criteria untestable); desktop-class targets (unrealistic on the Pi 2).

## Testing Strategy

- **Decision**: Use `cargo test` only. Unit tests cover model rules (weekday, priority, category uniqueness); integration tests drive the Axum router in-process against in-memory repository fakes and assert the documented HTTP/HTMX contract. A live Redis smoke test is described in `quickstart.md` but is not part of automated CI.
- **Rationale**: Satisfies Constitution Principle II by avoiding extra test crates while still providing deterministic, fast tests that do not depend on a network Redis.
- **Alternatives considered**: `axum-test` or a Redis-spawning test crate (extra dependencies without a concrete need); manual-only testing (not repeatable).

## Dependency Justifications

Per Constitution Principle II, every crate added to `Cargo.toml` is justified here. None of these needs can be satisfied by the standard library or an already-present dependency.

| Crate | Concrete need | Why std / existing deps cannot satisfy it | Alternatives rejected |
|-------|---------------|-------------------------------------------|-----------------------|
| `axum` | HTTP routing, SSR request/response handling, HTMX fragment responses | No HTTP server in std; required by requester | `actix-web`, `warp` — no advantage for this app |
| `tokio` | Async runtime required by Axum and the async Redis client | std has no async runtime | `async-std` — weaker Axum integration |
| `redis` | Redis protocol client for hashes and sets | std has no Redis client; no existing dependency | `deadpool-redis`, `fred` — unnecessary surface for single-user app |
| `chrono` | ISO `YYYY-MM-DD` parsing and Monday-based weekday (1–7) | std has no date type; manual arithmetic error-prone | `time` — no advantage; manual calculation rejected |
| `async-trait` | Send-able boxed futures so repository traits can be used as trait objects in Axum state | Native `async fn` in traits does not guarantee `Send` futures for `dyn` trait objects; Axum requires `Send` handlers | Generic handlers over native async traits (larger handler boilerplate); concrete-only repositories (loses the testable data-access boundary) |

Non-crate assets (not added to `Cargo.toml`): HTMX and Tailwind are vendored static files, downloaded once and committed; they add no Rust dependency and support offline operation on the Pi.
