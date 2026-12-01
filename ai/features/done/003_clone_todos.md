User Story: Clone Daily Todos to a Selected Date

As a user of the Todos application, I want to clone the TODOs of the day I have selected to another date of my choice, so that recurring routines can be reused without retyping them. Every cloned TODO starts with is_done = false, and after cloning, the Todos screen shows the cloned data together with the target date I selected.
Estimated Development Time: 150 minutes (30 minutes UI control and date picker + 60 minutes clone endpoint and Redis logic + 30 minutes re-render, calendar sync and confirmation + 30 minutes testing).

Acceptance Criteria
- A “Clone day” control is available on the Todos page whenever the selected day has at least one TODO.
- The control opens a date picker where I choose the target date; the target date must be a valid calendar date (YYYY-MM-DD).
- Each cloned TODO copies the description, priority and category from the source TODO, recomputes the weekday from the target date, and is stored with is_done = false, regardless of the source TODO state.
- The source day’s TODOs remain unchanged.
- If the target date already has TODOs, the cloned items are appended after the highest existing priority on that date, so no existing TODO is overwritten.
- Cloning a day with no TODOs is not allowed: the control is disabled, or it shows a message stating that there is nothing to clone.
- After cloning, the Todos screen displays the target date (date and day of the week in the header) with the cloned TODOs listed on it.

Architectural Notes
- Endpoint: POST /todos/clone with the source date and the target date, driven by HTMX; the response re-renders the Todos view for the target date without a full page reload.
- Server-side, the handler reads all TODO hashes for the source date (todo:YYYYMMDD:priority:N), computes the weekday from the target date, and writes new hashes for the target date with is_done = false.
- Priorities are preserved when free on the target date; otherwise the cloned items continue numbering after the highest existing priority, keeping the 1–6 default range only as a starting point.
- The operation is not deduplicated: running the clone twice creates two copies. The UI confirms the clone result (number of TODOs cloned and target date) so the user can detect an accidental repeat.
- After a successful clone, the calendar selection follows the target date, so the Todos screen and the calendar stay in sync.
