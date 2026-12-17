# User Story: Category Membership Check via SISMEMBER

**Feature:** 015-08 · **Branch:** `015_08_category_sismember` · **Estimated Development Time: 45 minutes** (15 implementation + 15 tests + 15 verification and documentation)

## Context

The performance analysis of 2026-12-08 (codebase at `main` v1.2.0) found that `contains()` in `src/data/redis_category_repository.rs` answers "is this name a category?" by loading the whole category set with `SMEMBERS` (`list()`) and searching it in memory. The set is tiny today (a handful of names), so this is a micro-optimisation — but Redis has a dedicated O(1) command for exactly this question, and the fix is one command.

## User Story

As a user changing a TODO's category, I want the membership check to ask Redis one direct question instead of loading the whole category list, so the check stays O(1) no matter how many categories exist — with exactly the same answers as today.

## Acceptance Criteria

- The Redis implementation of `CategoryRepository::contains` issues `SISMEMBER category:list <name>` and returns its boolean result, instead of calling `list()` (`SMEMBERS`) and searching in memory.
- Invalid names still return `false` (the existing `Category::new` validation runs first, unchanged).
- The `MemoryCategoryRepository` implementation is unchanged (it already searches its in-memory `Vec`).
- The `contains` contract on the trait is unchanged; no caller changes.
- No change to the Redis schema or the category list behaviour.

## Architectural Notes

- This is a data-layer change only: `src/data/redis_category_repository.rs` (`contains`). No controller, service, or trait changes.
- Keep the `Category::new(name)` validation before the command, exactly as today, so an invalid name never reaches Redis.
- Do not stack this with 015-02: the category handler keeps calling `contains` the same way; only the command behind it changes.

## Tests

- All existing category repository and handler tests stay green.
- Add a test asserting `contains` returns `true` for a stored category, `false` for an absent one, and `false` for an invalid name.

## Verification

- Run the full suite (`cargo test`), `cargo fmt`, `cargo clippy` (no warnings).
- Manual pass on macOS: change a TODO's category to an existing one and to an unknown one; confirm the first saves and the second still returns 400 "Unknown category". Repeat the happy path on the Pi.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 015_08_category_sismember
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in the `timing.csv` file (repository root) when the work is done: one row for this story with the columns `Feature,MinutesEstimation,AIModel,Start,End,SpecMisses,FixesStart,FixesEnd,Fixes,Notes`. Use `Feature=015_08_category_sismember`, `MinutesEstimation=45`, and record the actual start/end timestamps plus any spec misses or fixes.
