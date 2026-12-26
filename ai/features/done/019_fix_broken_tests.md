# Fix broken event tests

As a developer, I want to fix the actual broken tests. So, I can deploy confidently the current app implementation.

The tests that are failing now are:

- data::change_log::tests::live_atomic_unit_with_failing_command_writes_nothing
- data::redis_todo_repository::tests::live_backfill_minutes_backfills_legacy_hashes_once
- data::redis_todo_repository::tests::live_list_for_date_returns_every_todo_in_priority_order
- data::redis_todo_repository::tests::live_pipelined_read_matches_sequential_read
- data::redis_todo_repository::tests::live_save_many_matches_the_one_by_one_path_across_batch_boundaries

They are marked as **ignore**, the app seems to work right now, when running `cargo test`. But when running `cargo test -- --include-ignored`. They fail.

There is a docker Redis image that can be started, previously to run the ignored tests.
 