# Feature Specification: Daily TODO Management

**Feature Branch**: `001-daily-todo-management`

**Created**: 2026-11-28

**Status**: Draft

**Input**: User description: "I want to implement the next workflows. Workflows — Loading and Interacting with Daily TODOs. Visualization and initial management: Upon selecting a day in the calendar, the UI will display the current date, day of the week, and 6 default rows corresponding to priority levels 1 through 6. If no existing TODOs are found for the selected day, they can be created on the fly. Each row will feature a text input field for the TODO description and a dropdown menu to assign its category. A control will be provided to add new categories to the list whenever needed. Rules and persistence: Automatic saving: changes to descriptions or categories will be persisted to the database immediately upon editing. Row flexibility: empty lines are allowed, but at least one TODO per day must be recorded. Additional TODOs: if more than 6 tasks are needed, an option will allow adding more, automatically incrementing priority by 1 for each new item. Viewing pre-existing TODOs: Upon selecting a day in the calendar, the UI will show the selected date and day of the week alongside the list of TODOs associated with that day. Each task will include a checkbox for the is_done state (checked for true and unchecked for false). Each row will display the task description and a dropdown menu with its pre-defined category already selected. The control to add new categories to the list will remain visible whenever necessary. Data Structure TODO: TODO items will be stored in a Redis Hash data structure key (string): todo:YYYYMMDD:priority:N; date (date): YYYY-MM-DD; todo (string); priority (int): 1 - 6; is_done (boolean): default false; weekday (int): 1 - 7 starting on Monday; category (optional string): default empty."

**Additional input**: "add this to the current spec. Example: key: todo:20261126:priority:1; date: 2026-11-26; todo: Buy supplies for the Raspberry Pi; priority: 1; is_done: false; weekday: 4; category: Shopping. Category: The Categories will be stored using an optimal Redis Set (SET) structure with the key category:list, ensuring unique, non-duplicated elements. Example: SADD category:list 'Shopping' 'Home' 'Personal' 'Work'"

## Clarifications

### Session 2026-11-28

- Q: What concrete TODO example and category catalog should this specification define? → A: A canonical TODO record `todo:20261126:priority:1` (date 2026-11-26, "Buy supplies for the Raspberry Pi", priority 1, is_done false, weekday 4, category Shopping), plus a shared, unique category catalog seeded with Shopping, Home, Personal, and Work.

## User Scenarios & Testing *(mandatory)*

<!--
  IMPORTANT: User stories should be PRIORITIZED as user journeys ordered by importance.
  Each user story/journey must be INDEPENDENTLY TESTABLE - meaning if you implement just ONE of them,
  you should still have a viable MVP (Minimum Viable Product) that delivers value.

  Assign priorities (P1, P2, P3, etc.) to each story, where P1 is the most critical.
  Think of each story as a standalone slice of functionality that can be:
  - Developed independently
  - Tested independently
  - Deployed independently
  - Demonstrated to users independently
-->

### User Story 1 - Create a day's TODOs from default rows (Priority: P1)

A user opens the calendar, selects a day that has no TODOs yet, and immediately sees a ready-to-use form: the selected date and weekday plus six blank rows for priorities 1 through 6. The user types descriptions and picks categories directly in those rows, and every change is saved without pressing a save button. When the built-in categories do not fit, the user adds a new category on the spot and selects it for a TODO.

**Why this priority**: This is the entry point to the whole feature. Without the ability to create and persist a day's TODOs, there is nothing to view or manage later, so it is the smallest viable slice of value.

**Independent Test**: Select a day with no TODOs, confirm the date/weekday and six priority rows appear, type a description and choose a category in a row, add a new category and select it in another row, then re-select the day and confirm the entries and category selections are still present.

**Acceptance Scenarios**:

1. **Given** a day with no recorded TODOs, **When** the user selects that day in the calendar, **Then** the UI shows the selected date, the corresponding weekday name, and exactly six empty rows labeled for priorities 1 through 6.
2. **Given** an empty TODO row, **When** the user types a description, **Then** the description is saved immediately without any explicit save action.
3. **Given** a TODO row, **When** the user changes its category selection, **Then** the new category is saved immediately and the row shows the newly selected category.
4. **Given** the category dropdown list, **When** the user adds a new category, **Then** the new category becomes selectable in every TODO row's category dropdown, including the one being edited.
5. **Given** a day whose six rows are all empty, **When** the user tries to leave the day without entering any TODO, **Then** the UI indicates that at least one TODO must be recorded for the day.
6. **Given** a newly created TODO row, **When** it is displayed, **Then** its done checkbox is unchecked.
7. **Given** a selected date that is a Monday, **When** the day is displayed, **Then** the shown weekday corresponds to Monday (weekday value 1); a Sunday corresponds to weekday value 7.
8. **Given** a day with TODOs already entered, **When** the user re-selects that day, **Then** each saved description and category is displayed with the correct category pre-selected.

---

### User Story 2 - View and update pre-existing TODOs (Priority: P2)

