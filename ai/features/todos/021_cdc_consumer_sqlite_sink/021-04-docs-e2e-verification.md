# User Story: Documentation and End-to-End Verification of the SQLite Sink

**Feature:** 021-04 · **Branch:** `021_04_docs_e2e` · **Estimated Development Time: 90 minutes** (50 implementation + 10 tests + 30 verification)

## Context

Closing task for feature 021: make the sink operable from documentation alone and prove the whole path — web app → Redis Stream → consumer → SQLite — end to end, locally and as deployed on the Pi.

## Decision (binding)

- README gains a CDC sink section: architecture (producer → `todo:changes` → group `cdc-sqlite` → batch checkpoint → `todos_log`), the `todos_log` and `todos_log_dead_letter` schemas, every consumer env var (`CDC_SQLITE_PATH`, `CDC_CHECKPOINT_SECS`, `CDC_BATCH_MAX`, plus the 020 set), local run instructions (Docker Redis DB 1), Pi deployment summary, backup note, and the at-least-once + idempotent-insert contract.
- AGENTS.md updated: sink architecture, group name and why it differs from 020's, commit-before-ACK rule, system-SQLite linking decision (no `bundled`), schema-change procedure (bump `schema_version`, migrate in store open).
- Feature folder moves to `ai/features/done/` when the feature closes, following the existing convention.

## User Story

As the maintainer (and future BI builder), I want the sink documented and verified end to end, so Metabase work starts from a trusted `todos_log` instead of rediscovering its semantics.

## Acceptance Criteria

- README and AGENTS.md describe the sink accurately enough to operate, back up, and reset it (including how to force a full replay: reset group `cdc-sqlite` to `0`, rows absorb idempotently) without reading code.
- End-to-end locally: create, edit, complete, reopen, delete a TODO through the web app; after one checkpoint, `todos_log` holds five rows with the correct `op` sequence, `time_minutes` preserved, and `XPENDING` is 0.
- Replay check: resetting the group and re-running inserts 0 new rows.
- Dead-letter check: a hand-crafted malformed stream entry appears in `todos_log_dead_letter` and nowhere else.
- Pi state confirmed after 021-03 deploy: row count vs `XLEN` recorded in the PR.

## Architectural Notes

- Documentation states the freshness bound honestly: BI sees data up to ~10 s behind the stream, by design.
- The next feature (Metabase) reads `todos_log` read-only over WAL; nothing in the docs should promise views or models that don't exist yet.

## Tests

- No new unit tests; documentation accuracy checked against the running system during verification.
- Full workspace suite green.

## Verification

- `cargo test` from root, `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` clean.
- Manual end-to-end pass per acceptance criteria, results recorded in the PR description.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 021_04_docs_e2e
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=021_04_docs_e2e`, `Kind=implementation`, `MinutesEstimation=90`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
