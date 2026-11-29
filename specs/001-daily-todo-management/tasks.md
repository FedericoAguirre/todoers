---

description: "Task list for Daily TODO Management feature implementation"
---

# Tasks: Daily TODO Management

**Input**: Design documents from `/specs/001-daily-todo-management/`

**Prerequisites**: plan.md (required), spec.md (required for user stories), research.md, data-model.md, contracts/

**Tests**: No automated test-writing tasks are included — tests were not explicitly requested in the feature specification. Validation is performed through `specs/001-daily-todo-management/quickstart.md` and a final `cargo test` run.

**Organization**: Tasks are grouped by user story to enable independent implementation and testing of each story.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies)
- **[Story]**: Which user story this task belongs to (US1–US4)
- Exact file paths are included in every task description

## Path Conventions

- Single Rust project: `src/`, `tests/`, `static/`, `.github/workflows/` at repository root
- Paths below follow the concrete structure in `plan.md`

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Project initialization and basic structure

- [X] T001 Create the directory structure defined in plan.md: `src/models/`, `src/data/`, `src/controllers/`, `src/views/`, `static/js/`, `tests/unit/`, `tests/integration/`, `.github/workflows/`
- [X] T002 [P] Add the four justified crates to `Cargo.toml` (`axum`, `tokio`, `redis` with async feature, `chrono`) using the dependency justifications in `specs/001-daily-todo-management/research.md`
- [X] T003 [P] Add vendored frontend assets: HTMX at `static/htmx.min.js` and Tailwind build input at `tailwind.css` (directives, resets, theme tokens, custom utilities)
- [X] T004 [P] Add `.github/workflows/release.yml` to cross-compile release binaries for `arm-unknown-linux-gnueabihf` (armv6l) and `x86_64-unknown-linux-gnu` and upload both artifacts

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Core infrastructure that MUST be complete before ANY user story can be implemented

**⚠️ CRITICAL**: No user story work can begin until this phase is complete

- [X] T005 Implement runtime configuration in `src/config.rs`: read `REDIS_URL` (default `redis://127.0.0.1:6379/0`) and `REDIS_DB`; development uses `192.168.100.254:6379` database `1`, deployment uses local Redis database `0`
- [X] T006 [P] Define `TodoRepository` and `CategoryRepository` traits in `src/data/traits.rs` as the only interfaces controllers may use for persistence
- [X] T007 [P] Implement Redis connection construction only in `src/data/redis_client.rs` using the config from `src/config.rs`
- [X] T008 Define the `Todo` model in `src/models/todo.rs` with verbatim constraints: "date must parse as `YYYY-MM-DD`; weekday must equal `number_from_monday()` of that date (e.g., 2026-11-26 → 4)", "priority must be a positive integer", "is_done default false", "category must be empty or present in `category:list`", and "a day must end with at least one persisted TODO with a non-empty `todo` value; empty rows do not count"
- [X] T009 [P] Define the `Category` model in `src/models/category.rs` with verbatim constraints: "Name must be non-empty after trimming whitespace" and "Names are unique; comparison is case-insensitive and one canonical spelling is retained"
- [X] T010 Implement in-memory fake repositories in `src/data/memory_repository.rs` implementing the traits in `src/data/traits.rs` so router-level validation runs without a live Redis
- [X] T011 Implement the centralized HTML escaping helper in `src/views/html.rs` for all user-entered descriptions and category names
- [X] T012 Implement application bootstrap and router shell in `src/main.rs` with `GET /health`, static file serving from `/static/`, and module script tags
- [X] T013 Implement the HTML layout shell in `src/views/layout.rs` linking exactly one stylesheet (`/static/styles.css`) and the ES modules `/static/js/dom.js`, `/static/js/todo-form.js`, `/static/js/category-picker.js`

**Checkpoint**: Foundation ready — user story implementation can now begin in parallel

---

## Phase 3: User Story 1 - Create a day's TODOs from default rows (Priority: P1) 🎯 MVP

**Goal**: Selecting a day with no TODOs shows the date, weekday, and six rows for priorities 1–6; descriptions and categories are auto-saved on edit and a new category can be added on the fly.

**Independent Test**: Open a day with no TODOs; confirm date, weekday and exactly six empty rows; type a description and select a category without saving; add a new category; re-select the day and confirm values persist.

### Implementation for User Story 1

