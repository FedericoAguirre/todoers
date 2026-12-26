# Feature 018: Change Data Capture (CDC) — TODO History With Timestamps

**Feature:** 018 · **Branch:** `018_todoers_cdc` (spec) · **Total estimated development time: 870 minutes** across six tasks, none over 240 minutes.

## Purpose

Record every change to a TODO as a timestamped event, so the app gains a durable history and, in the future, can measure task execution times: how long a task takes from creation to completion, how often it is reopened, and how late it closes against its planned date.

This is a history and measurement feature, not a sync feature. There is no external consumer in v1; the event log itself is the product, and metrics are derived from it later without touching the write path again.

Every event also carries the TODO's existing `time_minutes` value (feature 017): the self-reported whole minutes dedicated to the task. It is the only time-tracking attribute in the system, and the CDC read model consumes it for elapsed-effort calculations while keeping timestamp-derived wall-clock metrics separate. No `hours`, `minutes`, `duration`, or `elapsed` field is added to the TODO hash or the event.

## Why this is cheap in todoers

Every write already funnels through one boundary: the `TodoRepository` trait in `src/data/traits.rs` (`save`, `save_many`, `set_done`, `delete_for_date`). The reports cache (015-06) proved the decorator pattern at exactly this boundary. CDC is a second decorator at the same point, so controllers, services, clone, and import need no changes to be captured.

## Decisions (binding for all six tasks)

1. **Mechanism: Redis Streams.** Events are appended with `XADD` to the stream key `todo:changes`. No new infrastructure and no new crate: redis-rs already speaks Streams. Keyspace notifications were rejected (pub/sub, at-most-once, payload is only the key name); polling with diff was rejected (a TODO created and deleted between two polls never existed); AOF/replication tailing was rejected (fragile, disproportionate for a Raspberry Pi app).
2. **Atomicity and failure policy.** The data write and its `XADD` execute in one `MULTI`/`EXEC` (`pipe().atomic()` in redis-rs). If the event cannot be written, the data write fails too. Silent gaps in the history would destroy the measurement purpose, so consistency wins over availability in this single-user app.
3. **Stable identity.** A TODO's slot `(date, priority)` is not an identity: reorder and clone move it. Every TODO hash gains an `id` field, a sequential integer allocated with `INCR todo:id:seq` (no UUID crate; monotonic, debuggable, and the count leak is irrelevant in a personal app). The id never changes for the life of the TODO. A clone is a new TODO with a new id and a `cloned_from` reference to the source id.
4. **Schema version on the TODO.** Every TODO hash gains a `version` field, always written as `1` in this feature. A hash without `version` is legacy v0: reads tolerate it, and the baseline task (018-04) backfills `id` and `version` onto every pre-existing TODO. Future schema changes bump the version and migrate by it.
5. **Event schema v1** (flat stream fields, no JSON payload, no serde dependency):

   | Field | Meaning |
   |---|---|
   | `v` | Event schema version, always `1` |
   | `ts` | Server-generated timestamp, epoch milliseconds UTC |
   | `op` | `created`, `updated`, `completed`, `reopened`, `deleted`, or `baseline` |
   | `todo_id` | Stable id from decision 3 |
   | `date` | Planned date after the change (`YYYY-MM-DD`) |
   | `priority` | Priority after the change |
   | `todo` | Description after the change |
   | `category` | Category after the change |
   | `is_done` | Done flag after the change (`true`/`false`) |
   | `time_minutes` | Self-reported whole minutes after the change, integer `0..=10080`; always present |
   | `cloned_from` | Source todo_id when `op=created` via clone; empty otherwise |
   | `source` | `app`, `clone`, or `import` |

   Events carry the full **after-state** only. The before-state of any event is the after-state of the previous event for the same `todo_id`, so history reconstruction chains events in stream order and payloads stay small. For `deleted`, the fields carry the last known state.

   `time_minutes` is required in the event schema. The event constructor and parser accept only a base-10 whole integer in `0..=10080`; a missing, negative, fractional, non-numeric, or over-cap value is a validation error, never a clamp or a silent `0`. This is deliberately stricter than the TODO read path, which keeps 017's tolerant missing/malformed → `0` parsing for legacy hashes: the decorator always emits the normalized `Todo.time_minutes`, and the 017 minutes backfill runs before the CDC baseline, so a well-formed stream always carries the field. A malformed stream entry fails event parsing instead of fabricating a duration.
