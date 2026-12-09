# User Story: Pipelined Bulk Saves

**Feature:** 015-05 · **Branch:** `015_05_pipelined_bulk_saves` · **Estimated Development Time: 180 minutes** (60 implementation + 60 tests + 30 verification + 30 documentation)

## Context

The performance analysis of 2026-12-08 (codebase at `main` v1.2.0) found that bulk writes save one TODO per round trip. `clone_day` in `src/services/todo_service.rs` calls `repository.save(&copy).await` once per cloned TODO (up to 6 round trips), and the import service in `src/services/import_service.rs` calls `todos.save(todo).await` once per imported TODO inside its per-date loop — a 300-TODO import is 300 `HSET` round trips plus one `delete_for_date` per date. Reads already pipeline (feature 008: `HGETALL` batches of 256); writes do not.

## User Story

As a user cloning a day or importing a monthly file, I want all the writes of one operation to travel in as few round trips as possible, so a large import finishes in seconds instead of one round trip per TODO — with exactly the same stored data as today.

## Acceptance Criteria

- A new trait method `save_many(&self, todos: &[Todo]) -> Result<(), String>` is added to `TodoRepository` in `src/data/traits.rs` and implemented in both `RedisTodoRepository` and `MemoryTodoRepository` (trait first, both implementations — the project rule that keeps the memory-based tests compiling).
- The Redis implementation pipelines the `HSET`s in batches of at most 256 keys per pipeline, mirroring the existing `hgetall_pipeline` / `FETCH_BATCH` pattern in `src/data/redis_todo_repository.rs`.
- `clone_day` uses one `save_many` call for all clones of one operation.
- The import service uses one `save_many` call per imported date (after its `delete_for_date`), instead of one `save` per TODO.
- Error semantics are preserved: on the first failing batch, `save_many` returns `Err` and the caller stops exactly as today (import aborts the whole import with the same error reporting; clone aborts with `CloneError::Storage`).
- An empty slice is a no-op that returns `Ok(())` and issues no Redis command.
- Stored data is identical to the one-by-one path: same keys, same fields, same `is_done = false` on clones, same priorities.
- No change to the Redis schema, routes, or the single-`save` method (it stays for single writes).

## Architectural Notes

- Trait-first design: add the method to the trait, then to both repositories, then switch the two callers. Do not add a connection pool and do not change the `ConnectionManager` clone-per-call pattern.
- Batch size 256 matches the existing read batches; do not invent a different constant without measuring.
- A failed batch must not be silently retried or partially hidden: the error propagates, and the caller keeps its current abort behaviour. Document in code whether a failed batch may have written part of its keys (a pipeline is not atomic) so the import's "aborts on first error" behaviour stays honest.
- The `MemoryTodoRepository` implementation loops over `save` internally; it exists so tests keep compiling and behaving identically.

## Tests

- All existing clone and import tests stay green.
- Add unit tests for `save_many`: empty slice is a no-op; a batch of 257 TODOs is stored completely (crosses the 256 boundary); stored content equals the one-by-one path field for field.
- Add a test proving `clone_day` issues a single bulk write for a full 6-TODO day (counting repository wrapper in the test module), and an import test proving a multi-TODO date is written with one bulk call.

## Verification

- Run the full suite (`cargo test`), `cargo fmt`, `cargo clippy` (no warnings).
- Manual pass on macOS: clone a 6-TODO day and import a monthly file with several hundred TODOs; confirm identical stored data (spot-check keys with `redis-cli`) and a visibly faster import. Repeat the happy path on the Pi.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 015_05_pipelined_bulk_saves
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in the `timing.csv` file (repository root) when the work is done: one row for this story with the columns `Feature,MinutesEstimation,AIModel,Start,End,SpecMisses,FixesStart,FixesEnd,Fixes,Notes`. Use `Feature=015_05_pipelined_bulk_saves`, `MinutesEstimation=180`, and record the actual start/end timestamps plus any spec misses or fixes.
