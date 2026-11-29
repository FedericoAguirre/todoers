# Data Model: Daily TODO Management

**Branch**: `001-daily-todo-management` | **Date**: 2026-11-28

## Overview

Two persistent entities exist: a **TODO** (one task for one day) and a **Category** (a reusable name in a shared catalog). All Redis access is confined to `src/data/` repository implementations, per Constitution Principle I. Configuration values (Redis endpoint/database) are runtime inputs, not entities.

## Entity: TODO

Stored as one Redis hash per task.

- **Key**: `todo:YYYYMMDD:priority:N` — e.g., `todo:20261126:priority:1`.
- **Fields**:

| Field | Type | Required | Default | Notes |
|-------|------|----------|---------|-------|
| `date` | ISO date string (`YYYY-MM-DD`) | Yes | — | Must match the `YYYYMMDD` portion of the key. |
| `todo` | String (description) | Yes for persisted rows | empty | An empty row is a UI placeholder and is not persisted. |
| `priority` | Integer | Yes | — | 1–6 for the six default rows; each added row takes current highest + 1. |
| `is_done` | Boolean | Yes | `false` | Rendered as a checked/unchecked checkbox. |
| `weekday` | Integer 1–7 | Yes | derived | 1 = Monday … 7 = Sunday; computed from `date`. |
| `category` | String | No | empty | Must be empty or a member of the category catalog. |

- **Identity**: unique by `(date, priority)`, expressed by the key. Two tasks on the same day cannot share a priority.
- **Relationships**: `category` references a `Category` name in the shared catalog; the reference is by name and may be empty.
- **Validation rules**:
  - Date must parse as `YYYY-MM-DD`; weekday must equal `number_from_monday()` of that date (e.g., 2026-11-26 → 4).
  - Priority must be a positive integer; added rows increment the day's current maximum by one.
  - A day must end with at least one persisted TODO with a non-empty `todo` value; empty rows do not count.
  - `category` must be empty or present in `category:list`.

### Canonical Example (reference fixture)

| Field | Value |
|-------|-------|
| Key | `todo:20261126:priority:1` |
| `date` | `2026-11-26` |
| `todo` | `Buy supplies for the Raspberry Pi` |
| `priority` | `1` |
| `is_done` | `false` |
| `weekday` | `4` (Thursday) |
| `category` | `Shopping` |

This fixture documents the expected shape and is used by acceptance checks; it is not loaded into live calendars by default.

### State Transitions

- **Placeholder → Persisted**: A default row exists only in the UI until a non-empty description is entered; the first edit creates the hash.
- **Not done ⇄ Done**: The `is_done` field toggles between `false` and `true` when the checkbox changes; no other lifecycle state exists.
- **Category change**: `category` may be set, changed to another catalog member, or cleared to empty; changes persist immediately.
- **Row addition**: A new row receives `max(existing priorities) + 1` (or 1 if no rows exist) and follows the placeholder → persisted path. Deletion of TODOs is out of scope.

## Entity: Category

Stored as members of a single Redis set.

- **Key**: `category:list` (SET).
- **Fields**: each member is a category name string; there is no separate record per category.
- **Seed values**: `Shopping`, `Home`, `Personal`, `Work`.
- **Validation rules**:
  - Name must be non-empty after trimming whitespace.
  - Names are unique; comparison is case-insensitive and one canonical spelling is retained. `SADD` plus a case-insensitive membership check prevents duplicates.
  - The catalog is shared across all days and TODOs.
- **Relationships**: referenced by `TODO.category`; removal of a category is out of scope, so references remain valid.
- **State transitions**: A category is added once and becomes immediately selectable; re-adding an existing name is a no-op (reuse).

### Internal Sequencing Key

- **Key**: `todo:YYYYMMDD:next` — internal counter used only to allocate priorities for rows added beyond the six defaults. It starts at the greater of 6 or the highest stored priority, so the first added row receives priority 7 and each subsequent row increments by one. It is not a TODO record and is never displayed.

## Repository Interfaces (data layer)

- `TodoRepository`: load a day's TODOs ordered by priority, check existence of a priority, save/update a TODO, compute next priority, check that a day has at least one recorded TODO.
- `CategoryRepository`: list all categories, add a category (duplicate-safe), check membership.
- Implementations: `RedisTodoRepository`, `RedisCategoryRepository` (real), plus in-memory fakes for tests. Controllers depend on the traits, never on Redis directly.

## Derived/Non-Persisted Values

- **Weekday label**: human-readable weekday name derived from `date` for display.
- **Selected date**: the calendar selection supplied in the route (`/day/{date}`); it drives which keys are loaded.
- **Display order**: TODOs are sorted ascending by `priority` when rendered.
