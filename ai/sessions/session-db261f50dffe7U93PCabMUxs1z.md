# Raspberry Pi service deployment — session summary

**Session ID:** ses_db261f50dffe7U93PCabMUxs1z
**Created:** 12/06/2026, 5:09:03 PM
**Updated:** 12/06/2026, 5:33:25 PM
**Model:** opencode-go / qwen4-max (Qwen4 Max)
**Scope:** Implement `ai/features/todos/012_raspberry_deploy.md` as a sr DevOps engineer on a feature branch, log time in `timing.csv`, add the CI-artifact download path as a fix, verify it end-to-end against a real GitHub Actions run, then compact and save this session, commit, and prepare the PR.

---

## Requests

1. Implement the 012 raspberry-deploy specs, create a git branch, and log time in `timing.csv`.
2. Question: does the process consider deployment using the existing GitHub Actions workflow? (Answer: the workflow is build-only; the CI-artifact path was documented but manual.)
3. Add the download part to the deployment script/workflow; update `timing.csv` as a fix with a note of incomplete specs.
4. "Do it": trigger the release workflow and verify the download→deploy path against the real artifact.
5. Compact and save the AI session, update `timing.csv`, commit, and prepare the PR.

## Decisions

- **Single-binary deployment:** all static assets (CSS, HTMX, ES modules) are embedded via `include_str!`/`include_bytes!`, so deploying is copying one file; no `static/` transfer needed.
- **`scripts/deploy.sh` (dev machine):** loads `.env` (`set -a; . .env`), builds armv6l with auto-detection `cross` (Docker, same as CI) → `cargo-zigbuild` → plain `cargo --target`; `scp`s binary + helper to the Pi's `$HOME`; runs the helper over `ssh -t`; finishes with a LAN `/health` smoke check (warning-only). Flags: `--skip-build`, `--dry-run`, `--env-file`, `--from-ci`, `--run-id`.
- **Password auth via `sshpass -e`** (password in `SSHPASS` env, never in argv/process list); without sshpass it warns and falls back to keys/interactive prompts. SSH keys recommended. `sshpass` is now in homebrew-core (1.10).
- **`scripts/pi/install-service.sh` (Pi side, idempotent):** backs up to `/usr/local/bin/todoers.prev`, installs to `/usr/local/bin/todoers`, writes the `todoers.service` unit (non-root user, `Environment=REDIS_URL/REDIS_DB`, `Type=exec`, `Restart=on-failure`, `After/Wants=redis-server.service` + `network-online.target`, `NoNewPrivileges`, `PrivateTmp`, `ProtectSystem=full`), `daemon-reload` + `enable` + `restart`, waits up to 15 s for `/health`, prints journal tail + rollback hint on failure.
- **`.env.example` committed, `.env` stays ignored:** added `!.env.example` negation to `.gitignore`. Variables: `RASPBERRY_USER`, `RASPBERRY_HOST`, `RASPBERRY_PORT` (22), `RASPBERRY_PASSWORD` (optional), `REDIS_URL`, `REDIS_DB` (0 on the Pi). App port is fixed at 3000 — no port variable.
- **CI integration (fix 1):** `--from-ci` downloads `todoers-armv6l` from the latest successful `release.yml` run via `gh run list --status success` + `gh run download` (flags verified against the official GitHub CLI manual via Context7); `--run-id` pins a run; implies `--skip-build`; verifies the binary is 32-bit ARM before transfer. The workflow itself stays build-only — GitHub-hosted runners cannot reach the LAN Pi, and a self-hosted runner was discussed but not requested.
- **Staged download (fix 2):** live verification exposed that `gh run download` refuses to overwrite existing files; the artifact now extracts into a `mktemp` staging dir and `mv -f` moves it into place, so a failed download leaves the previous binary intact.
- **No live production deploy:** the real Pi (192.168.100.254) was never touched; the live download test used a black-hole test `.env` (127.0.0.1:1) so the transfer fails fast after the real download + ARM check.
- **Spec moved to `ai/features/done/`** per repo convention; docs (README + AGENTS.md §1/§5/§7) updated in the same changes.

## Implementation

| File | Change |
| - | - |
| `scripts/deploy.sh` | New: full deploy pipeline (build/download → scp → service update → health check), `.env`-driven, sshpass/keys auth, dry-run. |
| `scripts/pi/install-service.sh` | New: idempotent Pi-side systemd installer with backup, unit generation, restart and health wait. |
| `.env.example` | New: documented template for every deploy variable. |
| `.gitignore` | `!.env.example` negation so the template is tracked while `.env` stays ignored. |
| `README.md` | New "Raspberry Pi / Service Deployment" section (prerequisites, `.env` table, first install, updates, `--from-ci`, service management, rollback, manual fallback, security notes); stack line links to it. |
| `AGENTS.md` | §1 production-server deploy description, §5 step 6 workflow, §7 acceptance checklist entry. |
| `ai/features/done/012_raspberry_deploy.md` | Spec moved from `ai/features/todos/`. |
| `timing.csv` | `012_raspberry_deploy` row: 360 min estimate, start/end, 2 fix rounds, SpecMisses=1 with incomplete-spec + CI-verification notes. |
| `ai/sessions/session-db261f50dffe7U93PCabMUxs1z.md` | This compact session record. |

Commits on `feature/012-raspberry-deploy`:

1. `cdee667` — base implementation (script, helper, `.env.example`, docs, spec move, timing).
2. `277fd88` — `--from-ci`/`--run-id` CI-artifact download (fix 1, incomplete spec).
3. `ab68b4f` — staging-dir download fix (fix 2, found by live CI verification).

## Verification

- **Build:** `cargo zigbuild --release --target arm-unknown-linux-gnueabihf` → `file` confirms ELF 32-bit LSB ARM EABI5 armhf (Pi 2 Model B target).
- **Scripts:** `bash -n` + `shellcheck` clean (fixed SC2337 `grep -q` pipefail race); `--help`, `--dry-run` (both auth branches), missing-`.env`, `--run-id`-without-`--from-ci`, and helper guard paths (missing binary, non-systemd host) all exercised.
- **Rust gates (unchanged code):** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` — **124 passed**, 4 ignored (live-Redis tests).
- **End-to-end CI:** dispatched `release.yml` run [47716362633](https://github.com/FedericoAguirre/todoers/actions/runs/47716362633) — both jobs green (armv6l 1m38s, x86_64 50s). Live `--from-ci` test found the overwrite bug; after the staging fix, run lookup → download → ARM check → build-skip all passed against the real artifact, with the transfer isolated to the black-hole test env.
- **Integrity:** SHA-256 of the script-downloaded binary (`1cdf02d9…`) identical to a fresh direct `gh run download`; `file` shows the cross-built CI binary (GNU/Linux 4.19.21, not stripped).
- Production Pi and its Redis untouched throughout.

## Notes

- Timing: implementation `2026-12-06 17:09:03 → 17:14:39` (~5.6 min vs 360 min estimate); fix 1 `17:22:20 → 17:24:03`; fix 2 closed `17:30:43`; `Fixes=2`, `SpecMisses=1` (spec omitted the CI-artifact download step).
- Branch: `feature/012-raspberry-deploy`; PR targets `main`.
- No new crates, no Rust code changes; the release workflow is unchanged (build-only).
- `sshpass` and `shellcheck` were installed via Homebrew during verification; `gh` was already authenticated.
- The full transcript was not committed; this file is the compact record per the `ai/sessions/` convention.