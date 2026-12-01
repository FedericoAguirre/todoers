# HTTP / HTMX UI Contract: Daily TODO Management

**Branch**: `001-daily-todo-management` | **Date**: 2026-11-28

This is the interface the server exposes to the browser. All responses are HTML (full pages or fragments) except error payloads, which are HTML fragments with a human-readable message. Static assets are served from `/static/`.

## Conventions

- Dates in paths use `YYYY-MM-DD`; the canonical example is `2026-11-26`.
- Form fields are URL-encoded (`application/x-www-form-urlencoded`).
- Successful edits return `200 OK` with either an empty body or a small HTML fragment; HTMX uses `hx-target`/`hx-swap` to place fragments.
- Out-of-band swaps (`hx-swap-oob="true"`) refresh the category option list wherever it appears.
- Validation errors return `400 Bad Request` with an `aria-live` alert fragment; duplicates return `409 Conflict`.
- No authentication is required; the app is a local single-user tool on a trusted LAN.

## Endpoints

### GET `/`

Redirect (`303`) to `/day/{today}` where today is the server's current local date.

### GET `/day/{date}`

Returns the full SSR page for the selected day.

- **Response**: HTML document containing:
  - Selected date and its weekday name plus numeric weekday (1–7, Monday-first).
  - One editable row per recorded TODO, sorted by ascending priority; if none exist, exactly six empty rows for priorities 1–6.
  - Each row: description text input, category `<select>` with current catalog options and the stored category pre-selected, done checkbox reflecting `is_done`.
  - A category-add form (text input + submit) and an add-TODO button, both always visible.
- **Errors**: `400` for an invalid date.

### PATCH `/todos/{date}/{priority}/description`

Auto-save a TODO description.

- **Form field**: `todo` (string; may be empty while editing).
- **HTMX trigger**: `change` and `keyup changed delay:300ms`.
- **Response**: `200` empty body on success; `400` if `date`/`priority` invalid.
- **Effect**: Creates or updates the hash at `todo:YYYYMMDD:priority:N`.

### PATCH `/todos/{date}/{priority}/category`

Assign or clear a category.

- **Form field**: `category` (empty or a catalog member).
- **HTMX trigger**: `change`.
- **Response**: `200` empty body; `400` if the category is not in the catalog.
- **Effect**: Updates the hash field `category`.

### PATCH `/todos/{date}/{priority}/done`

Toggle the done state.

- **Form field**: `is_done` (`true` or `false`).
- **HTMX trigger**: `change`.
- **Response**: `200` with the checkbox fragment (checked/unchecked state), targeted at the row's checkbox cell.
- **Effect**: Updates the hash field `is_done`.

### POST `/day/{date}/todos`

Add a row beyond the current six.

- **Form fields**: none required.
- **Response**: `200` with a new row fragment for priority `max(existing) + 1`, inserted after the last row.
- **Effect**: Creates a placeholder row (no hash until a description is entered).

### POST `/todos/clone`

Clone the source day's TODOs onto a target date.

- **Form fields**: `source` and `target`, both `YYYY-MM-DD` calendar dates.
- **HTMX trigger**: submit on the "Clone day" form; the response replaces `#day-main` and updates the navigation out of band.
- **Response**: `200` with the full Todos view for the target date (date, weekday, rows and date picker) plus a confirmation message with the number of cloned TODOs and the target date; `400` if a date is invalid or the source day has no recorded TODOs.
- **Effect**: Reads `todo:YYYYMMDD:priority:N` for the source day and writes new hashes for the target day. Each copy keeps `todo`, `priority` and `category`; `weekday` is recomputed from the target date and `is_done` is forced to `false`. The source day is unchanged. When the target day is empty, source priorities are preserved; otherwise the copies continue after the target day's highest existing priority, so no stored TODO is overwritten. Cloning is not deduplicated. The selected day, the date picker and the remembered-day cookie follow the target date.

### POST `/categories`

Add a category to the shared catalog.

- **Form field**: `name` (non-empty string).
- **Response**: `200` with an OOB `<select>` options fragment reflecting the new category; `400` if blank; `409` if it already exists (case-insensitive), with an `aria-live` message fragment.
- **Effect**: `SADD category:list "name"` when new; no-op on duplicates.

### GET `/health`

Returns `200 OK` with a short plain-text status. Used by deployment smoke checks.

## Static Assets

| Path | Content |
|------|---------|
| `/static/styles.css` | Single stylesheet (Tailwind output + custom CSS). |
| `/static/js/dom.js` | Shared DOM helpers, ES module exports. |
| `/static/js/todo-form.js` | Auto-save and add-row behavior, exports `initTodoForm`. |
| `/static/js/category-picker.js` | Category add/select behavior, exports `initCategoryPicker`. |
| `/static/htmx.min.js` | Vendored HTMX library (no CDN). |

## Accessibility Contract

- Every input/select/checkbox has an associated `<label>`; the category-add field and add-row button are labeled too.
- Validation feedback is rendered in a programmatically associated element with `aria-live="polite"`.
- Keyboard operation and visible focus indicators are required for every control; layout reflows without horizontal scrolling at narrow widths.
- All rendered page and fragment markup must satisfy WCAG 2.1 AA (Constitution Principle IV).
