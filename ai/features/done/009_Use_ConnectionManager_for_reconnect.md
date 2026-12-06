# Use ConnectionManager for Automatic Redis Reconnect

As a developer operating the Todos app on the Raspberry Pi, I want the data layer to hold a ConnectionManager instead of a bare MultiplexedConnection, so that the app recovers automatically when Redis restarts or the connection drops, without requiring an app restart and without changing any repository behavior.

Estimated Development Time: 105 minutes (30 implementation + 30 tests + 30 verification + 15 documentation).

## Acceptance Criteria

- After Redis is stopped and started again, the app serves reads and writes again on its own, with no app restart and no manual intervention.
- While Redis is down, repository calls fail with a clear error (and the reports handler still returns its 503 page); they never hang and never return silent empty data.
- All existing repository behavior is unchanged: same commands, same results, same ordering, and the same tolerant failure semantics in list_for_date.
- The selected Redis database (DB 1 in development, DB 0 on the Raspberry Pi) still applies after a reconnect, not only at startup.
- Startup still fails fast when Redis is unreachable at boot, preserving the current behavior of main (no silent lazy start).
- No new crates: ConnectionManager ships in the redis crate with the aio feature already in use.
- Tests cover the unchanged repository contract (existing suite stays green) and a reconnect scenario verified against a real Redis instance (stop/start, then read and write succeed).

## Architectural Notes

- Change only the connection holder: redis_client::connect returns a ConnectionManager, and both Redis repositories hold it instead of a MultiplexedConnection. ConnectionManager implements ConnectionLike, so the existing redis::cmd(...).query_async(...) call sites work unchanged.
- Keep the clone-per-call pattern: ConnectionManager is cheap to clone (Arc-backed, like MultiplexedConnection) and is the type redis-rs recommends for long-lived applications.
- Database selection on reconnect is the subtle point: a fresh connection built from the client URL defaults to DB 0 unless the URL carries the database. Either encode the database in the Redis URL (REDIS_URL) or keep an explicit selection step that also applies after reconnect; verify with a test that writes to DB 1, restarts Redis, and reads the value back from DB 1.
- Preserve fail-fast startup: ConnectionManager connects lazily in the background, so issue an explicit PING (or another cheap command) right after creating it and fail startup when Redis is unreachable, matching the current expect("failed to connect to Redis") behavior.
- Do not add a connection pool: ConnectionManager already multiplexes concurrent requests over one connection and reconnects it; a pool adds complexity without benefit for this workload.
- This story is about robustness, not speed: it does not change round-trip counts or latency. The list_for_date pipelining story is the performance change; the two stories are independent and can land in either order.
- Out of scope: retry/backoff policy tuning beyond the ConnectionManager defaults, Redis Sentinel or Cluster support, and any change to the repository traits or the MemoryTodoRepository.
