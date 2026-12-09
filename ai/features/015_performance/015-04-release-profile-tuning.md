# User Story: Release Profile Tuning

**Feature:** 015-04 · **Branch:** `015_04_release_profile_tuning` · **Estimated Development Time: 45 minutes** (15 implementation + 15 verification + 15 documentation)

## Context

The performance analysis of 2026-12-08 (codebase at `main` v1.2.0) found that `Cargo.toml` has no `[profile.release]` section: the release binary is built with Cargo's defaults (no link-time optimisation, default codegen units, symbols kept). The deployed artifact runs on a Raspberry Pi 2 (armv6l, 32-bit), where a smaller binary and a little more runtime speed are worth having for free.

## User Story

As the maintainer deploying to the Raspberry Pi, I want the release binary built with link-time optimisation, a single codegen unit, and stripped symbols, so the deployed artifact is smaller and marginally faster — with no code change and no behaviour change.

## Acceptance Criteria

- `Cargo.toml` gains a `[profile.release]` section with `lto = true`, `codegen-units = 1`, and `strip = true`.
- `cargo build --release` succeeds on macOS and the cross-compiled Pi (armv6l) target still builds in CI.
- The release binary is measurably smaller than before (record before/after sizes in the PR).
- `cargo test` stays green; no source file changes are needed for this story.
- `panic` behaviour is untouched (default `unwind`).

## Architectural Notes

- This is a build-configuration change only: `Cargo.toml`, no source files.
- Trade-off accepted: `lto = true` with `codegen-units = 1` increases release build time (including the CI cross-compile). That cost is paid at build time, not at runtime, and is acceptable for this app.
- Do not change the `dev` profile and do not add a `debug`/`opt-level` override beyond the three settings above.

## Tests

- No new unit tests are required (no code changed). The verification below is the test for this story.

## Verification

- Record the release binary size before and after the change (macOS build).
- Run the full suite (`cargo test`), `cargo fmt`, `cargo clippy` (no warnings).
- Confirm the CI cross-compile for armv6l and x86_64 still passes, and smoke-test the Pi deploy happy path (`GET /` plus one autosave edit) with the new binary.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 015_04_release_profile_tuning
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in the `timing.csv` file (repository root) when the work is done: one row for this story with the columns `Feature,MinutesEstimation,AIModel,Start,End,SpecMisses,FixesStart,FixesEnd,Fixes,Notes`. Use `Feature=015_04_release_profile_tuning`, `MinutesEstimation=45`, and record the actual start/end timestamps plus any spec misses or fixes.
