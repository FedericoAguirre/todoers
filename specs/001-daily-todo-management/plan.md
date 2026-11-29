# Implementation Plan: Daily TODO Management

**Branch**: `001-daily-todo-management` | **Date**: 2026-11-28 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/001-daily-todo-management/spec.md`

## Summary

Build a server-side rendered daily TODO web app in Rust/Axum. Selecting a calendar day renders that day's date, weekday, and priority-ordered TODO rows; rows are created on the fly (six defaults for priorities 1–6), edited with immediate auto-save, assigned a category from a shared unique catalog, and marked done through HTMX-driven form interactions. TODOs are Redis hashes (`todo:YYYYMMDD:priority:N`) and categories are a Redis set (`category:list`). The same binary runs on macOS for development and on a 32-bit Raspberry Pi 2 in production, cross-compiled in CI and deployed over SSH.

## Technical Context

**Language/Version**: Rust stable 1.85+ with edition 2024 (existing `Cargo.toml`, package `todoers`). Cross targets: `x86_64-unknown-linux-gnu` and `arm-unknown-linux-gnueabihf` (armv6l, 32-bit hard-float).

**Primary Dependencies**: `axum` (HTTP routing + SSR responses), `tokio` (async runtime required by Axum), `redis` (async Redis client, sole storage access library), `chrono` (ISO date parsing and Monday-based weekday numbering), `async-trait` (Send-able trait-object futures for the repository boundary). HTMX and Tailwind are vendored frontend assets, not Cargo crates. Each crate is justified in [research.md](./research.md#dependency-justifications) per Constitution Principle II.

**Storage**: Redis, unauthenticated. Development: host `192.168.100.254`, port `6379`, database `1`. Deployment: local instance on the Raspberry Pi, port `6379`, database `0`, Redis 6.2.6. Keys: `todo:YYYYMMDD:priority:N` (hash), `category:list` (set). Endpoint and database are supplied by environment configuration so one binary serves both environments.

**Testing**: `cargo test` for unit tests (models, rules) and in-process router-level tests using in-memory fake repositories; no additional test framework crate. HTMX response contracts in `contracts/http-ui.md` are exercised as acceptance checks in `quickstart.md`.

**Target Platform**: Development on macOS (MacBook Pro M3, arm64). Production on Raspberry Pi 2 Model B, `armv6l`, Raspbian GNU/Linux 11 (bullseye) 32-bit, kernel 6.1.21+, Redis 6.2.6. GitHub Actions cross-compiles release binaries for the Pi (armv6l) and x86_64; the Pi binary is copied over SSH.

**Project Type**: Server-side rendered web application (SSR monolith) with HTMX partial-page updates and Tailwind styling; single deployable binary plus static assets.

**Performance Goals**: Day view for up to 20 TODOs renders in under 500 ms on the Raspberry Pi 2 over the LAN; an auto-save edit is acknowledged in under 300 ms; adding a category is reflected in selectors in under 300 ms.

**Constraints**:
- Redis runs without authentication in both environments; it must remain on a trusted private LAN and must not be exposed publicly (documented security assumption).
- Development and deployment use different Redis database indexes (1 vs 0); never hardcode the endpoint or DB index.
- armv6l is a 32-bit target: the release build must succeed for `arm-unknown-linux-gnueabihf` and produce a binary runnable on kernel 6.1.21+.
- Constitution gates: single data-access boundary for Redis (I), justified dependencies (II), one self-contained stylesheet (III), WCAG 2.1 AA and responsive layout (IV), accessible form for the feature (V), modular JavaScript outside markup (VI).
- Single-user, offline-capable local app; no account system or public exposure in scope.

**Scale/Scope**: One user, one TODO list per day, six default rows plus user-added rows (practically under 20 per day), up to a year of daily records. No multi-user concurrency or geoscale requirement.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Gate | How the design satisfies it |
|-----------|------|-----------------------------|
| I — MVC with Redis data access layer | PASS | `src/data/` is the only place Redis commands are issued; models hold domain rules, views render HTML, controllers mediate requests. Repository traits keep the boundary explicit and testable. |
| II — Justified Rust dependencies | PASS | Every crate (`axum`, `tokio`, `redis`, `chrono`) has a concrete need and an alternatives analysis in `research.md#dependency-justifications`; no convenience-only crates. |
| III — Single self-contained stylesheet | PASS | One `static/styles.css` holds Tailwind output, theme tokens, resets, and custom utilities. No component/page CSS files; no inline `style` attributes except runtime-computed values. |
| IV — WCAG 2.1 AA and responsiveness | PASS | Semantic labels, keyboard operability, visible focus, sufficient contrast, and responsive reflow are design requirements; verified by the manual checks in `quickstart.md`. |
| V — Accessible form for every feature | PASS | The daily TODO screen is a labeled form: description inputs, category selects, done checkboxes, add-category field, and add-row button all have programmatic labels and validation feedback. |
| VI — Modular, reusable JavaScript | PASS | ES modules in `static/js/` with explicit exports and shared helpers; no inline `<script>` blocks. |