6. **Op classification by state diff.** The decorator reads the current state before writing and classifies: no prior TODO → `created`; `is_done` false→true → `completed`; true→false → `reopened`; any other change (including a `time_minutes` change) → `updated`; removal → `deleted`. Intent that cannot be inferred (clone vs. plain create, import) travels through one new default trait method, `save_many_tagged`, specified in 018-03. A write that changes nothing — including re-saving the same `time_minutes` — emits no event.
7. **Timestamps are server time.** `ts` is generated by the app server (`chrono::Utc::now`), never by the client. The stream entry ID Redis assigns is also millisecond-based and gives total order; `ts` is stored explicitly anyway so events stay meaningful if exported. This assumes NTP on the Pi, which is sufficient precision for task timing.
8. **Retention: no trimming in v1.** At personal-app volume (tens of events per day), years of history weigh megabytes. A safety cap of `MAXLEN ~ 100000` (approximate) on `XADD` bounds pathological growth; at 50 events/day that is over five years.
9. **Baseline honesty.** Pre-existing TODOs have no known creation time. The baseline task emits one `baseline` event per existing TODO with `ts` = migration time. Cycle-time metrics must treat baseline-origin tasks separately (their true creation time is unknown); only tasks with a real `created` event yield exact execution times.
10. **Read side is a scan, for now.** History queries `XRANGE` the stream and filter in memory, exactly like `list_all` scans today. A per-TODO index is deferred until measured volume justifies it; the trigger and the design are recorded in 018-05.
11. **`time_minutes` is the single source of task duration.** The TODO hash field from feature 017 is the canonical self-reported duration, in whole minutes (`0..=10080`). CDC events copy it into every after-state; the history and aggregate read model consumes it for elapsed-effort figures. Wall-clock metrics (`lead_time`, `active_time`) stay timestamp-derived and are explicitly labelled as wall-clock, not stored as TODO attributes. No `hours`, `minutes`, `duration`, `elapsed`, or `active_time` field may be added to the hash or event to duplicate this value; any future representation must be mutually exclusive with `time_minutes` and needs its own decision.

## New Redis keys

| Key | Type | Purpose |
|---|---|---|
| `todo:changes` | Stream | The CDC event log |
| `todo:id:seq` | String (counter) | Stable id allocator (`INCR`) |
| `todo:changes:baseline` | String (marker) | Baseline migration done flag (018-04) |

None of these collide with existing scans: day and full-history reads match `todo:*:priority:*`, and `is_valid_todo_key` already rejects anything that is not a TODO slot key.

## Cross-cutting requirement: `time_minutes`

Every task in this feature must preserve and validate `time_minutes`:

- **Presence:** every CDC after-state and every `todo:changes` event contains `time_minutes`, populated from the TODO hash with the correct whole-minute value.
- **Validation:** only integers `0..=10080` are accepted. Missing event fields, negative values, fractions, text, and over-cap values raise a validation error; no clamping or silent defaults in the CDC path.
- **No duplicates:** `time_minutes` is the only per-task time value. No `hours`, `minutes`, `duration`, `elapsed`, or `active_time` attribute is stored on the hash or event. Timestamp-derived metrics remain derived values, not attributes.
- **Tests:** each task's unit tests cover a `time_minutes` case and the invalid/missing cases relevant to it; the full existing suite and the end-to-end lifecycle stay green.
- **Docs:** the feature spec, the CDC folder README, root README, AGENTS.md, and inline comments in the implementation describe the field, its validation, and how the CDC read model consumes it.

## Tasks

| Task | Title | Estimate |
|---|---|---|
| 018-01 | Stable identity and version field | 150 min |
| 018-02 | Change event model and Redis Stream writer | 180 min |
| 018-03 | ChangeLogRepository decorator and op classification | 180 min |
| 018-04 | Baseline events for pre-existing TODOs | 90 min |
| 018-05 | History and cycle-time read model | 180 min |
| 018-06 | End-to-end verification and documentation | 90 min |
| | **Total** | **870 min** |

Tasks are implemented in order; each is its own branch and pull request, and each logs its row in `timing.csv` per AGENTS.md §9. 018-01 and 018-02 are independent of each other and could swap order; 018-03 depends on both; 018-04 depends on 018-01 and 018-03; 018-05 depends on 018-03; 018-06 closes the feature.

## Out of scope

- Any external consumer, webhook, or sync target.
- Real-time UI updates (SSE/HTMX) fed by the stream — possible later, not this feature.
- Category change events. Categories are a shared catalog, not tasks; only TODOs are captured.
- Backfilling creation times for pre-existing TODOs (unknowable; see decision 9).
- A history UI. 018-05 exposes data and metrics as JSON; presentation is a future feature.
