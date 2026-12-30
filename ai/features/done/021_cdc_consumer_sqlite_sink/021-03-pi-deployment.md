# User Story: Raspberry Pi Deployment of the SQLite Sink

**Feature:** 021-03 · **Branch:** `021_03_pi_deployment` · **Estimated Development Time: 180 minutes** (90 implementation + 30 tests + 60 verification)

## Context

The sink works locally (021-02). Production is the Raspberry Pi B+ (32-bit ARMv6, `192.168.100.254`), where Redis 6.2.x and SQLite 3.34.1 already run. This task ships the consumer there the same way todoers ships: ARMv6 release binary, systemd service, deploy script pattern. The risk specific to this feature is linking: `rusqlite` without `bundled` must link an ARMv6 `libsqlite3` at build time and find 3.34.1 at runtime.

## Decision (binding)

- Release workflow builds `cdc-consumer` for `arm-unknown-linux-gnueabihf` alongside `todoers`, as its own artifact. The build must prove it links system SQLite: if the `cross` image lacks an ARMv6 `libsqlite3`, fix the image/toolchain configuration explicitly (documented in the workflow) — silently enabling `bundled` is a spec violation, not a fix.
- systemd unit `cdc-consumer.service`, modelled on `todoers.service`: runs as the same service user, `Restart=on-failure`, environment for Redis URL/DB (DB 0 on the Pi), `CDC_SQLITE_PATH` pointing at `~/todos_log.db` in the service user's home, journal logging.
- Deploy extends the existing pattern (`scripts/deploy.sh` + `scripts/pi/install-service.sh` or a sibling helper): copy binary, back up previous binary (`.prev` rollback as todoers does), install/update unit, restart, health check = service active + a checkpoint log line or `todos_log` row count visible. The database file is never overwritten or deleted by deploy.
- First production run replays history from group `cdc-sqlite` at `0`; deploy notes must say so, with the expected one-time catch-up and how to verify row count against `XLEN todo:changes`.
- Rollback: previous binary restored and service restarted; the SQLite file and consumer group position are left untouched (idempotent inserts make binary rollback safe).

## User Story

As the maintainer, I want the consumer deployed on the Pi like the web app, so the analytical store fills itself continuously without manual babysitting.

## Acceptance Criteria

- CI/release produces an ARMv6 `cdc-consumer` artifact that links `libsqlite3` dynamically (verified with `file`/`ldd`-equivalent inspection in the workflow or documented manual check).
- Deploy script installs/updates the service idempotently; running it twice is safe and does not touch `todos_log.db`.
- On the Pi: service starts, creates/opens `~/todos_log.db` (WAL), replays history, `SELECT COUNT(*) FROM todos_log` matches the stream length minus dead-lettered entries; new TODO changes appear within one checkpoint interval (~10 s).
- Service survives reboot (enabled unit) and resumes from the group position without duplicates.
- Rollback to `.prev` binary works and the sink continues without row duplication.
- No change to the todoers app service or its deploy path.

## Architectural Notes

- The Pi B+ is slow and single-core-ish for this workload; batch checkpointing (021-02) is what keeps SQLite fsync costs amortized. Do not add per-event commits "for freshness" on this hardware.
- SQLite file growth at personal volume is megabytes per year; no rotation in this feature. Backup is a file copy of `todos_log.db` (plus `-wal`) — document it, don't automate it yet.
- The database lives in the service user's home by decision (feature index); if a future Metabase runs as another user, permissions get revisited then, not now.

## Tests

- Workflow YAML validated by a real CI run producing both artifacts.
- Deploy script shellcheck-clean where the existing scripts are; dry-run/idempotency reasoning recorded in the PR.

## Verification

- Real deploy to the Pi at `192.168.100.254`: service status, journal checkpoint lines, row-count check against `XLEN`, a live TODO edit appearing in `todos_log`, reboot or service-restart resume check.
- Record Pi verification results (row counts, timings) in the PR description.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 021_03_pi_deployment
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=021_03_pi_deployment`, `Kind=implementation`, `MinutesEstimation=180`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
