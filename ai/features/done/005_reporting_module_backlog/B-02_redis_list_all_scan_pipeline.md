# B-02 — Redis `list_all`: SCAN, validation, dedupe, pipelined HGETALL

| Field | Value |
| :-- | :-- |
| Estimate | 50 min |
| Wave | 1–2 |
| Depends on | B-01 |
| Blocks | B-10, B-11 |
| Lane | D1 |
| Owner | Mid developer |
| Primary files | `src/data/redis_todo_repository.rs` |
| Requirements | FR-039, FR-040, FR-044, FR-045, NFR-001; D-09, D-27, D-29 |
| Architect reference | §7.3 (all seven steps), §7.10, §7.12 |

## Context

`list_for_date` fetches one day with one `HGETALL`. The report needs every recorded TODO, and the architect forbade an index, a cache, `KEYS`, and per-key round trips. Implement the exact algorithm in §7.3: explicit `SCAN` with `COUNT 500`, strict key validation, dedupe, then pipelined `HGETALL` in batches of 256.

## Scope — follow the architect's design exactly

1. Constants in the file:

   ```rust
   const SCAN_COUNT: usize = 500;
   const FETCH_BATCH: usize = 256;
   ```

2. `SCAN` loop:

   ```rust
   redis::cmd("SCAN")
       .arg(cursor)
       .arg("MATCH").arg("todo:*:priority:*")
       .arg("COUNT").arg(SCAN_COUNT)
       .query_async::<(String, Vec<String>)>(&mut connection)
   ```

   Loop until the returned cursor is `"0"`. Never call `KEYS`. Never use `MULTI`/`ATOMIC`.
3. Strict key parsing helper, for example `fn parse_key(key: &str) -> Option<(String, u32)>`:
   - split on `':'`, require exactly four parts: `todo`, eight ASCII digits, `priority`, `N`;
   - require a valid `NaiveDate` from `YYYYMMDD` and `N >= 1`;
   - return the `YYYY-MM-DD` string (for `Todo::from_fields`) and the priority.
   - Reject `todo:20261203:next`, `todo:2026-12-03:priority:1`, non-numeric or zero priority, and extra/missing segments. Silently skip rejected keys.
4. Deduplicate keys in a `HashSet<String>` before fetching (`SCAN` may repeat a key).
5. Fetch in chunks of `FETCH_BATCH`:

   ```rust
   let mut pipe = redis::pipe();
   for key in chunk { pipe.cmd("HGETALL").arg(key); }
   let replies: Vec<Vec<(String, String)>> = pipe.query_async(&mut connection).await?;
   ```

   Zip replies with the chunk's parsed `(date, priority)`; skip an empty reply (key vanished between scan and fetch). Build `Todo::from_fields(&date, priority, &fields)` and skip `None`.
6. Map any Redis error to `RepositoryError::Backend(error.to_string())`. Never `unwrap_or_default()` the whole read and never return an empty vector on failure.
7. Measure with `std::time::Instant`; when the scan exceeds 20,000 keys or 200 ms, write one `eprintln!` warning with both numbers. No logging crate.
8. Keep `fields_for`, `get`, `list_for_date`, `save`, `set_done`, `allocate_added_priority`, and `has_recorded` unchanged.

## Acceptance criteria

- [ ] One `SCAN` pass per call, `COUNT 500`, pattern `todo:*:priority:*`.
- [ ] No `KEYS`, no index key, no cache, no write-path change.
- [ ] Malformed keys are skipped and never counted; duplicate keys are fetched once.
- [ ] Successful read returns `Ok` with every valid, deduplicated TODO; a backend failure returns `Err(RepositoryError::Backend(_))`.
- [ ] The warning fires once per slow/large scan, not per key.
- [ ] `cargo test` does not require a live Redis server.

## Tests to add

- Key parser: valid key; `todo:20261203:next`; wrong segment count; 7-digit and 9-digit dates; zero priority; negative priority; non-numeric priority; date `20261340`.
- Chunking helper: 0, 1, 256, and 257 keys produce the expected chunk sizes.
- Dedupe helper: repeated keys collapse to one.
- Error mapping: a mocked `redis::RedisError`-style message becomes `RepositoryError::Backend` (test the mapping function, not a live connection).
- Optional live-Redis test, ignored by default, for a full scan against a seeded database.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green without Redis.
- [ ] No new crate.
- [ ] A code comment points to §7.3 so the constants and batching cannot drift silently.

## Out of scope

- Report aggregation (B-05).
- The memory repository (B-01).
- Any `todo:*` index or backfill.
