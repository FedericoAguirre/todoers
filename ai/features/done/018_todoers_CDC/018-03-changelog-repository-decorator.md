# User Story: ChangeLogRepository Decorator and Op Classification

**Feature:** 018-03 · **Branch:** `018_03_changelog_decorator` · **Estimated Development Time: 180 minutes** (90 implementation + 60 tests + 30 verification)

## Context

With stable identity (018-01) and the event writer (018-02) in place, this task turns capture on: a `ChangeLogRepository` decorator wraps the Redis repository the same way `CachedTodoRepository` does (015-06), classifies each write into an op by comparing before/after state, and appends the event atomically with the write. From this task onward, every TODO change in production is recorded.

Decorator order in `main.rs` matters: `CachedTodoRepository` must wrap `ChangeLogRepository`, which wraps the Redis repository. A failed CDC write must not invalidate the reports cache (nothing changed), and cache invalidation must observe only successful, recorded writes.

## Decision (binding)

- Op classification by state diff, per the feature index: no prior TODO → `created`; `is_done` false→true → `completed`; true→false → `reopened`; other field change — including a `time_minutes`-only edit — → `updated`; removal → `deleted`. A save whose after-state equals the before-state emits **no event** (autosave keystrokes that change nothing must not flood the history, and re-saving the same minutes is a no-op).
- Before building the atomic unit, validate the after-state `time_minutes`: it must be a whole integer `0..=10080`. Missing or invalid values abort the write with the repository's error contract: no data change, no event, no cache invalidation. The existing minutes handler already rejects invalid user input; this is defense in depth so no other caller can bypass the guarantee.
- Clone and import construct TODOs with `time_minutes = 0` per 017, so their `created` events carry `time_minutes=0`; the source day's minutes are never copied. Editing minutes on an existing TODO produces an `updated` event whose after-state carries the new value.
- Intent that diffing cannot see — clone and import — travels through one new trait method with a default implementation:

  ```rust
  async fn save_many_tagged(
      &self,
      todos: &[Todo],
      source: ChangeSource,           // App | Clone | Import
      cloned_from: &[(u64, u64)],     // (new_id, source_id) pairs, clone only
  ) -> Result<(), String> {
      self.save_many(todos).await     // default: untagged behaviour
  }
  ```

  Only `ChangeLogRepository` overrides it. `clone_day` and the import service switch to the tagged call; every other caller is untouched. Events from clone carry `op=created`, `source=clone`, and `cloned_from`; import carries `op=created` (or `updated` when overwriting an identical slot is not possible — import writes fresh ids per 018-01, so always `created`), `source=import`.
- `delete_for_date` emits one `deleted` event per removed TODO, carrying its last known state, in the same atomic unit as the deletions. The day counter key (`todo:YYYYMMDD:next`) is not a TODO and emits nothing.
- `set_done` reads the current TODO first (one extra round trip) so the event carries full after-state and classification sees the transition. Toggling to the state it already has emits no event.
- Reads (`get`, `list_for_date`, `list_all`, `has_recorded`, `allocate_added_priority`) delegate unchanged and emit nothing.

## User Story

As the user of todoers, I want every creation, edit, completion, reopening, clone, import, and deletion recorded automatically with a timestamp, so the history is complete without me doing anything differently.

## Acceptance Criteria

- With the decorator wired in `main.rs`, each of these produces exactly the specified events in `todo:changes`: add TODO (`created`, source `app`); edit description/category (`updated`); edit `time_minutes` only (`updated`, with the new value in the after-state); toggle done (`completed`, then `reopened` on untoggle); clone a day (one `created` per copy, source `clone`, `cloned_from` set, `time_minutes=0`); import a file (one `created` per imported TODO, source `import`, `time_minutes=0`); overwrite a day by import (`deleted` events for the replaced TODOs, then `created` for the new ones); delete a day (`deleted` per TODO).
- A no-op save (identical fields, including identical `time_minutes`) and a redundant `set_done` emit no event.
- Every emitted event contains a valid `time_minutes` in `0..=10080`. A save attempting a missing or invalid value fails validation, leaves the data and stream untouched, and returns the repository error; no event is fabricated with `0` or a clamped value.
- No event or TODO hash contains an `hours`, `minutes`, `duration`, `elapsed`, or `active_time` attribute alongside `time_minutes`.
- If the atomic unit fails, the data is unchanged, no event exists, the error propagates to the caller exactly as a repository error does today, and the reports cache is not invalidated.
- Reports, export, gadget, and all pages behave exactly as before; the only new observable is the stream growing.
- Event `ts` values are non-decreasing in stream order for writes issued by the app.
- `MemoryTodoRepository` remains usable unwrapped in tests; the decorator is unit-tested over it with an in-memory event sink, mirroring how `CachedTodoRepository` is tested.

## Architectural Notes

- The read-before-write in the decorator is a deliberate trade: one extra `HGETALL` per write buys full after-state events and correct classification. The app is single-user and single-process, so the read/write race that would matter in a multi-writer system does not exist here; say so in a code comment so a future reader does not "fix" it into a transaction script.
- Bulk paths (`save_many`, clone, import, `delete_for_date`) build one atomic unit per existing batch chunk, events included, preserving 015-05's round-trip discipline: no per-TODO round trips are reintroduced.
- Classification lives in the decorator, not the service: services keep expressing intent through existing calls, and only clone/import learn one new tagged call. If a future op needs intent the diff cannot see (e.g. "postponed"), extend `ChangeSource`/tagging then, not now.
- `time_minutes` validation belongs at the decorator boundary (and in `ChangeEvent` construction), not in a new parallel field. Document in code why a minutes-only change is `updated` and why a no-op minutes save is suppressed.
- Update AGENTS.md in the same change: §3 gains the CDC rules (decorator order, op classification, no-op suppression, failure policy, `time_minutes` validation and no-duplicate-time-field rule); §8 definition of done gains "writes go through the repository trait so CDC capture is not bypassed" if not already implied.

## Tests

- Decorator unit tests over the memory repository: every op classification, a `time_minutes`-only edit produces `updated` with the new value, a no-op minutes save emits nothing, clone/import events carry `0`, no-op suppression, redundant toggle, clone tagging with `cloned_from`, import tagging, delete-day fan-out, invalid/missing minutes abort the atomic unit, failure leaves data and stream untouched.
- Handler-level test: create + set minutes + toggle + clone through the real routes produces the expected event sequence, including `time_minutes` in each event.
- Cache interaction test: a failed write through the full decorator stack does not invalidate the reports cache; a successful one does.
- Assert no event contains `hours`, `minutes`, `duration`, `elapsed`, or `active_time`.
- Full existing suite stays green.

## Verification

- `cargo test`, `cargo fmt`, `cargo clippy` (no warnings).
- Manual pass on macOS against Docker Redis: perform each operation above and read `todo:changes` with `redis-cli XRANGE`; confirm ops, sources, ids, timestamps, and `time_minutes` (including `0` on clone/import and the edited value on an `updated` event). Deploy to the Pi and repeat the happy path; confirm the stream exists in DB 0 and grows only on writes.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 018_03_changelog_decorator
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=018_03_changelog_decorator`, `Kind=implementation`, `MinutesEstimation=180`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