A returning user selects a day and sees everything already recorded for it: the selected date and weekday, each task's description, its pre-selected category, and a completion checkbox. The user can tick a task as done or clear the tick, change a description or category as needed, and add a category if none of the existing ones apply. All changes are reflected immediately and remain after the user navigates away and back.

**Why this priority**: Daily use depends on reviewing and completing tasks, not just creating them. It builds directly on Story 1 and delivers the core ongoing value of the app.

**Independent Test**: Seed a day with several TODOs (some done, some not), select the day, verify date/weekday and each row's description and pre-selected category, toggle a checkbox, edit a description and category, add a new category, then re-select the day and confirm all changes persisted.

**Acceptance Scenarios**:

1. **Given** a day with recorded TODOs, **When** the user selects that day, **Then** the UI shows the selected date, weekday name, and one row per recorded TODO with its description and pre-selected category.
2. **Given** a TODO that is marked done, **When** its row is displayed, **Then** its checkbox is checked; **Given** a TODO that is not done, **When** its row is displayed, **Then** its checkbox is unchecked.
3. **Given** a displayed TODO, **When** the user toggles its checkbox, **Then** the done state is saved immediately and is still correct after re-selecting the day.
4. **Given** a displayed TODO, **When** the user edits its description or category, **Then** the change is saved immediately.
5. **Given** the category-add control, **When** the user needs a category that does not exist, **Then** the control is visible and adding a category makes it immediately selectable for any displayed TODO.

---

### User Story 3 - Add more than six TODOs in a day (Priority: P3)

A user who needs more than six tasks for a day chooses to add another row. Each added row is assigned the next priority number automatically, so the user never has to enter or manage a priority value by hand.

**Why this priority**: It is a valuable extension for busy days, but the majority of days are covered by the six default rows, so it can be delivered after the core create/view flows.

**Independent Test**: Fill all six default rows, add three more rows, confirm the new rows receive consecutive next priorities, enter descriptions, re-select the day, and confirm all nine TODOs appear in priority order.

**Acceptance Scenarios**:

1. **Given** a day already showing TODOs at priorities 1 through 6, **When** the user chooses to add another TODO, **Then** a new row appears with priority 7 and no manual priority entry is required.
2. **Given** a day whose highest TODO priority is 7, **When** the user adds another TODO, **Then** the new row receives priority 8, and so on for each subsequent addition.
3. **Given** a day with more than six TODOs, **When** the user re-selects that day, **Then** all TODOs are displayed as editable rows with their descriptions, categories, and done checkboxes.

---

### User Story 4 - Use the predefined category catalog and canonical example (Priority: P4)

A user creating a daily TODO finds a ready-to-use catalog containing Shopping, Home, Personal, and Work, and can assign one of these to a task without typing a new name. A concrete reference record — buying Raspberry Pi supplies on 2026-11-26 with priority 1, done state false, weekday 4, and category Shopping — documents the expected shape of a TODO and can be used to verify the daily view.

**Why this priority**: The catalog and example make category assignment immediately usable and give testers a concrete record to validate every stored field; it builds on the core create/view flows rather than replacing them.

**Independent Test**: Open a category dropdown and confirm the four predefined options; load the reference record, select 2026-11-26, and confirm the task details and category display exactly as specified.

**Acceptance Scenarios**:

1. **Given** the category catalog is initialized, **When** the user opens any category dropdown, **Then** Shopping, Home, Personal, and Work are all available as options.
2. **Given** the category catalog, **When** the user adds a category that already exists, **Then** the catalog still contains exactly one entry with that name.
3. **Given** the canonical example record has been loaded, **When** the user selects 2026-11-26, **Then** "Buy supplies for the Raspberry Pi" appears with priority 1, an unchecked done box, weekday 4, and category Shopping.
4. **Given** the example record's date, **When** its weekday is checked, **Then** the value is 4 for 2026-11-26 under the Monday-first convention.

---

### Edge Cases