- [X] T014 [P] [US1] Implement `TodoRepository` hash CRUD (`HSET`, `HGETALL`, `HEXISTS`) for keys `todo:YYYYMMDD:priority:N` in `src/data/redis_todo_repository.rs`, including the `has_recorded_todo` check
- [X] T015 [P] [US1] Implement the full day view rendering selected date, weekday name/value, and six empty priority rows in `src/views/day_view.rs`
- [X] T016 [US1] Implement single-row markup with description input, category select, done checkbox, and HTMX attributes in `src/views/todo_row_view.rs`
- [X] T017 [US1] Implement `GET /day/{date}` returning the day page (400 for an invalid date) in `src/controllers/day_controller.rs`
- [X] T018 [US1] Implement `PATCH /todos/{date}/{priority}/description` auto-save (`hx-trigger="change"` and `keyup changed delay:300ms`) in `src/controllers/todo_controller.rs`
- [X] T019 [US1] Implement `PATCH /todos/{date}/{priority}/category` auto-save (`hx-trigger="change"`) with catalog validation in `src/controllers/todo_controller.rs`
- [X] T020 [P] [US1] Implement shared DOM helpers with explicit named exports in `static/js/dom.js`
- [X] T021 [US1] Implement `initTodoForm` export in `static/js/todo-form.js` for client-side validation feedback on description and category inputs
- [X] T022 [US1] Wire the US1 routes into the router in `src/main.rs` and surface the "at least one TODO per day" validation feedback in `src/views/day_view.rs`
- [X] T023 [US1] Manually verify empty-day rendering, auto-save, and re-select persistence against steps 1–2 of `specs/001-daily-todo-management/quickstart.md`

**Checkpoint**: User Story 1 is fully functional and independently testable (MVP increment)

---

## Phase 4: User Story 2 - View and update pre-existing TODOs (Priority: P2)

**Goal**: A returning user sees all recorded TODOs with descriptions, pre-selected categories, and done checkboxes, and can toggle done state with immediate persistence.

**Independent Test**: Seed a day with done and not-done TODOs, select the day, verify fields and checkbox states, toggle a checkbox, re-select the day and confirm persistence.

### Implementation for User Story 2

- [X] T024 [US2] Implement done-state persistence in `src/data/redis_todo_repository.rs` updating the `is_done` field of `todo:YYYYMMDD:priority:N`
- [X] T025 [US2] Implement `PATCH /todos/{date}/{priority}/done` returning the checkbox fragment in `src/controllers/todo_controller.rs`
- [X] T026 [US2] Render pre-existing TODOs sorted by priority with the stored category pre-selected in `src/views/day_view.rs`
- [X] T027 [US2] Add accessible labels, `aria-live` validation feedback, and keyboard/focus support to every row control in `src/views/todo_row_view.rs`
- [X] T028 [US2] Verify done-state and pre-selected category persistence against step 4 of `specs/001-daily-todo-management/quickstart.md`

**Checkpoint**: User Stories 1 and 2 both work independently

---

## Phase 5: User Story 3 - Add more than six TODOs in a day (Priority: P3)

**Goal**: Users can add rows beyond six; each new row gets priority equal to the current highest plus one, with no manual priority entry.

**Independent Test**: Fill six rows, add three more, confirm priorities 7/8/9, re-select the day and confirm all rows appear in priority order.

### Implementation for User Story 3

- [X] T029 [US3] Implement next-priority computation (`max(existing priorities) + 1`, or 1 when none exist) in `src/data/redis_todo_repository.rs`
- [X] T030 [US3] Implement `POST /day/{date}/todos` returning a new row fragment for the next priority in `src/controllers/day_controller.rs`
- [X] T031 [US3] Implement the new-row HTMX fragment rendering in `src/views/todo_row_view.rs`
- [X] T032 [US3] Add the always-visible add-TODO button and its HTMX target/swap attributes in `src/views/day_view.rs`
- [X] T033 [US3] Verify priority increment and re-display ordering against step 5 of `specs/001-daily-todo-management/quickstart.md`

**Checkpoint**: All three core user stories are independently functional

---

## Phase 6: User Story 4 - Use the predefined category catalog and canonical example (Priority: P4)

**Goal**: A shared, unique category catalog seeded with Shopping, Home, Personal, and Work is available in every dropdown, duplicates are prevented, and the canonical example fixture is verifiable.

**Independent Test**: Confirm the four seeded options in any dropdown, add a new category and a duplicate, then load the canonical example and confirm all field values.

### Implementation for User Story 4

