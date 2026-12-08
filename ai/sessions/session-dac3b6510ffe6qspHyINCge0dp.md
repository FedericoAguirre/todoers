# Clone selected day (014) — session summary

**Session ID:** ses_dac3b6510ffe6qspHyINCge0dp
**Created:** 12/7/2026, 9:50:25 PM
**Updated:** 12/7/2026, 10:02:10 PM
**Model:** opencode-go / qwen4-max
**Scope:** User story "clone the selected day to another date": investigate the claim that the app clones today's TODOs, then (per user decision) deliver verification + regression tests + clearer clone wording, on a new branch with timing logged; then compact/save the session and prepare the PR.

---

## Requests

1. As a todoers user, be able to clone the "selected" day (past or planned) to another date. Create a git branch for the implementation. Log time in `timing.csv` with an estimate in minutes.
2. Compact and save the AI session, update `timing.csv`, commit, and prepare a PR.

## Decisions

- **The behavior already exists on `main`.** The clone form posts a hidden `source` input set to the day on screen (`day_view::clone_control`), and `todo_service::clone_day` clones from that source. Verified live before changing anything: seeded 2026-12-01 (past), opened `/day/2026-12-01`, form carried `source=2026-12-01`, clone to 2026-12-20 copied 5 TODOs with the source untouched. The user's premise ("clones today") only holds when today is the displayed day.
- **User chose scope 2 + wording fix** (via question tool): no behavior change; add explicit regression tests proving past-day and planned-future-day cloning through the UI form, and reword the clone control so the source is unmistakably the selected day.
- **Estimate 45 minutes** provided by the user (no spec file existed; the timing skill forbids inventing one). Logged as `014_clone_selected_day`, model `Qwen4 Max (opencode-go/qwen4-max)`.
- **Wording names the source date.** Label: "Copy the selected day's TODOs to"; help: "The source is the selected day ({date}) — past, today or planned…"; confirmation now "Cloned N TODOs **from {source}** to {target} ({weekday})."
- **Regression tests use real-clock-relative dates** (today−7 → today+3; today+10 → today+20) so past/planned semantics hold whenever the suite runs, plus fixed-date view/handler tests for the hidden `source` wiring.
- Spec archived as `ai/features/done/014_clone_selected_day.md` per repo convention; README (clone description + UAT step 6) and AGENTS.md (§3 Clone rule + §7 checklist) updated in the same change.

## Implementation

| File | Change |
| - | - |
| `src/views/day_view.rs` | `clone_control` label/help name the selected day (with its date) as the source; doc comment records intent. Tests: confirmation format updated; new `clone_form_sources_the_selected_day_not_today` (past + planned dates) and `clone_wording_names_the_selected_day_as_the_source`. |
| `src/controllers/day_controller.rs` | Confirmation message includes the source date. Tests: updated assertion; new `clone_handler_clones_a_past_day_selected_in_the_calendar`, `clone_handler_clones_a_planned_future_day` (clock-relative), `day_page_clone_form_sources_the_displayed_past_day`. |
| `README.md` | Clone paragraph states the source is always the on-screen day (past/today/planned) and the confirmation names source + target; UAT step 6 repeats the clone from a past and a planned day. |
| `AGENTS.md` | §3 Clone rule and §7 Clone checklist record the explicit-source wording decision (2026-12-07, 014). |
| `timing.csv` | Row `014_clone_selected_day` (estimate 45, start/end via the skill script). |
| `ai/features/done/014_clone_selected_day.md` | Spec archived with the implementation. |
| `ai/sessions/session-dac3b6510ffe6qspHyINCge0dp.md` | This compact session record. |

## Verification

- `cargo fmt` — pass; `cargo clippy --all-targets` — no warnings; `cargo test` — **129 passed, 0 failed, 4 ignored** (5 new tests).
- Live smoke against local Docker Redis (DB 1) with the rebuilt binary: `/day/2026-12-01` renders `source=2026-12-01` plus the new label/help; seeded empty planned day 2027-03-01, cloned to 2027-03-08 → "Cloned 1 TODO from 2027-03-01 to 2027-03-08 (Monday)."; target hash has recomputed `weekday=1`, `is_done=false`, copied description. All test keys deleted afterwards.
- No new crates, no stylesheet/JS changes, no repository/service behavior change. Pi cross-compile verified by dispatching `release.yml` on the feature branch (run 47983566056): **armv6l and x86_64 both green** (the workflow runs on tags/dispatch, not on PRs). Only annotation: pre-existing Node.js 20 deprecation warning on `actions/checkout@v4` / `upload-artifact@v4`, unrelated to this change.

## Notes

- Branch `feature/014-clone-selected-day`; implementation commit `04dca41` (includes the timing row). Session/spec commit follows on the same branch.
- `timing.csv` was written only through the implementation-timing skill script (start 21:56:18, end 21:58:32); no hand-edited timestamps. The row was committed with the implementation and is already current; `SpecMisses`/`Notes` stay blank pending independent QA.
- **Dev-data incident (disclosed to user):** the initial exploratory seeding PATCHed descriptions onto 2026-12-01 priorities 1–2, which already held user dev TODOs (categories Salud/Laboral); the original descriptions are unrecoverable from Redis. The 5 test clones created on 2026-12-20 were deleted. Later smoke tests used verified-empty dates only. Lesson: check for existing keys before seeding in the shared dev DB.
- Pi happy-path UAT remains for deploy time (`scripts/deploy.sh`); no deploy was performed in this session.
- This file is a compact record; the full transcript was not committed.