**Gate result**: PASS — all six principles satisfied; Phase 0 may proceed. Post-design re-check is recorded at the end of this file.

## Project Structure

### Documentation (this feature)

```text
specs/001-daily-todo-management/
├── plan.md              # This file (/speckit.plan command output)
├── research.md          # Phase 0 output (/speckit.plan command)
├── data-model.md        # Phase 1 output (/speckit.plan command)
├── quickstart.md        # Phase 1 output (/speckit.plan command)
├── contracts/           # Phase 1 output (/speckit.plan command)
│   └── http-ui.md       # HTTP + HTMX interface contract
└── tasks.md             # Phase 2 output (/speckit.tasks command - NOT created by /speckit.plan)
```

### Source Code (repository root)

```text
src/
├── main.rs                      # Bootstrap, router, env config, static file serving
├── config.rs                    # Redis URL / DB index from environment
├── models/
│   ├── mod.rs
│   ├── todo.rs                  # Todo entity, priority/weekday rules, validation
│   └── category.rs              # Category name rules, uniqueness normalization
├── data/
│   ├── mod.rs
│   ├── traits.rs                # TodoRepository, CategoryRepository interfaces
│   ├── redis_client.rs          # Connection setup (only Redis client construction)
│   ├── redis_todo_repository.rs # HSET/HGETALL for todo:YYYYMMDD:priority:N
│   ├── redis_category_repository.rs # SADD/SMEMBERS for category:list
│   └── memory_repository.rs     # In-memory fakes for tests
├── controllers/
│   ├── mod.rs
│   ├── day_controller.rs        # GET day page, POST add row
│   ├── todo_controller.rs       # Auto-save description/category/done
│   └── category_controller.rs   # Add category, duplicate handling
├── views/
│   ├── mod.rs
│   ├── layout.rs                # HTML shell, single stylesheet + JS module tags
│   ├── day_view.rs              # Full page: date, weekday, rows, controls
│   ├── todo_row_view.rs         # Single row HTML / HTMX fragment
│   └── html.rs                  # Shared HTML escaping helper
static/
├── styles.css                   # THE single stylesheet (Tailwind output + custom CSS)
└── js/
    ├── dom.js                   # Shared query/attribute helpers (exports)
    ├── todo-form.js             # Auto-save and add-row behavior (exports initTodoForm)
    └── category-picker.js       # Category add/select behavior (exports initCategoryPicker)
tests/
├── unit/                        # Model and rule tests
└── integration/                 # Router-level tests against fake repositories
.github/workflows/
└── release.yml                  # Cross-compile armv6l + x86_64 release binaries
tailwind.css                     # Tailwind input (directives + custom CSS) for CLI build
```

**Structure Decision**: A single Rust crate with an MVC layering (`models/`, `views/`, `controllers/`) and an isolated `data/` layer is the smallest structure that satisfies Constitution Principle I while keeping cross-compilation simple (one binary). Frontend assets are vendored locally so the Pi never needs a CDN or Node runtime. Repository traits allow tests to run without a live Redis server while keeping all real Redis access inside `data/`.

## Complexity Tracking

No constitution violations were identified; no additional complexity needs justification.

## Post-Design Constitution Check (Phase 1 re-evaluation)

| Principle | Status | Notes |
|-----------|--------|-------|
| I — MVC + data access layer | PASS | Contracts and data model keep Redis operations in the repository implementations; controllers never issue Redis commands. |
| II — Justified dependencies | PASS | No extra crates introduced during design; HTMX/Tailwind are vendored assets, not dependencies. |
| III — Single stylesheet | PASS | One `static/styles.css`; `tailwind.css` is a build input, not a shipped stylesheet. |
| IV — WCAG AA / responsive | PASS | Accessibility requirements are reflected in the HTTP/UI contract and quickstart verification steps. |
| V — Accessible form | PASS | Every interactive control is a labeled form control with validation feedback. |
| VI — Modular JavaScript | PASS | Three ES modules with explicit exports; markup contains only module `<script src>` tags. |

**Final gate result**: PASS — ready for `/speckit.tasks`.
