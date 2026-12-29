# User Story: Extract `crates/todo-domain` as the Shared Contract

**Feature:** 020-02 · **Branch:** `020_02_todo_domain` · **Estimated Development Time: 210 minutes** (110 implementation + 60 tests + 40 verification)

## Context

The CDC event schema and the `Todo` model currently live inside the web app (`src/models/todo.rs`, `src/data/change_event.rs`). The consumer must parse exactly what the producer emits; copying those types into a second app would recreate the divergence risk the monorepo exists to eliminate. This task extracts them into `crates/todo-domain`, the one crate both apps depend on.

## Decision (binding)

- `crates/todo-domain` contains: the `Todo` model with its field conversion (`to_fields`/`from_fields`, including `id`, `version`, and `time_minutes` semantics from 017/018), the `ChangeEvent` type with its flat stream-field serialization/parsing and validation (schema v1, `time_minutes` required integer `0..=10080`, unknown `op` or `v != 1` rejected), and the stream key constant `todo:changes`.
- The crate has **no** Axum, HTTP, HTMX, or Redis-client dependency. It is pure types and conversion; redis-rs types never appear in its public API (field maps are plain string maps).
- The web app depends on `todo-domain` and re-exports or imports from it; behaviour, routes, rendering, and stored formats are byte-identical. The repository decorators, Redis repositories, services, and controllers stay in `apps/todoers`.
- Validation strictness is preserved exactly: event parsing stays strict (018-02), TODO hash reading stays tolerant for legacy fields (017/018-01). Extraction must not "harmonize" the two paths.

## User Story

As the maintainer adding a stream consumer, I want the Todo model and CDC event contract in a shared domain crate, so producer and consumer compile against one definition and schema changes break the build instead of production.

## Acceptance Criteria

- `cargo tree -p todo-domain` shows no axum, tower, or redis crates.
- All existing model/event tests move with the code and pass in the crate; the web app's full suite stays green with no test-count loss.
- Round-trip properties hold in the crate: event serialize→parse is lossless for every `op`, including `time_minutes` `0` and `45`, empty `cloned_from`, and Unicode descriptions; invalid events (missing/negative/fractional/over-cap `time_minutes`, unknown `op`, wrong `v`) fail parsing with the same errors as before.
- No stored format changes: TODO hashes and `todo:changes` entries written after the extraction are field-for-field identical to before, verified against Docker Redis.
- AGENTS.md updated in the same change: workspace layout, where the contract lives, and the rule that schema changes start in `todo-domain`.

## Architectural Notes

- If `Todo` conversion needs types only the app has (e.g. view helpers), the conversion stays and the helper stays behind; the crate boundary is drawn at persistence formats, not at every method on the struct.
- Keep the crate's public API small and documented: this is the contract surface future schema v2 work will negotiate with.
- Do not add serde "for later". Flat field maps are the format (018 decision); a JSON payload remains rejected.

## Tests

- Moved unit tests for model and event conversion, plus the invalid-input cases from 018-02.
- Web app suite green end to end, including live Redis tests serially.

## Verification

- `cargo test` from root (all members), `cargo fmt`, `cargo clippy` clean.
- Manual: edit a TODO against Docker Redis (DB 1), inspect the hash and the new `todo:changes` entry with `redis-cli`; fields match the 018 schema table exactly.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 020_02_todo_domain
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=020_02_todo_domain`, `Kind=implementation`, `MinutesEstimation=210`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
