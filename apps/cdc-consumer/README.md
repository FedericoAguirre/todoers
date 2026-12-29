# cdc-consumer

Rust binary that reads the Todoers CDC stream `todo:changes` through the Redis
consumer group `cdc-consumer`. Feature 020 provides only the reliable read
loop and the `ChangeHandler` seam; the analytical sink and BI layer are a
later feature and will plug into that trait.

## Contract

- **At-least-once, not exactly-once.** An entry is `XACK`ed only after the
  handler returns `Ok(())`. A handler error leaves the entry pending, so it is
  redelivered on the next pending drain (restart) or later pass. The future
  sink must be idempotent keyed by the stream entry ID (or `todo_id +
  version`).
- **Poison entries** (schema-v1 parse/validation failure) are logged with
  their stream ID and reason, counted, and ACKed so one bad entry cannot block
  the group forever. The log line is the audit trail.
- **Pending recovery first.** On startup the consumer drains its own pending
  entries (`XREADGROUP` ID `0`) before reading new entries (`>`).
- **Order and time.** Entries are processed sequentially in Redis stream-ID
  order. Event durations use the event `ts` field (epoch milliseconds UTC).
- **No data writes.** The consumer never writes TODO hashes or appends to the
  stream; its only Redis writes are consumer-group bookkeeping (`XGROUP` and
  `XACK`).
- **Shutdown.** SIGINT/SIGTERM stops reading, finishes the current batch and
  ACKs its successes, logs final counters, and exits 0.

## Configuration

| Variable | Default | Meaning |
| - | - | - |
| `REDIS_URL` | `redis://127.0.0.1:6379` | Redis URL |
| `REDIS_DB` | `0` | Redis database index (`1` development, `0` Pi) |
| `CDC_STREAM_KEY` | `todo:changes` | Stream key (overridable for tests) |
| `CDC_CONSUMER_NAME` | hostname | Consumer name inside group `cdc-consumer` |
| `CDC_START_ID` | `0` | Group starting position on first creation (`0` replays history, `$` skips it) |
| `CDC_BATCH_SIZE` | `100` | Maximum entries per `XREADGROUP` |
| `CDC_BLOCK_MS` | `5000` | `BLOCK` timeout in milliseconds |

Run locally against the development Redis (Database 1):

```bash
export REDIS_URL=redis://127.0.0.1:6379
export REDIS_DB=1
cargo run -p cdc-consumer
```

The consumer group is created once with `XGROUP CREATE ... MKSTREAM`; an
existing group is kept (its cursor is not reset), so `CDC_START_ID` only
applies on first creation. Delete the group or use a fresh stream key to
replay from a different position.
