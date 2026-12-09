# TODOS Constitution

## Core Principles

### I. MVC Architecture with Redis Data Access Layer
The application MUST strictly follow the Model-View-Controller (MVC) pattern at all
times. A dedicated data access layer MUST encapsulate all Redis persistence: no
controller, view, or handler MAY issue Redis commands directly. Models own domain
data and business rules, views render presentation only, and controllers mediate
every input and state change. The data access layer is the sole boundary to Redis.

**Rationale:** Separation of concerns keeps persistence testable and replaceable,
and prevents storage details from leaking into presentation code.

### II. Justified Rust Dependencies
Every crate added to the Rust project (`Cargo.toml`) MUST be fully justified before
it is accepted. The justification MUST state the concrete need, show that the
standard library or an existing dependency cannot satisfy it, and be recorded in
the relevant spec or plan. Unused or convenience-only crates MUST be removed.

**Rationale:** A minimal dependency surface reduces supply-chain and build risk and
forces deliberate architectural choices.

### III. Single Self-Contained Stylesheet
All styling MUST live in one main stylesheet: CSS rules, Tailwind directives, theme
tokens, resets, and custom utilities. Component- or page-scoped style files MUST NOT
be created. Inline `style` attributes SHOULD be avoided except where a value must be
computed at runtime.

**Rationale:** A single source of truth prevents conflicting rules, simplifies
maintenance, and makes visual review tractable.

### IV. WCAG Compliance and Responsiveness
All forms, pages, and interactive elements MUST meet WCAG 2.1 Level AA at minimum
and be responsive across device sizes. This includes keyboard operability, visible
focus indicators, sufficient color contrast, semantic markup, a programmatic label
for every control, and layouts that reflow without horizontal scrolling at narrow
widths.

**Rationale:** Accessibility and responsiveness are release gates, not optional
enhancements; they ensure the app is usable by people with disabilities and on any
device.

### V. Accessible Form for Every Feature
Every new feature MUST include a corresponding form within the application, and that
form MUST satisfy Principle IV. The form MUST expose all feature inputs with labels,
validation feedback, and error messages programmatically associated with their
fields. A feature without an interactive form MUST have a documented, approved
exception.

**Rationale:** Guarantees that every capability can be exercised through an
inclusive interface rather than being reachable only to some users.

### VI. Modular, Reusable JavaScript
All JavaScript MUST reside in its own module or folder, separate from markup and
styling. Behavior MUST be exposed as reusable modules with explicit exports; shared
logic MUST be factored into common helpers instead of duplicated. Inline `<script>`
blocks SHOULD be avoided.

**Rationale:** Modular client-side code is easier to test, reuse, and maintain.

## Technology Stack
The application is a TODOS (task management) web app implemented in Rust (edition
2024, Cargo package `todoers`). Redis is the persistence store and MUST be reached
exclusively through the data access layer required by Principle I. Presentation uses
a single main stylesheet for CSS/Tailwind (Principle III) and modular JavaScript
(Principle VI). Deviations from this stack MUST be approved through the Governance
amendment procedure.

## Development Workflow & Quality Gates
Every change MUST be reviewed against all Core Principles before merge. A change
MUST NOT be merged unless it provides: (1) written justification for any new Cargo
dependency, (2) confirmation that styling changes stay in the single main stylesheet,
(3) accessibility verification (keyboard operation, contrast, labels, responsive
reflow) for affected UI, and (4) an accessible form for any added feature or an
approved exception. Reviewers MUST verify that Redis access remains confined to the
data access layer.

## Governance
Amendments to this constitution MUST be documented in a version-controlled change
with a before/after rationale, approved by the project maintainer, and include a
migration plan for work already in progress. All reviews MUST verify compliance with
the Core Principles; any deviation MUST be justified in writing and approved.
Versioning follows Semantic Versioning: MAJOR for removal or redefinition of a
principle, MINOR for a new principle or materially expanded guidance, and PATCH for
clarifications and non-semantic refinements.

**Version**: 1.0.1 | **Ratified**: 2026-11-28 | **Last Amended**: 2026-12-08

## Amendment History

### 1.0.1 (2026-12-08) — PATCH

- **Before:** Principle II (Justified Rust Dependencies) required a written
  justification for every new crate; no crate was pre-approved.
- **After:** `tower-http` is approved **for HTTP response compression only**
  (`CompressionLayer`, features `compression-gzip`/`compression-deflate`/
  `compression-br`). Rationale: the standard library has no HTTP compression,
  Axum 0.8 bundles no compression layer, and no existing dependency compresses
  HTTP bodies; `tower-http` is the standard Tower/Axum middleware crate,
  maintained alongside Axum, pure Rust with no native build step, so the armv6l
  cross-compile is unaffected. `compression-zstd` stays excluded (native
  dependency). Full justification:
  `ai/features/015_performance/015-07-http-compression-tower-http.md`.
- **Scope:** no principle is redefined or removed; Principle II's justification
  requirement stays in force for every future crate. This is a clarification
  recording an approved justification, hence PATCH.
- **Migration plan for work in progress:** none needed — the dependency is
  additive (one router layer); existing branches are unaffected.
