# B-21 — Raspberry Pi cross-compile and smoke test

| Field | Value |
| :-- | :-- |
| Estimate | 15 min |
| Wave | 3 |
| Depends on | B-20 |
| Blocks | Feature release |
| Lane | D7 |
| Owner | Mid developer |
| Primary files | none (verification); `.github/workflows/release.yml` must stay green |
| Requirements | NFR-001, NFR-007, SC-004; §15 DoD |
| Architect reference | §7.10, §7.12 |

## Context

The Pi is 32-bit armv6l and is where regressions hide. A change that builds on macOS but breaks the target is not done. No new dependency was added, so the only expected risk is code, not the toolchain.

## Scope

1. Build check:

   ```bash
   rustup target add arm-unknown-linux-gnueabihf
   cargo check --release --target arm-unknown-linux-gnueabihf
   cargo build --release --target arm-unknown-linux-gnueabihf
   ```

2. Deploy the binary over SSH, restart the service, and smoke-test against the Pi's Redis (database 0):
   - `GET /` renders and one autosave edit still persists;
   - `GET /reports` renders the current week;
   - `GET /reports?period=year` renders;
   - the SVG download returns `image/svg+xml`.
3. Measure the year report three times:

   ```bash
   curl -s -o /dev/null -w '%{time_total}\n' 'http://<pi>:3000/reports?period=year'
   ```

   The budget is ≤ 350 ms excluding network (SC-004). Record all three values.
4. Confirm the binary is the armv6l build and the service restarted cleanly (no panic in the log).
5. Do not seed the Pi's production database; use the real data or restore a backup.

## Acceptance criteria

- [ ] Cross-compilation for `arm-unknown-linux-gnueabihf` succeeds.
- [ ] `GET /` and one autosave edit still work after deployment.
- [ ] `/reports` and `/reports?period=year` render; the download works.
- [ ] Three timing samples are recorded; all are within 350 ms.
- [ ] No panic in the service log.

## Definition of done

- [ ] Every command and its result is in the PR (timings included).
- [ ] If the budget fails, the PR documents the measured value and raises a follow-up; do not add an index or cache without a decision.
- [ ] The GitHub release workflow is green for both targets.

## Out of scope

- Performance tuning beyond measuring (would require a new decision).
- UAT (B-20).
