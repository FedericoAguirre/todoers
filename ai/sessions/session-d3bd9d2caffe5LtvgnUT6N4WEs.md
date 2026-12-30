# CDC consumer Pi deployment (021-03) — session summary

**Session ID:** ses_d3bd9d2caffe5LtvgnUT6N4WEs
**Created:** 12/29/2026, 5:32:46 PM
**Updated:** 12/29/2026, 5:58:24 PM
**Model:** opencode-go / minimax-m4 (high)
**Scope:** Implement task 021-03 (Raspberry Pi deployment of the SQLite CDC sink), prove dynamic system-SQLite linkage in CI, deploy and verify on the Pi, log timing, open the PR, then save this compact session record and squash the branch.

---

## Requests

1. Implement `ai/features/todos/021_cdc_consumer_sqlite_sink/021-03-pi-deployment.md` on branch `021_03_pi_deployment`, continuing from 021-01/021-02.
2. Build an ARMv6 `cdc-consumer` release artifact that links the system `libsqlite3` dynamically (never `bundled`), with a systemd unit and an idempotent deploy path that never touches `todos_log.db`.
3. Verify with a real CI run producing both artifacts and a real deploy to the Pi (`192.168.100.254`), recording row counts and timings for the PR.
4. Log the implementation in `timing.csv` per AGENTS.md §9.
5. Compact the session, save it under `ai/sessions/`, add all files, commit, squash the branch commits, push, and prepare the PR.

## Decisions

- **Linkage fix lives in `Cross.toml`, not in the dependency graph.** The cross image (Ubuntu 18.04 amd64) has no armhf SQLite, and its bundled arm toolchain only searches its own sysroot. The pre-build therefore adds armhf, installs `libsqlite3-dev:armhf`, and copies `libsqlite3.so*` into `/x-tools/arm-unknown-linux-gnueabihf/arm-unknown-linux-gnueabihf/sysroot/usr/lib/`. `bundled` stays disabled.
- **Release workflow proves the link, not just the build.** A new step runs `file` (ELF 32-bit ARM) and `readelf -d` (`NEEDED libsqlite3.so.0`) on the armv6l consumer; the `todoers` and x86_64 matrix entries are untouched.
- **Consumer gets a sibling helper instead of a fork of the web-app helper.** `scripts/pi/install-cdc-consumer-service.sh` mirrors `install-service.sh` (backup `.prev`, install, unit, `daemon-reload`/`enable`/`restart`, health check) and adds `HOME`, `CDC_SQLITE_PATH`, and a health check of active + `cdc-consumer starting` journal line + readable `todos_log` row count.
- **`scripts/deploy.sh` grows `--component todoers|cdc-consumer`** with the default unchanged, selecting package/binary/artifact/helper/service per component. The todoers deploy path and service definition are unchanged.
- **`CDC_SQLITE_PATH` in `.env` must be absolute or empty.** `.env` is sourced on the dev machine, so an unquoted `~` would expand locally; the helper still expands a literal `~` when invoked directly on the Pi.
- **Health check uses the row count, not a checkpoint line,** so a quiet stream still verifies (spec allows either); journal tail plus a rollback hint are printed on failure.
- **Verification needed real CDC events.** The Pi's `todoers` binary predated CDC support (history API 404, `XLEN todo:changes` = 0), so it was redeployed through the existing default deploy path — no app code or unit change — to produce baseline and live events.
- **The toggled TODO was restored** after the live-edit check, leaving production state as found (two extra stream rows: `reopened` then `completed`).
- **One in-session fix, logged on the same timing row (`Fixes=1`).** After the squash, CI failed on `controllers::history_controller::tests::lifecycle_history_and_aggregate_end_to_end` (`count: 0`). The test built `today` from `chrono::Local::now()` while `cycle_times` windows by the America/Mexico_City completion date, so on UTC runners between 00:00 and 06:00 UTC the range filtered everything out. Reproduced locally with `TZ=UTC`, then made the test derive `today` in fixed UTC-6; it now passes under UTC, America/Mexico_City, Pacific/Kiritimati, Pacific/Midway and Asia/Tokyo.
- **`timing.csv` row filled for `Kind` and `SpecMisses`.** The skill's `timing.py` cannot set `Kind`; timestamps came from the script (`start`/`end`), and only those two columns plus notes were added directly. Human-review brackets left empty.

## Implementation

