# User Story: CDC Consumer Base — Consumer-Group Read Loop in Rust

**Feature:** 020-03 · **Branch:** `020_03_cdc_consumer_base` · **Estimated Development Time: 210 minutes** (110 implementation + 70 tests + 30 verification)

## Context

With the workspace (020-01) and the shared contract crate (020-02) in place, this task adds the second deployable: `apps/cdc-consumer`, a Rust binary that reads `todo:changes` through a Redis consumer group and hands each parsed `ChangeEvent` to a handler. Only the base is built here — reliable reading, ACK discipline, recovery, configuration, shutdown. The analytical sink and BI layer are a later feature that plugs into the handler seam; this task writes to no database and creates no Metabase anything.

## Decision (binding)

- Binary crate `cdc-consumer` under `apps/cdc-consumer`, depending on `todo-domain`, tokio, and redis-rs (workspace versions; `tokio-comp` + `connection-manager` features, matching the web app). No new direct crates without justification per the constitution.
- Consumer group `cdc-consumer` on stream `todo:changes`, created with `XGROUP CREATE ... MKSTREAM`; an existing group (`BUSYGROUP`) is success, not an error. Consumer name from `CDC_CONSUMER_NAME`, defaulting to the hostname.
- Starting position `CDC_START_ID` (default `0`): a fresh group replays the full history. Replayability is a feature — the future sink rebuilds from the log — so the default is the beginning, not `$`.
- Loop: drain own pending first (`XREADGROUP` ID `0`), then read new entries (`>`) with `BLOCK` (configurable `CDC_BLOCK_MS`, default 5000) and batch `CDC_BATCH_SIZE` (default 100).
- Each entry is parsed via `todo_domain::ChangeEvent` and passed, with its stream ID, to a `ChangeHandler` trait (`async fn handle(&mut self, entry_id, event) -> Result<(), String>` or equivalent). The only handler in 020 logs one structured line per event and maintains counters (processed, malformed); it is explicitly a placeholder for the sink.
- **ACK discipline:** `XACK` only after handler success. Handler error → no ACK, entry stays pending, error logged, loop continues with the next batch after a short backoff. Parse error (malformed entry) → log stream ID + reason, count it, ACK it: poison entries never block the group. Both rules documented in code where they are implemented.
- Configuration by environment, mirroring the web app: Redis URL and DB index by env var (DB 1 development, DB 0 Pi). `CDC_STREAM_KEY` overrides the stream key for tests (default `todo:changes`).
- Graceful shutdown on SIGINT/SIGTERM: stop reading, finish and ACK the current batch's successes, log final counters, exit 0. Reconnect behaviour comes from `ConnectionManager`, as in the web app.
- The consumer never writes TODO data or stream entries; its only Redis writes are consumer-group bookkeeping (`XGROUP`, `XACK`).

## User Story

As the maintainer building analytics on the CDC log, I want a Rust consumer that reliably reads `todo:changes` with consumer-group semantics, so the future BI sink inherits replay, recovery, and ACK discipline instead of reinventing them.

## Acceptance Criteria

- Fresh start against a stream with N existing events processes all N in stream order, ACKs them, and then blocks waiting for new entries; a new event appended by the web app is consumed without restart.
- Kill the consumer mid-batch (or make the handler fail in a test): un-ACKed entries are redelivered on restart via the pending drain; ACKed entries are not reprocessed.
- A hand-crafted malformed entry (e.g. missing `time_minutes`, unknown `op`) is logged with its stream ID, counted, ACKed, and does not stop subsequent valid entries.
- Handler failure in tests leaves the entry pending (visible in `XPENDING`) and it succeeds on a later pass.
- `CDC_START_ID=$` on a fresh group skips history and consumes only new entries.
- SIGINT during `BLOCK` exits cleanly within one block interval, code 0, counters logged.
- Web app untouched: its suite stays green; producer behaviour identical.

## Architectural Notes

- At-least-once is the contract. Exactly-once is not claimed; the future sink must be idempotent (natural key: stream ID, or `todo_id + version`). Say so in the crate README so the BI feature starts from the truth.
- Order by stream entry ID; measure durations by the event `ts` (018-02 note). The handler receives both.
- Keep the loop single-threaded and sequential: personal-app volume (tens of events/day) makes concurrency pure risk. Batching exists for replay speed, not throughput.
- Logging is `eprintln!`/structured lines to stdout for systemd/journal capture on the Pi; no logging crate unless justified.

## Tests

- Unit: config parsing (defaults, overrides, invalid values rejected with clear errors); handler counters; malformed-entry classification.
- Live Redis tests (same style as the existing suite, serial, test stream key via `CDC_STREAM_KEY`): replay from `0`, pending redelivery after simulated crash, poison entry skip, `XPENDING` assertions for ACK discipline.
- Full workspace suite green.

## Verification

- `cargo test` from root, `cargo fmt`, `cargo clippy` clean.
- Manual against Docker Redis (DB 1): run the web app, create/edit/complete a TODO, watch the consumer log the three events in order; restart the consumer and confirm no reprocessing; `XPENDING todo:changes cdc-consumer` shows 0.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 020_03_cdc_consumer_base
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=020_03_cdc_consumer_base`, `Kind=implementation`, `MinutesEstimation=210`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
