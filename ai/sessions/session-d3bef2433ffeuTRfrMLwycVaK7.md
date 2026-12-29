# CDC consumer batch checkpoint handler (021-02) — session summary

**Session ID:** ses_d3bef2433ffeuTRfrMLwycVaK7
**Created:** 12/29/2026, 5:09:28 PM
**Updated:** 12/29/2026, 5:25:56 PM
**Model:** opencode / deepseek-v4.1-flash-free
**Scope:** Implement task 021-02 (batch checkpoint handler on group `cdc-sqlite`), log timing, verify with live Redis tests and manual E2E, open the PR, then save this compact session record and squash the branch.

---

## Requests

1. Implement task 021-02 from `ai/features/todos/021_cdc_consumer_sqlite_sink/021-02-batch-checkpoint-handler.md`.
2. Compact the AI session, save the session record, add all files, commit, squash commits, push, and prepare the PR.

## Decisions

- **Consumer group:** changed to `cdc-sqlite` (`CONSUMER_GROUP` constant) with default `CDC_START_ID=0`, so first deployment replays the full stream into SQLite. The 020 `cdc-consumer` group already ACKed history and is left in place; the code comment explains why.
- **Handler seam:** replaced per-event `handle() -> Result` with a batch-buffering seam: `handle`, `record_malformed`, `buffered_len`, `checkpoint_due`, `millis_until_checkpoint`, `remaining_capacity`, and async `checkpoint() -> Result<CheckpointOutcome, String>`. The read loop ACKs exactly the returned committed stream IDs, only after `checkpoint()` succeeds.
- **`SqliteHandler`:** owns an `Arc<Mutex<SqliteStore>>`, an injected `Clock` (`SystemClock` in production), checkpoint interval and `batch_max`. Checkpoints fire at `CDC_BATCH_MAX` (default 100), `CDC_CHECKPOINT_SECS` (default 10) from the first buffered entry, or shutdown; an empty buffer does no transaction or ACK traffic.
- **Commit safety:** snapshots the buffer and runs `insert_checkpoint` in `tokio::task::spawn_blocking`; clears the buffer and timer only after success. A failure retains the buffer, ACKs nothing, logs `checkpoint_failed`, backs off and retries. `BACKPRESSURE_MULTIPLIER = 10` exposes a `10 × CDC_BATCH_MAX` hard cap in `remaining_capacity()`; the loop pauses reads at capacity.
- **Dead letters:** malformed entries retain the 020 structured log line and buffer raw `key=value` fields + reason for `todos_log_dead_letter` in the same transaction as valid events, then ACK with the batch.
- **Removed placeholder:** deleted `LoggingHandler` and `HandlerCounters`; keeping a second config-only handler added no value. Decision recorded in the PR.
- **Read loop:** unified pending-then-new loop. Pending recovery pages the PEL with an explicit history-ID cursor (uncommitted entries stay pending until ACK, so reading `0` repeatedly would re-read buffered entries); new reads use `>`. Reads are fed through `VecDeque` one entry at a time so the batch-max trigger fires immediately. Blocking read timeout is bounded by the checkpoint deadline.
- **Shutdown:** after the loop, delivers any deferred entries into the handler buffer, checkpoints the partial buffer, ACKs after commit, logs final counters and exits 0. A failed shutdown checkpoint returns an error (non-zero exit) with entries left pending.
- **Logging/counters:** each checkpoint logs `batch_size`, inserted/duplicate-ignored event counts, dead-letter count, dead-letter duplicates and `duration_ms`. `ConsumerCounters.failed` counts failed checkpoint attempts; `processed`/`malformed` count committed + ACKed entries.
- **Config/docs:** added `CDC_CHECKPOINT_SECS`, `CDC_BATCH_MAX`, startup log fields, updated root README, `apps/cdc-consumer/README.md` and AGENTS.md; logged timing row `021_02_batch_checkpoint` (`implementation`, 210 min estimate, 0 spec misses).

## Implementation

| File | Change |
| - | - |
| `apps/cdc-consumer/src/handler.rs` | New `SqliteHandler`, `Clock`/`SystemClock`, `CheckpointOutcome`, batch `ChangeHandler` trait, dead-letter buffering, `spawn_blocking` checkpointing, backpressure accounting, and 9 unit tests with injected fake clock. Removed `LoggingHandler`/`HandlerCounters`; kept `log_malformed`. |
| `apps/cdc-consumer/src/consumer.rs` | Rewrote read loop for batch ACK, PEL cursor pending recovery, deferred ingestion, timer-bounded blocking reads, backoff/retry, multi-ID `XACK`, shutdown flush, checkpoint logging, and 9 ignored live-Redis tests. |
| `apps/cdc-consumer/src/config.rs` | Group `cdc-sqlite` with rationale, `checkpoint_secs`/`batch_max` parsing and validation, expanded tests. |
| `apps/cdc-consumer/src/main.rs` | Opens `SqliteStore` fail-fast, constructs `SqliteHandler` with `SystemClock`, logs new startup fields/final counters, exits 1 on fatal/shutdown-checkpoint failure. |
| `apps/cdc-consumer/src/lib.rs` | Updated module docs and exports (`CheckpointOutcome`, `Clock`, `SystemClock`, `SqliteHandler`; removed placeholder exports). |
| `README.md` | Updated CDC consumer section, group, env table and batch checkpoint contract. |
| `AGENTS.md` | Updated stack and CDC consumer rules/decisions for the SQLite sink and group rename. |
| `apps/cdc-consumer/README.md` | Updated binary contract, configuration table and local run instructions. |
| `timing.csv` | Row `021_02_batch_checkpoint` with real start/end, 0 spec misses and verification notes. |
| `ai/sessions/session-d3bef2433ffeuTRfrMLwycVaK7.md` | This compact session record. |

## Verification

- `cargo fmt --all -- --check` — clean.
- `cargo clippy --workspace --all-targets -- -D warnings` — no warnings.
- `cargo test --workspace` — green: cdc-consumer 24 passed / 9 ignored; todo-domain 15 passed; todoers 194 passed / 13 ignored.
- `cargo test -p cdc-consumer -- --include-ignored --test-threads=1` against Docker Redis DB 15 — 33 passed: replay order + `XPENDING` 0, second full replay inserts 0, crash after commit/before ACK dedup, crash before commit exact once, malformed dead-letter without blocking valid entries, SIGINT partial flush, trickle timer checkpoint, SQLite failure/retry without loss or duplicates, prompt shutdown during `BLOCK`.
- Manual E2E against Docker Redis DB 13 (isolated so dev DB 1 data was untouched): web app + consumer; create/edit/complete/reopen/delete and markdown import produced SQLite ops `created, updated, completed, reopened, deleted` for todo id 1 plus the imported replacement; checkpoint log reported 6 inserted; restart processed 0 and inserted 0 new rows.
- `python3 scripts/validate_timing.py` — 71 rows, 0 errors, 58 pre-existing warnings.

## Notes

- Branch `021_02_batch_checkpoint`; PR https://github.com/FedericoAguirre/todoers/pull/40 opened against `main`.
- The original branch commit was squashed with this session record into one commit and force-pushed with lease.
- The old `cdc-consumer` Redis group was intentionally not deleted (manual operation if ever desired).
- 021-03 (Pi deployment) and 021-04 (full docs/E2E) remain next; this session only covers 021-02.
