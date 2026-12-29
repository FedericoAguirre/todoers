# User Story: Batch Checkpoint Handler on Group `cdc-sqlite`

**Feature:** 021-02 · **Branch:** `021_02_batch_checkpoint` · **Estimated Development Time: 210 minutes** (110 implementation + 70 tests + 30 verification)

## Context

With the store layer in place (021-01), this task makes the consumer actually sink: a `SqliteHandler` buffers events and checkpoints them in batches — every 10 seconds or 100 events — committing to SQLite before ACKing. It also switches the consumer to its own group, `cdc-sqlite`, starting at `0`, so first deployment replays the full history that the 020 logging handler already ACKed under the old group.

## Decision (binding)

- Consumer group name becomes `cdc-sqlite` (config constant, overridable only in tests via existing stream-key override mechanics). Default `CDC_START_ID=0`: full replay on first run. Document in code why the group changed (020 history already ACKed under `cdc-consumer`).
- `SqliteHandler` implements the sink behind the handler seam. Because ACK is now per-batch, the seam evolves: the handler buffers `(stream_id, event)` pairs and exposes a checkpoint operation; the read loop ACKs exactly the stream IDs of a successfully committed batch, never before commit, never IDs still buffered.
- Checkpoint triggers: buffer reaches `CDC_BATCH_MAX` (default 100), or `CDC_CHECKPOINT_SECS` (default 10) elapse with a non-empty buffer, or graceful shutdown. Empty buffer = no transaction, no ACK traffic.
- Malformed entries go to `todos_log_dead_letter` in the same checkpoint transaction as the batch's valid events, then are ACKed with the batch. The 020 structured log line remains.
- Checkpoint failure (SQLite error): buffer retained, nothing ACKed, error logged, retry at next trigger. Repeated failure must not grow the buffer unboundedly in memory beyond what Redis redelivery would produce anyway — if the buffer exceeds a hard cap (e.g. 10 × `CDC_BATCH_MAX`), stop reading new entries until a checkpoint succeeds (backpressure by pausing `XREADGROUP`, pending entries in Redis are the durable buffer).
- Blocking SQLite work runs off the async runtime's worker threads (`spawn_blocking` or dedicated thread owning the store); the read loop's `BLOCK` and signal handling stay responsive.
- Counters and logs: each checkpoint logs batch size, inserted vs duplicate-ignored, dead-lettered count, and duration. Shutdown logs final counters as in 020.

## User Story

As the data architect, I want the consumer to checkpoint events into SQLite in 10-second batches with commit-before-ACK, so the analytical store is complete, duplicate-free, and never ahead of what Redis can redeliver.

## Acceptance Criteria

- Fresh group against a stream with N historical events: all N land in `todos_log` in stream order, `XPENDING` ends at 0, and a second full replay (group reset to `0`) inserts 0 new rows.
- Batching is observable: with `CDC_BATCH_MAX=100`, 250 events produce checkpoints of 100/100/50; with a trickle of events, a checkpoint fires within ~10 s of the first buffered event.
- Kill the consumer after commit but before ACK (simulated in tests): redelivered entries are absorbed as duplicates, row count unchanged.
- Kill before commit: entries redeliver and are inserted exactly once.
- A malformed entry lands in `todos_log_dead_letter` with raw fields and reason, is ACKed, and does not block valid entries in the same batch.
- SIGINT with a partial buffer checkpoints it before exit; exit code 0.
- SQLite failure (e.g. path made unwritable mid-run in tests) leaves entries pending and the buffer intact; recovery on next checkpoint succeeds without loss or duplicates.
- Web app and producer untouched; workspace suite green.

## Architectural Notes

- The 10-second checkpoint bounds analytical freshness, not correctness: correctness comes from commit-before-ACK plus idempotent insert. Say so in code comments so nobody "optimizes" the ACK earlier.
- Timer starts when the first event enters an empty buffer, not on a fixed wall-clock grid; a fixed grid would checkpoint empty or near-empty batches forever on an idle Pi.
- Keep the logging handler available behind configuration only if it costs nothing; otherwise remove it — dead placeholder code is not a feature. Decide in the PR and record it.

## Tests

- Handler unit tests with a temp SQLite file and injected clock: trigger by count, trigger by time (short test interval), shutdown flush, duplicate absorption, dead-letter path.
- Live Redis tests (existing style, serial, test stream key): replay from `0`, pending redelivery after simulated crash, `XPENDING` assertions for batch ACK.
- Full workspace suite green.

## Verification

- `cargo test` from root, `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` clean.
- Manual against Docker Redis (DB 1): run web app + consumer, create/edit/complete/reopen/delete a TODO, wait one checkpoint, `sqlite3` shows five rows with the right `op` sequence; restart consumer, no new rows.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 021_02_batch_checkpoint
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=021_02_batch_checkpoint`, `Kind=implementation`, `MinutesEstimation=210`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
