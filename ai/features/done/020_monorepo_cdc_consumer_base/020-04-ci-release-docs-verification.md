# User Story: Per-App CI/Release, Documentation, and End-to-End Verification

**Feature:** 020-04 · **Branch:** `020_04_ci_release_docs` · **Estimated Development Time: 120 minutes** (60 implementation + 20 tests + 40 verification)

## Context

The workspace now holds two deployables sharing one contract crate. This closing task makes the monorepo operable: CI that builds and tests the workspace, releases that can ship each binary independently, documentation that records the layout and the consumer's contract, and an end-to-end pass proving producer and consumer work together.

## Decision (binding)

- CI runs `cargo fmt --check`, `cargo clippy`, and `cargo test` for the whole workspace on every PR; path filters may skip the Pi cross-compile for docs-only changes but never skip tests for `crates/todo-domain` changes — a contract change must test both apps.
- Release workflow builds each binary by package (`-p todoers`, `-p cdc-consumer`) for the Pi target; artifacts are named per app so deploying one never implies the other. Versioning stays per package.
- README gains a workspace section: layout, how to run each app locally (Docker Redis DB 1), consumer configuration env vars, and the at-least-once/replay contract. AGENTS.md records the monorepo rules from the feature index (apps never depend on apps; schema changes start in `todo-domain`; independent deploys).
- A `systemd` unit example for `cdc-consumer` on the Pi is documented (not installed by this task): restart on failure, env file for Redis DB index, journal logging.

## User Story

As the maintainer operating two deployables from one repo, I want CI, releases, and docs that treat them as independent binaries over a shared contract, so the monorepo stays an asset instead of coupling every change to every deploy.

## Acceptance Criteria

- A PR touching only `apps/cdc-consumer` runs the full workspace tests and builds both binaries; a PR touching `crates/todo-domain` visibly tests both apps.
- Release artifacts for `todoers` and `cdc-consumer` are produced independently and named unambiguously; the existing Pi deploy path for the web app still works.
- README and AGENTS.md describe the layout, the consumer env vars (`CDC_CONSUMER_NAME`, `CDC_START_ID`, `CDC_BATCH_SIZE`, `CDC_BLOCK_MS`, `CDC_STREAM_KEY`, Redis URL/DB), and the ACK/replay contract accurately enough to operate without reading code.
- End-to-end: web app + consumer against Docker Redis — create, edit, complete, reopen, delete a TODO; consumer logs five events in order with correct `op` sequence; restart consumer, no reprocessing; `XPENDING` is 0.

## Architectural Notes

- Do not add a monorepo tool (no Nx/Turborepo/Bazel): Cargo workspaces plus path filters are sufficient at this scale, and every added tool is Pi maintenance.
- The future BI feature (sink + Metabase) starts from the `ChangeHandler` seam and the `analytics/` folder reserved in the index; this task creates neither.

## Tests

- No new unit tests; CI configuration is verified by a real PR run.
- Existing workspace suite green.

## Verification

- Open the PR and confirm CI jobs pass with the new layout; download or locally build both release artifacts for the Pi target.
- Manual end-to-end pass per the acceptance criteria; record results in the PR description.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 020_04_ci_release_docs
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=020_04_ci_release_docs`, `Kind=implementation`, `MinutesEstimation=120`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
