# Feature Specification: Import Todos Module

**Feature ID**: 006

**Feature name**: `006_import_todos`

**Status**: PO-reviewed — ready for planning

**Created**: 2026-12-05

**Author role**: Product Owner (expert review / refinement)

**Source request (verbatim)**

> As a todoers user, I want to be able to import batch todos, so I can track 2 years of todos history.
>
> I have 2 years of todos saved in Markdown files.
>
> ## Markdown files
> - Every Markdown file has 1 month of tracked todos.
> - They have groups of todos per weekday.
> - The files are written in Spanish language.
>
> - todo examples:
> ```markdown
> # TODOS 202507
> 
> ---
> 
> ## 20250701 - Martes
> 
> - [x] 1. Trabajar en Alerts | Laboral
> - [ ] 2. Trabajar en tooling | Laboral
> - [x] 3. [[Ejercicio]] | Salud
> - [x] 4. Ir por Erin | Familiar
> - [ ] 5. Leer [[Rust]]book | Educación
> - [ ] 6. Leer Tesis | Educación
> ```
>
> The `# TODOS 202507` represents the year and month with format YYYYMM.
> The `## 20250701 - Martes` represents the day with fotmat YYYYMM and weekday separated by "-".
> The is_done attribute can be represented by a `[x]` or `[X]`.
> The todos priority is represented by 1. ... 6.
> The following text represent the todo description and category separated by "|", respectively.
>
> ## Rules
> - The newly detected categories are added to the category catalog.
> - The imported todos overwrite existent todos and state.
> - The imported todos follow the actual rules and architecture.
>
> ## Acceptance criteria
> - The todoers app has a new accessible webpage to import todos.
> - I can import todo files by using the webpage or a rest api endpoint.
> - The documentation is updated. REST API documentation exists.
> - The import webpage reports a summary of the imported files.
> - Imports can hold 1 to 3 files at a time.
> - A list of imported files is visible.

**Scope of this document**: requirements definition only. No production code is included. This is the input for planning and implementation.

---

## 1. Product Review Summary

The request is valid and valuable: importing two years of Markdown history removes manual capture and makes reports meaningful immediately. The draft is directionally correct, but it leaves risky behavior undefined (overwrite scope, parse errors, duplicates, category handling, and API contract). This review clarifies those decisions so implementation is safe, idempotent, and testable.

### 1.1 PO Decisions (binding)

| ID | Decision | Rationale |
| :-- | :-- | :-- |
| D-001 | Overwrite is **day-scoped**: for each imported date, replace that date's existing TODOs with the imported TODOs for that date. Dates not present in the import are untouched. | Matches "overwrite existent todos and state" without destroying unrelated data; makes re-import idempotent. |
| D-002 | An import run accepts **1 to 3 Markdown files** (`.md` / `.markdown`, UTF-8 text). Enforced server-side. | Matches acceptance criteria and keeps requests small on the Pi. |
| D-003 | Parsing is **strict per file**: a malformed file is rejected with line-level errors and **no data from that file is written**. Valid files in the same request are still processed; the summary reports each file's outcome. | Prevents silent data loss/corruption while giving useful feedback. |
| D-004 | The day heading date is authoritative. The weekday name (Spanish) is informational; the stored weekday is recomputed from the date (`chrono`, Monday=1..Sunday=7) as today. A weekday-name mismatch is reported as a warning, not a fatal error. | Keeps existing data model rules; avoids locale coupling. |
| D-005 | A TODO line format is `- [ ] N. DESCRIPTION | CATEGORY` where checkbox is `[ ]`, `[x]`, or `[X]`; `N` is the priority integer; `| CATEGORY` is optional. Description and category are trimmed; description may keep Markdown/Obsidian markup (e.g. `[[Rust]]book`). | Preserves the user's notes while mapping to the current model. |
| D-006 | Missing category means empty category (`""` / Uncategorized in reports). A non-empty category is added to `category:list` if not already present (case-insensitive uniqueness, existing rule). | Reuses current category behavior; no new category model. |
| D-007 | Priority must be a positive integer (`>= 1`). Duplicate priorities within the same imported date are a file error. Priorities are preserved as given (they do not need to be contiguous or limited to 6). | Prevents key collisions (`todo:YYYYMMDD:priority:N`) and preserves history faithfully. |
| D-008 | The web page and the REST API use the same import service/validation. The API is documented in README (request/response, errors, examples). | One behavior, two entry points; no hidden logic. |
| D-009 | "List of imported files is visible" means the import page shows the result of the current import (file name, status, month, days imported, todos imported, categories added, warnings/errors) and keeps a visible in-page list of files processed during the current session/page view. No new persistence is required for import history. | Testable without adding a new storage model. |
| D-010 | No new crate unless strictly necessary; file upload uses Axum's built-in multipart support already available in the stack. No background jobs, no JS framework. | Matches AGENTS.md constraints and Pi limits. |

---

## 2. Problem and Value

### Problem
The user has two years of TODO history in monthly Markdown files. Re-entering them manually is slow, error-prone, and blocks meaningful historical reports.

### Value
- Bootstraps the app with real historical data.
- Makes the Reports module useful immediately.
- Preserves completion state (`is_done`) and category history.
- Keeps import repeatable (re-importing a corrected month fixes that month).

### Success measure
A user can import a month file through the web page or API, see a clear summary, and immediately view the imported days in Todos and aggregated in Reports.

- todo examples:

```markdown
# TODOS 202507

---

## 20250701 - Martes

- [x] 1. Trabajar en Alerts | Laboral
- [ ] 2. Trabajar en tooling | Laboral
- [x] 3. [[Ejercicio]] | Salud
- [x] 4. Ir por Erin | Familiar
- [ ] 5. Leer [[Rust]]book | Educación
- [ ] 6. Leer Tesis | Educación
```

The `# TODOS 202507` represents the year and month with format YYYYMM.
The `## 20250701 - Martes` represents the day with fotmat YYYYMM and weekday separated by "-".
The is_done attribute can be represented by a `[x]` or `[X]`.
The todos priority is represented by 1. ... 6.
The following text represent the todo description and category separated by "|", respectively.

Here are a couple of files examples: @ai/features/todos/006_import_todos

## Rules

- The newly detected categories are added to the category catalog.
- The imported todos overwrite existent todos and state.
- The imported todos follow the actual rules and architecture.

## Acceptance criteria

- The todoers app has a new accessible webpage to import todos.
- I can import todo files by using the webpage or a rest api endpoint.
- The documentation is updated. REST API documentation exists.
- The import webpage reports a summary of the imported files.
- Imports can hold 1 to 3 files at a time.
- A list of imported files is visible.