# CDC `time_minutes` contract

Feature 018 records every TODO change in the `todo:changes` Redis Stream. Feature 017 already stores `time_minutes` on every TODO hash, so CDC must carry that same field through every event instead of inventing a second time-tracking attribute.

## Canonical field

| Item | Contract |
| - | - |
| Field | `time_minutes` |
| Meaning | Self-reported whole minutes dedicated to the task |
| Type | Non-negative integer (`u32` in the model) |
| Range | `0..=10080` (one week sanity cap) |
| Default | `0` for a new TODO, clone, or import |
| Stored in | Every TODO hash and every CDC after-state/event |
| Duplicate fields | None. No `hours`, `minutes`, `duration`, `elapsed`, or `active_time` attribute is stored on the hash or event |

`time_minutes` is a duration/effort value, not a wall-clock timestamp. `ts`, `lead_time`, `active_time`, and `lateness` are derived metrics and must not be used to store the same value.

## Validation

- CDC event construction and parsing accept only base-10 whole integers in `0..=10080`.
- Missing, negative (`-5`), fractional (`1.5`), non-numeric (`abc`), and over-cap (`10081`) values raise a validation error.
- The CDC path never clamps, defaults, or silently drops an invalid value. A failed validation aborts the atomic data+event write: no hash change, no stream entry.
- The TODO read path keeps 017's tolerant missing/malformed → `0` parsing for legacy hashes. The 017 minutes backfill runs before the 018 baseline, so a well-formed stream always has the field; a malformed stream entry fails event parsing rather than fabricating a duration.
- Read endpoints return 422 JSON (`{"error":"invalid_change_event"}`) when they encounter an event with a missing or invalid `time_minutes`, never zeros.

## How CDC consumes it

- **Write path:** the `ChangeLogRepository` decorator copies the normalized `Todo.time_minutes` into every after-state. A minutes-only edit classifies as `updated`; re-saving the same value emits no event; clone/import events carry `0`; baseline events carry the stored value (the 017 backfill's `0` where the hash lacked it).
- **History endpoint:** each event and the current state expose `time_minutes`.
- **Cycle-time read model:** `reported_minutes` is the `time_minutes` value from the completion event and is the only source for elapsed-effort statistics. `lead_time` and `active_time` remain timestamp-derived wall-clock metrics and are never presented as self-reported effort.
- **Aggregate endpoint:** reports total/median/mean `reported_minutes` alongside the wall-clock metrics.

## Tests and documentation

- Unit tests cover serialization/parsing round-trips with `time_minutes` set (`0` and `45`), missing/invalid rejection, minutes-only `updated` events, no-op suppression, clone/import zeroing, baseline copying, and read-model math.
- Integration/end-to-end tests assert the field is present in events and responses and that no duplicate time attribute appears.
- The feature specs, this README, root `README.md`, `AGENTS.md`, and implementation comments must all describe the field, its validation, and its CDC consumption.

Scope: this document and the changes it describes apply only to the CDC feature folder and its future implementation. Other feature folders are unchanged.
