# Pipeline HGETALL Reads in list_for_date

As a developer maintaining the Todos app, I want list_for_date to fetch the TODO hashes of a day through pipelined HGETALL batches instead of one sequential round trip per TODO, so that loading a day stays fast as the number of TODOs grows and the data layer keeps a single consistent read pattern.

Estimated Development Time: 90 minutes (30 implementation + 30 tests + 15 verification + 15 documentation).

Acceptance Criteria
- list_for_date returns exactly the same TODOs, in the same priority order, as before the change for any given day.
- The day's hashes are fetched with pipelined HGETALL calls in batches of at most 256 keys (one pipeline per batch), not one round trip per key.
- SCAN behavior is unchanged (MATCH todo:YYYYMMDD:priority:*, COUNT 100, cursor loop until 0); keys that fail validation are still skipped.
- A Redis failure during SCAN still yields an empty list, preserving the current tolerant behavior; a failed hash read is treated as an empty hash, exactly as today.
- No change to the TodoRepository trait signature; MemoryTodoRepository is untouched.
- No new crates; no change to the Redis schema or key format.
- Tests cover a day with several TODOs (all returned, ordered by priority), a day with no TODOs (empty list), and a regression check that the pipelined output matches the previous sequential output.

Architectural Notes
- Follow the pipeline pattern already used by list_all (SCAN, key validation, HashSet dedupe, pipelined HGETALL batches of 256) so the data layer keeps a single read idiom; extract a shared private helper (for example fetch_hashes) if it removes duplication without changing behavior.
- Keep the clone-per-call pattern on the multiplexed connection: cloning is cheap (Arc-backed, one shared TCP connection) and is not the bottleneck; the bottleneck is round trips, which pipelining removes.
- Do not introduce a connection pool: a single multiplexed connection already serves concurrent requests, and Redis executes commands on a single thread.
- list_for_date keeps its tolerant failure semantics (SCAN failure yields an empty list); only list_all surfaces RepositoryError. Do not change that contract in this story.
- Measure before and after with a day seeded with many TODOs and record the round-trip count, not wall-clock time alone.
- Out of scope: has_recorded and allocate_added_priority are not changed directly; they benefit automatically because they read through list_for_date.
