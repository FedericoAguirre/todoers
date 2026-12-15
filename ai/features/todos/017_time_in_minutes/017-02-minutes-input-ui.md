# User Story: Minutes Input in the TODO Row With HTMX Autosave

**Feature:** 017-02 · **Branch:** `017_02_time_minutes_input` · **Estimated Development Time: 180 minutes** (90 implementation + 60 tests + 30 verification)

## Context

With `time_minutes` persisted and defaulted (017-01), this task makes it visible and editable: a compact numeric input immediately after each TODO's done checkbox, autosaved through HTMX like the existing description and category edits. This is the user-facing heart of feature 017.

## Decision (binding)

- Placement: immediately after the done checkbox, before the description, in every TODO row on the day page. Always visible, with a visible `min` unit label. The row must remain fully usable at 360 px width; if space gets tight, the description field yields, never the checkbox or the minutes input.
- Native HTML first (AGENTS.md): `<input type="number" name="time_minutes" min="0" max="10080" step="1" inputmode="numeric">` with an accessible label that names the task (e.g. `aria-label="Minutes dedicated to {description}"`, falling back to the row position when the description is empty). No custom widget, no JavaScript framework; HTMX attributes only, consistent with the existing row controls.
- Autosave on `change` (not per keystroke) via `PATCH /todos/{date}/{priority}/minutes`, following the description/category/done handler pattern: single day read (015-02), updated row fragment in the response, progress gadget out-of-band. Enter key commits the same way `change` does; no separate save button.
- Server-side validation is authoritative: integer, `0..=10080`; empty value means `0`. Invalid input (negative, fractional, non-numeric, over cap) writes nothing, keeps the previous value, and returns the row with the standard error notice pattern used by other handlers, with the input showing the kept value.
- The field is editable whether or not the TODO is done (product decision 4 in the feature index). Toggling done does not clear, require, or alter minutes.
- A stored `0` renders as `0` in the input (explicit, matching the stored data), not as an empty placeholder. Placeholder text, if any, must not be mistaken for a value.

## User Story

As a todoers user finishing a task, I want to type the minutes I dedicated to it right next to its checkbox and have it save itself, so recording time costs me one glance and a few keystrokes, never a form or a separate screen.

## Acceptance Criteria

- Every TODO row shows the minutes input after the checkbox with the stored value and `min` label; keyboard-only operation works (tab reaches it in row order, typing and Enter/Tab commits).
- Entering a valid value and leaving the field persists it; reloading the day shows the new value; the gadget and counts are unaffected.
- Clearing the field stores `0`. Entering `0` stores `0`.
- Invalid values (negative, decimal, text, >10080) do not persist; the row re-renders with the previous value and an error notice; no partial write occurs.
- Editing minutes does not change description, category, priority, or done state; toggling done does not change minutes.
- The row layout holds at 360 px: checkbox, minutes input, description, and category all reachable without horizontal scrolling.
- Screen-reader label identifies which task the minutes belong to; the error notice is announced via the existing live-region pattern.
- Store failure on save returns the existing 503 behaviour; the input does not pretend the value saved.

## Architectural Notes

- Handler mirrors `todo_controller::description`/`category`: parse and validate in the controller, persist through the repository trait (`save` with the updated field), render through the existing row view. No new trait method is needed; do not add a `set_minutes` unless the single-read pattern forces it — and if it does, justify it in the PR against the `set_done` precedent.
- Styling uses existing design tokens in the single stylesheet; the input is sized for up to five digits plus unit label. Number-input spinners may be hidden via CSS if they crowd the row, but keyboard increment/decrement must keep working.
- Autosave on `change` rather than `keyup`/debounce: minutes are a deliberate entry, not prose; one request per edit keeps the Pi and the history (feature 018) clean — every committed change is one event, not one per keystroke.
- Update AGENTS.md in the same change: §2 routes table gains `PATCH /todos/{date}/{priority}/minutes`; §7 acceptance checklist gains the minutes row behaviour.

## Tests

- Handler tests: valid save persists and returns row + gadget; empty → 0; each invalid class rejected with previous value kept and no write; store failure → 503.
- View tests: input rendered after the checkbox with value, `min` label, accessible name; row markup valid at the fragment level.
- Interaction test: toggle done after setting minutes preserves minutes; set minutes after done preserves done state.
- Full existing suite stays green, including gadget out-of-band assertions.

## Verification

- `cargo test`, `cargo fmt`, `cargo clippy` (no warnings).
- Manual pass on macOS: enter, clear, and invalid-enter minutes by mouse and keyboard only; check 360 px layout in device emulation; reload and confirm persistence. Repeat the happy path on the Pi.

## Implementation Instructions

1. Create a git branch for the implementation:
   ```bash
   git checkout main && git pull
   git checkout -b 017_02_time_minutes_input
   ```
   All work for this story happens on that branch; open a pull request from it when done.
2. Log time in `timing.csv` (repository root) per AGENTS.md §9: one row, `Feature=017_02_time_minutes_input`, `Kind=implementation`, `MinutesEstimation=180`, actual `Start`/`End`, `HumanReviewStart`/`HumanReviewEnd`, `SpecMisses` filled (0 if none).