- No TODOs exist for the selected day → the six default rows (priorities 1–6) are presented for on-the-fly entry.
- A day has fewer than six TODOs → recorded TODOs are shown, and the remaining default rows stay available for quick entry.
- A day has more than six TODOs → every TODO is displayed; additional rows continue to get incrementing priorities.
- All rows on a day are left empty → the UI makes clear that at least one TODO must be recorded before the day is considered complete.
- A user adds a category with a blank name → the category is not created and the user is told a name is required.
- A user adds a category whose name already exists → a duplicate is not created; the existing category is reused.
- A category is left unset on a TODO → the row shows an empty category selection and the TODO is still valid.
- The selected date falls on any weekday → the displayed weekday is computed from the selected date using Monday as the first day of the week.
- Adding several categories in one action → each distinct name is present exactly once.
- Loading sample data on a day that already has a TODO at priority 1 → the existing TODO is preserved and the sample is not silently overwritten.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The system MUST display the selected calendar date and its corresponding weekday name whenever a day is selected.
- **FR-002**: When no TODOs are recorded for the selected day, the system MUST present exactly six empty rows corresponding to priorities 1 through 6.
- **FR-003**: Each TODO row MUST provide a text input for the task description and a dropdown for assigning a category.
- **FR-004**: The system MUST provide a control for adding new categories, and any newly added category MUST become immediately available in every TODO row's category dropdown.
- **FR-005**: The category-add control MUST remain visible in both the new-TODO view and the pre-existing-TODO view.
- **FR-006**: Changes to a TODO's description MUST be persisted immediately upon editing, with no separate save action required.
- **FR-007**: Changes to a TODO's category MUST be persisted immediately upon editing, with no separate save action required.
- **FR-008**: The system MUST permit empty rows to remain on a day without discarding other entered TODOs.
- **FR-009**: The system MUST require at least one recorded TODO per day; empty rows MUST NOT count toward that minimum.
- **FR-010**: The system MUST offer an option to add TODO rows beyond the initial six.
- **FR-011**: Every newly added TODO row MUST be assigned a priority equal to the day's current highest priority plus one, without the user entering a priority value.
- **FR-012**: When pre-existing TODOs are present, the system MUST display one row per TODO with its description and category pre-selected.
- **FR-013**: Every TODO row MUST include a checkbox representing its done state: checked when done is true, unchecked when done is false.
- **FR-014**: Toggling a TODO's done checkbox MUST be persisted immediately.
- **FR-015**: A newly created TODO MUST default to not done.
- **FR-016**: A TODO's category MUST be optional and MUST default to empty when not assigned.
- **FR-017**: The weekday value for a TODO MUST be derived from its date with Monday as 1 and Sunday as 7.
- **FR-018**: The system MUST seed the shared category catalog with the four entries Shopping, Home, Personal, and Work.
- **FR-019**: The category catalog MUST contain unique entries only; adding a category whose name already exists MUST NOT create a duplicate.
- **FR-020**: The system MUST support a canonical example TODO record identified as `todo:20261126:priority:1` with date 2026-11-26, description "Buy supplies for the Raspberry Pi", priority 1, done state false, weekday 4, and category Shopping.
- **FR-021**: The example record's weekday value MUST be 4 for 2026-11-26 under the Monday-first convention.

### Key Entities *(include if feature involves data)*

- **TODO**: A single task for a specific day. Attributes: date (calendar date in `YYYY-MM-DD` form), description (text), priority (integer; 1–6 for the default rows, increasing by one for each added row), done state (true/false, false by default), weekday (integer 1–7, Monday-based), and category (optional text, empty by default). A TODO is uniquely identified within a day by its priority.
- **Category**: A named, reusable option assignable to any TODO description dropdown. Categories are shared across days, unique within the catalog, seeded with Shopping, Home, Personal, and Work, and can be added by the user at any time.
- **Example TODO (canonical reference)**: A concrete record identified as `todo:20261126:priority:1` with date 2026-11-26, description "Buy supplies for the Raspberry Pi", priority 1, done state false, weekday 4 (Thursday), and category Shopping. It documents the expected field values for verification of the daily TODO view.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: For 100% of selected days, the correct date and weekday name are displayed before any TODO is edited.
- **SC-002**: 100% of description and category edits are reflected in the stored TODO without the user performing an explicit save action.
- **SC-003**: Every day the user interacts with has at least one recorded TODO, while empty rows can coexist with it.
- **SC-004**: Starting from six TODOs, a user can add a seventh and subsequent TODOs with consecutive priorities and no manual priority entry in 100% of cases.
- **SC-005**: After re-selecting a day, 100% of TODOs show the correct descriptions, pre-selected categories, and done states as last edited.
- **SC-006**: 95% of first-time users can create and save their first daily TODO without assistance, confirmed by observation or guided testing.
- **SC-007**: 100% of category selectors offer the four seeded categories (Shopping, Home, Personal, Work) on first use.
- **SC-008**: After any sequence of category additions, every category name appears exactly once in the catalog.

## Assumptions

- Users interact with the application through its graphical, interactive screen; a calendar control is used to select a day.
- Scope is limited to creating, viewing, categorizing, and marking daily TODOs done. Deleting TODOs, editing or removing existing categories, reordering TODOs, and calendar administration are out of scope.
- The set of available categories is shared across all days, so a category added for one day is available on every other day.
- "At least one TODO per day must be recorded" means at least one TODO with an entered description is saved for that day; empty rows are visual placeholders that are not saved as TODOs until a description is entered.
- The priority range 1–6 applies to the six default rows; priorities above 6 are valid for rows added via the "add more" option.
- New category names must be non-empty and unique (case-insensitive); duplicates are not created.
- Dates and weekdays are shown in a human-readable local format; weekday is computed from the selected date rather than entered by the user.
- The requester specified that TODO records follow a Redis Hash convention keyed by `todo:YYYYMMDD:priority:N` (as in `todo:20261126:priority:1`) and that the shared category catalog is kept as a unique, non-duplicated set at key `category:list`, seeded with Shopping, Home, Personal, and Work; these are treated as supplied project data conventions and detailed during planning rather than being new user-facing requirements.
- The canonical TODO example is treated as reference/fixture data that documents and verifies the expected field values; it is not preloaded into users' live calendars unless seeding is explicitly requested.
