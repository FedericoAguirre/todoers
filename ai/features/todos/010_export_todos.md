# Export TODOs to CSV (Web Download and REST API)

As a user of the Todos app, I want to export the TODOs of a date range I choose as a CSV file, from a dedicated Export page and from a REST API, so that I can keep a copy of my data outside the app, open it in a spreadsheet, and feed it to other tools.

Estimated Development Time: 240 minutes (60 CSV rendering service + 45 web route and Import form + 30 REST API + 60 tests + 15 documentation + 30 verification).

## Acceptance Criteria

- The app has a dedicated **Export** page (`GET /export`) with its own navigation entry, separate from Import. The page holds the export form: two native date inputs (start and end) and a Download button that submits a GET to /todos/export.csv. The Import page keeps only the import form.
- GET /todos/export.csv validates the range: a missing end date defaults to today; a missing start date or an inverted range (start after end) returns 400; an invalid date returns 400.
- The CSV has one header row (key,date,weekday,priority,description,category,is_done) and one row per recorded TODO in the range, ordered by date then priority; the key column holds the Redis key (todo:YYYYMMDD:priority:N).
- Field formats: weekday is the Monday-based number 1-7, is_done is true/false, and descriptions are escaped per RFC 4180 (embedded quotes doubled, fields containing a comma, quote or newline wrapped in double quotes). TODOs with an empty description are included with an empty field.
- The file is comma-separated UTF-8 without BOM, served as text/csv; charset=utf-8 with Content-Disposition attachment and filename todos_YYYYMMDD_YYYYMMDD.csv (start and end dates, always both, even when they are the same day).
- When the range has no TODOs, no file is downloaded: the Export page is shown again with a visible notice explaining that the range has no TODOs.
- GET /api/todos/export?start=YYYY-MM-DD&end=YYYY-MM-DD returns the same CSV and the same filename; the same validation rules apply (missing end defaults to today, missing start or inverted range returns 400 with a JSON error).
- When the range has no TODOs, the API returns 404 with JSON {"error":"no_todos_in_range"} instead of a file.
- A Redis failure during export returns 503: a retry page on the web route (same pattern as the reports 503) and a JSON error on the API.
- There is no limit on the length of the exported range.
- No new crates unless justified under the crate rule; one store read per request (reuse list_all and filter by range in the service layer).
- Tests cover CSV escaping (commas, quotes, newlines in descriptions), row ordering, the empty range (web notice and API 404), invalid parameters (400), the missing-end-defaults-to-today rule, the filename, and the content type.

## Architectural Notes

- Add a pure export service that takes the TODOs and the validated range and returns the CSV text; the controller owns all I/O, headers and the filename, following the strict MVC rule and the existing split between controllers, services and views.
- Mirror the import module's structure (import_controller.rs already serves a web page and a REST API side by side with JSON errors): the export web route and the export API route share the same service and the same validation, and differ only in how they render the result.
- Reuse list_all() for the read (single SCAN plus pipelined HGETALL, no KEYS, no index, no cache) and filter by date range in the service; no new repository method is needed.
- The export form is a plain GET form on the dedicated Export page (method="get", action="/todos/export.csv", native <input type="date"> fields, no JavaScript module); the Import page keeps only the import form, and Export is the active navigation entry while on the Export page.
- **Decided (2026-12-05, user request):** export lives on its own **Export** page (`GET /export`) with its own navigation entry, rather than as a form embedded in the Import page. The nav menu is now `Todos`, `Categories`, `Reports`, `Import`, `Export`. The export view is `export_view.rs`; the Import page no longer renders the export form.
- UTF-8 without BOM is a deliberate decision: Excel on Windows may misrender accented characters without a BOM, and that tradeoff was accepted in favor of the standard format.
- No authentication is added: the app is single-user and local, and the export follows the same access model as the rest of the app.
- Out of scope: PDF or Excel export, scheduled or recurring exports, export from the Reports page, filters by category or completion state (the range is the only filter), and pagination.
