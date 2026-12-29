# Feature 020: Monorepo Layout and CDC Consumer Base

**Feature:** 020 · **Branch:** `020_monorepo_cdc_consumer_base` (spec) · **Total estimated development time: 720 minutes** across four tasks, none over 240 minutes.

## Purpose

Feature 018 turned `todo:changes` into a durable, timestamped event log. The next step is a consumer of that Redis Stream, and later a BI layer (Metabase) reading an analytical sink the consumer maintains. This feature decides where that code lives and builds only the consumer's base: a Rust binary that reads the stream reliably. The analytical sink, the BI models, and Metabase are a later feature; nothing in 020 writes to any database.

## Decision: one monorepo, separate deployables

Producer and consumer share the most delicate contract in the system: the CDC event schema (v1, flat fields, after-state only, `time_minutes` required). When the schema evolves — as it already did once, when 017's `time_minutes` had to enter the 018 contract — producer and consumer must change in the same pull request, with the compiler and contract tests catching divergence. Separate repositories would turn that into version coordination for a single maintainer deploying to one Raspberry Pi, with no compensating benefit.

The monorepo is a Cargo workspace in this repository:

```text
todoers/
  Cargo.toml            # workspace root: members, shared deps, profiles
  crates/
    todo-domain/        # Todo model + CDC ChangeEvent schema (shared contract)
  apps/
    todoers/            # Axum + HTMX web app (today's src/, moved unchanged)
    cdc-consumer/       # new binary: reads todo:changes, handler seam only
  analytics/            # reserved for the future BI feature (not created in 020)
  ai/features/          # spec workflow, unchanged
```

Rules that keep the monorepo from becoming a monolith:

1. **Apps never depend on apps.** `apps/todoers` and `apps/cdc-consumer` share only `crates/todo-domain`. No app imports another app's modules.
2. **Independent binaries and releases.** Each app builds, versions, and deploys on its own; a consumer-only change does not redeploy the web app on the Pi, and vice versa.
3. **The domain crate is the contract.** Event schema, `Todo` fields, and their parsing/validation live in `todo-domain` with no Axum, no HTTP, and no Redis client dependency. Both sides compile against the same types.
4. **Consumer tolerance.** The consumer parses schema v1 strictly (018 rules) but must never crash the read loop on a malformed entry; forward-compatibility (v2) is a deliberate future decision, recorded when it happens.
5. **No new infrastructure in 020.** Same Redis, same Pi, same redis-rs version family. Metabase and any analytical database arrive with the BI feature, not here.

## Consumer base (binding for 020-03)

- Rust binary `cdc-consumer` in `apps/cdc-consumer`, using redis-rs with the workspace's shared version and the `tokio-comp` + `connection-manager` features the app already uses.
- Reads `todo:changes` through a consumer group (`XGROUP CREATE ... MKSTREAM`), group name `cdc-consumer`, consumer name from hostname or `CDC_CONSUMER_NAME`. Starting position is configurable (`CDC_START_ID`, default `0`, so a fresh consumer replays the full history — replay is the point of the log).
- Read loop: `XREADGROUP` with `BLOCK`, batch size configurable (`CDC_BATCH_SIZE`, default 100). Each entry is parsed into `todo_domain::ChangeEvent` and handed to a `ChangeHandler` trait. In 020 the only handler logs the event (structured, one line per event) and counts it; the trait is the seam where the future sink plugs in.
- **ACK discipline:** an entry is `XACK`ed only after the handler succeeds. Handler failure leaves the entry pending for redelivery. A malformed entry (parse error) is logged with its stream ID, counted, and ACKed — a poison entry must not block the group forever; the log line is the audit trail. This asymmetry is deliberate and documented in code.
- **Pending recovery:** on startup the consumer first drains its own pending entries (`XREADGROUP` with ID `0`) before reading new ones, so a crash mid-batch resumes instead of skipping.
- Configuration by environment, mirroring the app: Redis URL and DB index by env var (DB 1 development, DB 0 on the Pi — the standing rule), stream key overridable for tests (`CDC_STREAM_KEY`, default `todo:changes`).
- Graceful shutdown on SIGINT/SIGTERM: finish the current batch, ACK what succeeded, exit 0.
- No writes to Redis besides consumer-group bookkeeping; the consumer never modifies TODO data or the stream.

## Tasks

| Task | Title | Estimate |
|---|---|---|
| 020-01 | Cargo workspace layout, move web app to `apps/todoers` | 180 min |
| 020-02 | Extract `crates/todo-domain` (Todo + ChangeEvent contract) | 210 min |
| 020-03 | `apps/cdc-consumer` base: group read loop, ACK discipline, handler seam | 210 min |
| 020-04 | CI/release per app, docs, end-to-end verification | 120 min |
| | **Total** | **720 min** |

Tasks are implemented in order; each is its own branch and pull request, and each logs its row in `timing.csv` per AGENTS.md §9. 020-01 is a pure move (no behaviour change); 020-02 depends on it; 020-03 depends on 020-02; 020-04 closes the feature.

## Out of scope

- The analytical sink (Postgres/DuckDB/SQLite), BI models, and Metabase — a later feature builds on the `ChangeHandler` seam.
- Migrating `todos-cli` into the workspace. Its contract is the import Markdown, less delicate than the stream; it can join later or stay separate.
- Event schema v2 or any change to what the producer emits.
- Exactly-once delivery claims: the base is at-least-once with ACK-after-handle; idempotency belongs to the future sink's design.
- Dead-letter stream for poison entries (log-and-ACK in 020; revisit if malformed entries ever occur in practice).
