# Calendar year keyboard input fix — session summary

**Session ID:** ses_db6b932a1ffezmUKdssPRQWg5l
**Created:** 12/5/2026, 8:55:06 PM
**Updated:** 12/5/2026, 9:12:56 PM
**Model:** opencode-go / qwen4-max
**Scope:** Fix the "Show TODOs for" date input so keyboard year editing works, audit the other date inputs, log timing, and ship the fix on a new branch with a PR.

---

## Requests

1. Fix the "Show TODOs for" calendar input on `/day/`: typing the year with the keyboard lost keystrokes or scrambled the year because the events fired too fast. Apply similar fixes to other calendar inputs if applicable.
2. Use a new git branch; log time in `timing.csv` and give a senior-developer estimate.
3. Compact and save the AI session, update `timing.csv`, commit, and prepare a PR.

## Decisions

- **Root cause:** `hx-trigger="change"` on an `<input type="date">` fires on every keystroke. Each year digit produced a new value and triggered a full-page `hx-redirect` navigation that destroyed focus mid-edit, so the remaining digits were lost.
- **Preserve the required auto-filter-on-change behavior** (an explicit earlier requirement) and debounce it: `hx-trigger="change delay:500ms"` plus `hx-sync="this:replace"`. This matches the codebase's existing autosave convention (`keyup changed delay:300ms`).
- **Other date inputs need no change:** `clone-target`, `export-start`, `export-end` are plain form fields submitted by button/Enter with no auto-trigger, so keyboard year editing already works. The row checkbox/category `change` triggers stay as-is (they fire once per toggle/selection, not per keystroke).
- **Regression test scoped to the day-filter input tag** so its negative assertion does not clash with the legitimate row `change` triggers.
- Senior-developer estimate recorded: **60 minutes**.

## Implementation

| File | Change |
| - | - |
| `src/views/day_view.rs` | Day-filter input now uses `hx-trigger="change delay:500ms"` + `hx-sync="this:replace"`; added a scoped regression test. |
| `README.md` | Documented the debounce and added a keyboard-year UAT check. |
| `timing.csv` | Row `011_calendar_input_keyboard_fix` (estimate 60, start/end). |
| `ai/sessions/session-db6b932a1ffezmUKdssPRQWg5l.md` | This compact session record. |

### Fix detail

- Before: `hx-get="/day" hx-trigger="change" hx-include="this"`.
- After: `hx-get="/day" hx-trigger="change delay:500ms" hx-sync="this:replace" hx-include="this"`.
- Rapid keystrokes coalesce into one navigation after typing pauses; any in-flight request is replaced. Bundled HTMX 2.0.4 supports both modifiers.

## Verification

- `cargo fmt` — pass
- `cargo clippy --all-targets` — no warnings
- `cargo test` — 117 passed, 4 ignored
- Failing-first regression test confirmed: failed before the fix, passes after.
- Runtime smoke test against local Docker Redis: `/health` 200 and the served `/day/2026-11-26` page carries the new attributes.

## Notes

- Branch `fix/day-filter-keyboard-year`; implementation commit `f2ab9ee`.
- `timing.csv` was written through the implementation-timing skill script (start 20:55:24, end 20:59:50); no hand-edited timestamps. The row was committed with the implementation, so it is already current.
- This file is a compact record; the full transcript was not committed.