| File | Change |
| - | - |
| `Cross.toml` | New: armhf architecture, `libsqlite3-dev:armhf`, copy `libsqlite3.so*` into the arm toolchain sysroot. |
| `.github/workflows/release.yml` | New verification step for the armv6l `cdc-consumer` (`file` + `readelf -d` NEEDED `libsqlite3.so.0`). |
| `scripts/pi/install-cdc-consumer-service.sh` | New idempotent installer for `/usr/local/bin/cdc-consumer` and `cdc-consumer.service`, `.prev` backup, never touches `todos_log.db`. |
| `scripts/deploy.sh` | `--component` option, per-component package/binary/artifact/helper/service, `CDC_SQLITE_PATH` pass-through, consumer-specific final messages. |
| `README.md` | Two-service Pi deployment section: first-run catch-up, `XLEN` verification, backup, rollback, manual deploy, absolute `CDC_SQLITE_PATH`. |
| `apps/cdc-consumer/README.md` | Pi deployment section for the consumer. |
| `AGENTS.md` | Production-server, CDC-consumer, workflow, deploy and acceptance rules updated for 021-03. |
| `.env.example` | `CDC_SQLITE_PATH` documented as an absolute Pi path, empty by default. |
| `apps/todoers/src/controllers/history_controller.rs` | Test-only fix: the lifecycle/cycle-times test derives `today` in America/Mexico_City instead of `Local`, removing the 00:00–06:00 UTC flake. |
| `timing.csv` | `021_03_pi_deployment` row: `implementation`, 180 min estimate, start 17:32:50, end 17:49:08, `SpecMisses=0`, one fix (18:01:40 → 18:02:22), verification notes. |
| `ai/sessions/session-d3bd9d2caffe5LtvgnUT6N4WEs.md` | This compact session record. |

### Deploy behavior (`--component cdc-consumer`)

1. Cross-compile `cdc-consumer` for `arm-unknown-linux-gnueabihf`, or download `cdc-consumer-armv6l` with `--from-ci`.
2. `scp` the binary to `~/cdc-consumer` and the helper to `~/install-cdc-consumer-service.sh`.
3. Helper backs up `/usr/local/bin/cdc-consumer.prev`, installs the binary, writes the unit (`User=<ssh user>`, `HOME`, `REDIS_URL`, `REDIS_DB=0`, `CDC_SQLITE_PATH=<service home>/todos_log.db`, `Restart=on-failure`, after `redis-server.service`), then `daemon-reload` + `enable` + `restart`.
4. Health check: `is-active` + startup journal line since the restart + readable `todos_log`; prints `todos_log rows=<N>`.

## Verification

- **CI:** release run `52638769772` (commit `c658579`) uploaded `todoers-armv6l`, `todoers-x86_64`, `cdc-consumer-armv6l`, `cdc-consumer-x86_64`; the verify step printed `ELF 32-bit LSB pie executable, ARM, EABI5` and `NEEDED libsqlite3.so.0`. Earlier run `52638215300` failed with `ld: cannot find -lsqlite3`, which motivated the sysroot copy.
- **Scripts:** `shellcheck scripts/deploy.sh scripts/pi/install-service.sh scripts/pi/install-cdc-consumer-service.sh` clean; `bash -n` clean; `--dry-run` prints the plan for both components; unknown component and `--run-id` without `--from-ci` exit 2.
- **Rust:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` green (no Rust source changed in 021-03); after the test fix, the same three commands are green again with `TZ=UTC`.
- **Pi deploy:** service `active` and `enabled`; unit shows `User=pi`, `HOME=/home/pi`, `REDIS_DB=0`, `CDC_SQLITE_PATH=/home/pi/todos_log.db`; `readelf -d` on the installed binary shows `NEEDED libsqlite3.so.0`; `PRAGMA journal_mode` = `wal`.
- **First-run catch-up:** group `cdc-sqlite` at `0` replayed `XLEN=2372` baseline events in ~15 s (24 checkpoints of 100); `todos_log=2372`, `todos_log_dead_letter=0`, `XPENDING=0`.
- **Live edit:** `PATCH /todos/2026-12-29/6/done` (reopen, then restored) produced rows `2373` then `2374`; the first change was visible ~11 s after the edit (`checkpoint batch_size=1 inserted=1`).
- **Restart resume:** `systemctl restart cdc-consumer` kept rows at `2374`, group `last-delivered-id` unchanged, no duplicates.
- **Idempotent second deploy and rollback:** `.prev` created, rows `2374`, dead letters `0`, database inode `36560` unchanged before and after restoring `.prev`.
- **PR #41:** `validate` and `workspace` checks pass.

## Notes

- No actual Pi reboot was performed; boot persistence is covered by `systemctl is-enabled` plus the restart-resume check.
- The `.prev` rollback used an identical artifact because no older consumer binary had ever been deployed.
- Local `cdc-consumer` cross-compilation needs `cross` + Docker so `Cross.toml` can install the armhf SQLite package; `--from-ci` is the simplest path on macOS.
- Timing: started `2026-12-29 17:32:50`, ended `2026-12-29 17:49:08`, 16 m 18 s against a 180-minute estimate, 0 spec misses; `python3 scripts/validate_timing.py` reports 0 errors.
