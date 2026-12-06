use axum::response::Html;

use super::html::escape;
use super::nav_view::Active;
use crate::services::import_service::{FileReport, FileStatus, ImportSummary};

/// Placeholder shown until the first import in the current page view.
pub fn empty_history() -> String {
    "<li id=\"import-empty\" class=\"import-empty\">No files imported in this view yet.</li>"
        .to_string()
}

/// Visible feedback rendered above the forms (validation or empty range).
pub struct PageNotice<'a> {
    pub message: &'a str,
    pub is_error: bool,
}

/// Render the complete Import page with no notice. `history` holds any run
/// already rendered (used by the no-JavaScript full-page response).
pub fn render(history: &str, todos_href: &str) -> Html<String> {
    render_with_notice(history, todos_href, None)
}

/// Render the complete Import page, optionally with a notice from the export
/// route (validation error or an empty range).
pub fn render_with_notice(
    history: &str,
    todos_href: &str,
    notice: Option<PageNotice<'_>>,
) -> Html<String> {
    let history = if history.is_empty() {
        empty_history()
    } else {
        history.to_string()
    };
    let body = format!(
        r##"<main class="page">
  <header class="page-header">
    <h1>Import TODOs</h1>
    <p class="selected-day">Upload 1 to 3 monthly Markdown files. Imported days replace the stored TODOs for those dates; other dates stay untouched.</p>
  </header>
  {notice}
  <section class="import-section" aria-labelledby="import-form-heading">
    <h2 id="import-form-heading">Choose files</h2>
    <form id="import-form" class="import-form" method="post" action="/import"
      enctype="multipart/form-data" hx-post="/import" hx-encoding="multipart/form-data"
      hx-target="#import-history" hx-swap="afterbegin">
      <label for="import-files">Markdown files (1 to 3)</label>
      <input id="import-files" name="files" type="file" accept=".md,.markdown,text/markdown"
        multiple required aria-describedby="import-help import-limit">
      <button type="submit" class="button">Import files</button>
      <p id="import-help" class="hint">UTF-8 text with a <code># TODOS YYYYMM</code> heading and
        <code>## YYYYMMDD - Weekday</code> day headings. Each TODO is
        <code>- [ ] N. Description | Category</code>; mark done with <code>[x]</code> or
        <code>[X]</code>. The category is optional.</p>
      <p id="import-limit" class="hint">At most 3 files per import. A file with an error is
        rejected as a whole and writes nothing.</p>
    </form>
    <details class="import-format">
      <summary>Markdown format example</summary>
      <pre><code># TODOS 202507

## 20250701 - Martes

- [x] 1. Trabajar en Alerts | Laboral
- [ ] 2. Trabajar en tooling | Laboral
- [x] 3. [[Ejercicio]] | Salud</code></pre>
      <p>The day heading date is authoritative. The Spanish weekday name is checked
        and a mismatch appears as a warning, not as a failure.</p>
    </details>
  </section>
  <section class="import-section" aria-labelledby="export-form-heading">
    <h2 id="export-form-heading">Export TODOs</h2>
    <form id="export-form" class="export-form" method="get" action="/todos/export.csv">
      <label for="export-start">Start date</label>
      <input id="export-start" name="start" type="date" required
        aria-describedby="export-help">
      <label for="export-end">End date</label>
      <input id="export-end" name="end" type="date" aria-describedby="export-help">
      <button type="submit" class="button">Download CSV</button>
      <p id="export-help" class="hint">Downloads every TODO between the two dates as a CSV
        file. The end date defaults to today when left empty; both dates are inclusive.</p>
    </form>
  </section>
  <section class="import-history-section" aria-labelledby="import-history-heading">
    <h2 id="import-history-heading">Imported files</h2>
    <ol id="import-history" class="import-history" aria-live="polite">{history}</ol>
  </section>
  <div id="status" role="status" aria-live="polite" class="sr-only"></div>
</main>"##,
        notice = render_notice(notice),
        history = history,
    );

    super::layout::page("Import", body, Active::Import, todos_href)
}

