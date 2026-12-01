# User Story: Todos Progress Gadget on the Todos Screen

As a user of the Todos application, I want a progress gadget on the Todos screen that shows, for the selected day, the total number of TODOs, how many are completed and how many are pending, so that I can see my progress at a glance without counting rows. The gadget must be minimalist in layout with a striking, eye-catching design.

Estimated Development Time: 150 minutes (45 minutes gadget UI and progress visualization + 30 minutes server-side counts + 30 minutes live updates on toggle + 30 minutes minimalist striking styling + 15 minutes testing).

## Acceptance Criteria

- The gadget is displayed on the Todos screen, above the TODO list, for the currently selected day.
- It shows three figures: total TODOs, completed TODOs (is_done = true) and pending TODOs (is_done = false).
- It shows progress visually (for example a progress ring or bar with the completion percentage) alongside the three figures.
- The figures update immediately when a TODO is checked or unchecked, without a full page reload.
- When the selected day has no TODOs, the gadget shows zero totals and an empty progress state instead of an error.
- The gadget follows the existing constraints: MVC pattern, single main stylesheet, WCAG-compliant and responsive, reusable JavaScript modules.

## Architectural Notes

- The counts are computed server-side from the TODO hashes of the selected day (todo:YYYYMMDD:priority:N) and rendered as a reusable partial, so the gadget never trusts client-side state.
- Toggling is_done re-renders the gadget fragment through HTMX (out-of-band swap), keeping the counts and the progress visualization in sync with the list.
- Design: minimalist layout (three figures plus one progress visual, generous whitespace, no extra controls) with a striking accent — a single bold color and a large completion percentage as the focal point — defined once in the main stylesheet so the gadget stays consistent with the rest of the application.
- The gadget is read-only: it displays progress only and exposes no editing controls; all edits keep happening in the TODO rows.