- [X] T034 [P] [US4] Implement `CategoryRepository` with `SADD`, `SMEMBERS`, `SISMEMBER` and duplicate-safe add in `src/data/redis_category_repository.rs`
- [X] T035 [US4] Seed `category:list` with `Shopping`, `Home`, `Personal`, `Work` on first initialization in `src/data/redis_category_repository.rs`
- [X] T036 [US4] Implement `POST /categories` with blank-name `400` and duplicate `409` responses plus an OOB options fragment in `src/controllers/category_controller.rs`
- [X] T037 [US4] Implement category `<select>` options and out-of-band options fragment rendering in `src/views/todo_row_view.rs`
- [X] T038 [P] [US4] Implement `initCategoryPicker` export in `static/js/category-picker.js` for category-add validation and focus management
- [X] T039 [US4] Verify the canonical example `todo:20261126:priority:1` renders with date 2026-11-26, description "Buy supplies for the Raspberry Pi", priority 1, unchecked done, weekday 4, category Shopping, per step 6 of `specs/001-daily-todo-management/quickstart.md`

**Checkpoint**: All user stories are independently functional

---

## Phase 7: Polish & Cross-Cutting Concerns

**Purpose**: Quality gates and deployment validation across all stories

- [X] T040 [P] Run `cargo fmt` and `cargo clippy` and fix all warnings across `src/`
- [X] T041 [P] Finalize the single stylesheet `static/styles.css` from `tailwind.css` with responsive reflow and WCAG 2.1 AA focus/contrast styles
- [X] T042 Verify no inline `<script>` or `style` attributes exist and only ES modules are used in `src/views/layout.rs`
- [X] T043 Run `cargo test` and `cargo build --release` from the repository root per `specs/001-daily-todo-management/quickstart.md`
- [X] T044 Run the full quickstart validation including armv6l cross-compile and SSH deployment smoke check per `specs/001-daily-todo-management/quickstart.md`

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: No dependencies — can start immediately
- **Foundational (Phase 2)**: Depends on Setup completion — **BLOCKS all user stories**
- **User Stories (Phase 3–6)**: All depend on Foundational completion; they can then proceed in parallel if staffed, or sequentially in priority order (US1 → US2 → US3 → US4)
- **Polish (Phase 7)**: Depends on all desired user stories being complete

### User Story Dependencies

- **US1 (P1)**: Starts after Foundational — no dependencies on other stories
- **US2 (P2)**: Starts after Foundational — reuses US1 row rendering but independently testable
- **US3 (P3)**: Starts after Foundational — reuses US1 row rendering but independently testable
- **US4 (P4)**: Starts after Foundational — category catalog is consumed by US1/US2 views but can be implemented and tested independently with the in-memory fakes

### Within Each User Story

- Models and view helpers before controllers/endpoints
- Repository implementations before controllers that call them
- Core implementation before manual validation against `quickstart.md`

### Parallel Opportunities

- Phase 1: T002, T003, T004 touch different files and can run together
- Phase 2: T006, T007, T009 can run together; T008 and T011 are also independent
- Phase 3: T014 and T015 can run together; T020 and T021 touch different JS files
- Phase 6: T034 and T038 can run together
- Phase 7: T040 and T041 can run together
- Different user stories can be worked on in parallel once Foundational is complete

---

## Parallel Example: User Story 1

```bash
# Launch independent repository and view work together:
Task: "Implement TodoRepository hash CRUD in src/data/redis_todo_repository.rs" (T014)
Task: "Implement full day view rendering in src/views/day_view.rs" (T015)

# Then launch independent JS module work together:
Task: "Implement shared DOM helpers in static/js/dom.js" (T020)
Task: "Implement initTodoForm in static/js/todo-form.js" (T021)
```

---

## Implementation Strategy

### MVP First (User Story 1 only)

1. Complete Phase 1: Setup
2. Complete Phase 2: Foundational (CRITICAL — blocks all stories)
3. Complete Phase 3: User Story 1
4. **STOP and VALIDATE**: test US1 independently using quickstart steps 1–2
5. Deploy/demo if ready

### Incremental Delivery

1. Setup + Foundational → foundation ready
2. US1 → validate → deploy/demo (MVP)
3. US2 → validate → deploy/demo
4. US3 → validate → deploy/demo
5. US4 → validate → deploy/demo
6. Each story adds value without breaking previous stories

### Parallel Team Strategy

With multiple developers:

1. Team completes Setup + Foundational together
2. Once Foundational is complete: Developer A → US1, Developer B → US2, Developer C → US3, Developer D → US4
3. Stories complete and integrate independently via the repository traits

---

## Notes

- `[P]` tasks = different files, no dependencies on incomplete tasks
- `[Story]` label maps a task to a user story for traceability; setup, foundational and polish tasks carry no story label
- Each user story is independently completable and testable
- Commit after each task or logical group
- Stop at any checkpoint to validate a story independently
- Avoid vague tasks, same-file conflicts among parallel tasks, and cross-story dependencies that break independence