fn render_notice(notice: Option<PageNotice<'_>>) -> String {
    match notice {
        Some(PageNotice {
            message,
            is_error: true,
        }) => format!(
            r#"<p class="notice is-error" role="alert">{}</p>"#,
            escape(message)
        ),
        Some(PageNotice {
            message,
            is_error: false,
        }) => format!(r#"<p class="notice" role="status">{}</p>"#, escape(message)),
        None => String::new(),
    }
}

/// Same retry page pattern as the reports 503: a full page with a working link.
pub fn render_unavailable(todos_href: &str) -> Html<String> {
    let body = r##"<main class="page">
  <header class="page-header"><h1>Export TODOs</h1></header>
  <p class="notice" role="status">The export could not be created because stored data is unavailable right now.</p>
  <p><a class="button" href="/import">Try again</a></p>
</main>"##
        .to_string();
    super::layout::page("Export unavailable", body, Active::Import, todos_href)
}

/// Render one import run as a list item for `#import-history`.
pub fn render_run(summary: &ImportSummary) -> String {
    let mut files = String::new();
    for file in &summary.files {
        files.push_str(&render_file(file));
    }
    let status = summary.status();
    let label = match status {
        "imported" => "Imported",
        "partial" => "Partially imported",
        _ => "Rejected",
    };

    format!(
        r##"<li class="import-run is-{status}">
  <h3>Import result: <span class="status-badge is-{status}">{label}</span></h3>
  <p class="import-run-summary">{imported} of {total} files imported &middot;
    {days} days &middot; {todos} TODOs &middot; {categories} categories added</p>
  <ul class="import-file-list">{files}</ul>
</li>
<li id="import-empty" hx-swap-oob="delete" hidden></li>"##,
        status = status,
        label = label,
        imported = summary.imported_files(),
        total = summary.files.len(),
        days = summary.days_imported(),
        todos = summary.todos_imported(),
        categories = summary.categories_added(),
        files = files,
    )
}

fn render_file(file: &FileReport) -> String {
    let status = file.status.as_str();
    let label = match file.status {
        FileStatus::Imported => "Imported",
        FileStatus::Rejected => "Rejected",
    };
    let month = file
        .month
        .as_deref()
        .map(escape)
        .unwrap_or_else(|| "&mdash;".to_string());

    let warnings = if file.warnings.is_empty() {
        String::new()
    } else {
        let mut items = String::new();
        for warning in &file.warnings {
            items.push_str(&format!("<li>{}</li>", escape(warning)));
        }
        format!(
            "<div class=\"import-messages\"><p class=\"import-messages-title\">Warnings</p><ul class=\"import-warnings\" role=\"status\">{items}</ul></div>"
        )
    };
    let errors = if file.errors.is_empty() {
        String::new()
    } else {
        let mut items = String::new();
        for error in &file.errors {
            items.push_str(&format!("<li>{}</li>", escape(error)));
        }
        format!(
            "<div class=\"import-messages\"><p class=\"import-messages-title\">Errors</p><ul class=\"import-errors\" role=\"alert\">{items}</ul></div>"
        )
    };

    format!(
        r##"<li class="import-file is-{status}">
  <p class="import-file-name"><span class="status-badge is-{status}">{label}</span>
    <span class="import-file-title">{name}</span></p>
  <dl class="import-file-stats">
    <div><dt>Month</dt><dd>{month}</dd></div>
    <div><dt>Days</dt><dd>{days}</dd></div>
    <div><dt>TODOs</dt><dd>{todos}</dd></div>
    <div><dt>Categories added</dt><dd>{categories}</dd></div>
  </dl>
  {warnings}
  {errors}
</li>"##,
        status = status,
        label = label,
        name = escape(&file.name),
        month = month,
        days = file.days,
        todos = file.todos,
        categories = file.categories_added,
        warnings = warnings,
        errors = errors,
    )
}

/// Render a request-level failure (wrong count, unreadable upload) in the history list.
pub fn render_request_error(message: &str) -> String {
    format!(
        r##"<li class="import-run is-rejected" role="alert">
  <h3>Import result: <span class="status-badge is-rejected">Rejected</span></h3>
  <p class="import-run-summary">{message}</p>
</li>
<li id="import-empty" hx-swap-oob="delete" hidden></li>"##,
        message = escape(message),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::import_service::FileReport;

    fn report(name: &str, status: FileStatus) -> FileReport {
        FileReport {
            name: name.to_string(),
            status,
            month: Some("2025-07".to_string()),
            days: 1,
            todos: 6,
            categories_added: 2,
            warnings: vec!["line 3: weekday 'Lunes' does not match 2025-07-01".to_string()],
            errors: vec![],
        }
    }

    #[test]
    fn renders_the_import_form_and_empty_history() {
        let body = render("", "/").0;
        assert!(body.contains("id=\"import-form\""));
        assert!(body.contains("hx-encoding=\"multipart/form-data\""));
        assert!(body.contains("name=\"files\""));
        assert!(body.contains("No files imported in this view yet."));
        assert!(
            body.contains("href=\"/import\" class=\"nav-link is-active\" aria-current=\"page\"")
        );
    }

    #[test]
    fn renders_the_export_form_as_a_get_to_the_csv_route() {
        let body = render("", "/").0;
        assert!(body.contains("id=\"export-form\""));
        assert!(body.contains("method=\"get\" action=\"/todos/export.csv\""));
        assert!(body.contains("id=\"export-start\" name=\"start\" type=\"date\" required"));
        assert!(body.contains("id=\"export-end\" name=\"end\" type=\"date\""));
        assert!(body.contains("<label for=\"export-start\">Start date</label>"));
        assert!(body.contains("<label for=\"export-end\">End date</label>"));
    }

    #[test]
    fn renders_page_notices_as_status_or_alert() {
        let page = render_with_notice(
            "",
            "/",
            Some(PageNotice {
                message: "Range is <bad>",
                is_error: true,
            }),
        )
        .0;
        assert!(page.contains("class=\"notice is-error\" role=\"alert\""));
        assert!(page.contains("Range is &lt;bad&gt;"));

        let page = render_with_notice(
            "",
            "/",
            Some(PageNotice {
                message: "Nothing here",
                is_error: false,
            }),
        )
        .0;
        assert!(page.contains("class=\"notice\" role=\"status\""));
        assert!(page.contains("Nothing here"));
    }

    #[test]
    fn renders_the_export_unavailable_retry_page() {
        let page = render_unavailable("/?date=2026-12-05").0;
        assert!(page.contains("stored data is unavailable"));
        assert!(page.contains("href=\"/import\">Try again</a>"));
    }

    #[test]
    fn renders_file_reports_with_escape_and_status() {
        let summary = ImportSummary {
            files: vec![report("<unsafe>.md", FileStatus::Imported)],
        };
        let markup = render_run(&summary);
        assert!(markup.contains("&lt;unsafe&gt;.md"));
        assert!(markup.contains("status-badge is-imported"));
        assert!(markup.contains("Import result"));
        assert!(markup.contains("1 of 1 files imported"));
        assert!(markup.contains("hx-swap-oob=\"delete\""));
    }

    #[test]
    fn renders_rejected_files_with_errors() {
        let mut file = report("broken.md", FileStatus::Rejected);
        file.errors = vec!["line 4: duplicate priority 2".to_string()];
        let summary = ImportSummary { files: vec![file] };
        let markup = render_run(&summary);
        assert!(markup.contains("status-badge is-rejected"));
        assert!(markup.contains("Rejected"));
        assert!(markup.contains("line 4: duplicate priority 2"));
    }
}
