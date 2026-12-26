# User Story: Stable Identity and Version Field on Every TODO

**Feature:** 018-01 · **Branch:** `018_01_stable_identity` · **Estimated Development Time: 150 minutes** (70 implementation + 50 tests + 30 verification)

## Context

A TODO today is identified only by its slot: the Redis key `todo:YYYYMMDD:priority:N`, mirrored by the `date` and `priority` fields in `src/models/todo.rs`. Reordering, cloning, and importing all move TODOs between slots, so slot identity cannot support a change history: the same task would appear as unrelated fragments. Feature 018 (CDC) needs an identity that survives slot changes, plus a schema version so future hash migrations are explicit instead of inferred from missing fields. Feature 017 already stores `time_minutes` on every TODO; this task must carry that field through identity/version writes without renaming it or introducing a second time-tracking field.

## Decision (binding)

- Every TODO hash gains two fields: `id` (stable identity) and `version` (schema version, written as `1`).
- Ids are sequential integers allocated with `INCR todo:id:seq`. No UUID/ULID crate: the constitution requires justified dependencies, and a counter is monotonic, debuggable in `redis-cli`, and sufficient for a single-user store. Bulk allocation (clone, import) uses `INCRBY` once per batch.
- The id is assigned when a TODO first enters the store (create, clone, import) and never changes afterwards, including across priority changes and date moves. A clone gets a **new** id; the link to its source is recorded by the CDC layer (018-03), not by sharing identity.
- Reads tolerate legacy hashes: missing `id` parses as `None`, missing `version` parses as `0`. Nothing breaks before the baseline backfill (018-04) runs.
- `version` is written as `1` on every save from this task onward, even for a legacy TODO being edited before baseline. Editing a legacy TODO does not assign it an id in this task; identity backfill is 018-04's job, so ids are allocated in exactly one place per path.
- `time_minutes` is the canonical, existing time field from feature 017. Id/version allocation must preserve it exactly (including `0`) and must not add `hours`, `minutes`, `duration`, or any other time-tracking field to the hash. The 017 minutes backfill remains the only writer that fills a missing `time_minutes`; CDC event validation (018-02) is strict even though the TODO read path stays tolerant.

## User Story

As the maintainer building change history on top of the TODO store, I want every TODO to carry a stable id and a schema version, so later tasks can attach events to a task for its whole life and evolve the hash schema safely.

## Acceptance Criteria

- `Todo` gains `id: Option<u64>` and `version: u32`; `to_fields` writes `version=1` always and `id` when present; `from_fields` parses both tolerantly (missing/invalid → `None`/`0`, consistent with the existing tolerant parsing style).
- Creating a TODO through any path (day page add, clone, import) stores a fresh id from `todo:id:seq`; ids are unique across the whole store and strictly increasing in allocation order.
- Editing, toggling, or reordering a TODO preserves its id.
- Clone assigns new ids to the copies; the source day's ids are untouched.
- Import assigns new ids to imported TODOs, including when the import overwrites a day (`delete_for_date` + save): overwritten TODOs' ids are retired, never reused.
- `save_many` with N new TODOs performs one `INCRBY` allocation, not N round trips (015-05 pipelining discipline).
- `time_minutes` round-trips unchanged through every save, clone, import, and identity/version backfill; a TODO stored with `45` still reads `45`, and `0` is written explicitly, never omitted. No `hours`, `minutes`, `duration`, or `elapsed` field is introduced.
- Existing behaviour is unchanged: routes, rendering, reports, export format (CSV columns do not gain id/version in this task), and the 503 contracts all stay as they are.
- `MemoryTodoRepository` mirrors the same id and `time_minutes` semantics so decorator tests in later tasks are meaningful.

## Architectural Notes

- Allocation belongs in the data layer, not the service: the repository is the only component that knows whether a save is a first entry or an update. Recommended shape: `save`/`save_many` check `todo.id`; when `None`, allocate and set it before writing. The `Todo` value the caller holds is not mutated through the trait signature (`&Todo`), so allocation must happen on a clone inside the repository — or the trait grows a return value. Prefer the internal clone; changing every caller for an id nobody displays yet is churn. Revisit if 018-05 needs ids in handlers.
- `allocate_added_priority` is the existing precedent for counter keys (`todo:YYYYMMDD:next`); `todo:id:seq` follows the same pattern at store scope.
- Do not expose ids in HTML, URLs, or CSV in this task. Identity is plumbing until 018-05 reads history by id.
- Update AGENTS.md §3 in the same change: document the `id` and `version` fields, the `todo:id:seq` counter, the legacy-tolerance rule, and that `time_minutes` remains the canonical time field and is preserved unchanged.

## Tests

- Model tests: `to_fields`/`from_fields` round-trip with id+version and `time_minutes` (including `0` and `45`); legacy fields (no id, no version) parse to `None`/`0`; malformed id parses to `None`; the model never emits an `hours`, `minutes`, or `duration` field.
- Repository tests (memory + Redis where the suite already does): create allocates increasing ids; edit/toggle preserves id and minutes; clone copies get new ids and zero minutes per 017; import overwrite retires old ids and starts at zero minutes; `save_many` allocates a contiguous block with one counter operation.
- Full existing suite stays green, especially clone, import, reports, and export.

## Verification

- `cargo test`, `cargo fmt`, `cargo clippy` (no warnings).
- Manual pass on macOS against Docker Redis (DB 1): create, edit, toggle, clone a day, import a file; inspect hashes with `redis-cli HGETALL` and confirm ids/version plus `time_minutes` (including `0` on clone/import); confirm `todo:id:seq` advanced once per created TODO and no `hours`/`minutes`/`duration` field appeared. Repeat the happy path on the Pi after deploy.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 018_01_stable_identity
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=018_01_stable_identity`, `Kind=implementation`, `MinutesEstimation=150`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
