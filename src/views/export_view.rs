use axum::response::Html;

use super::html::escape;
use super::nav_view::Active;

/// Visible feedback rendered above the form (validation error or empty range).
pub struct PageNotice<'a> {
    pub message: &'a str,
    pub is_error: bool,
}

/// Render the complete Export page, optionally with a notice (validation error
/// or an empty range). The form is a plain GET to the CSV download route.
pub fn render(todos_href: &str, notice: Option<PageNotice<'_>>) -> Html<String> {
    let body = format!(
        r##"<main class="page">
  <header class="page-header">
    <h1>Export TODOs</h1>
    <p class="selected-day">Download the TODOs of a date range as a CSV file to keep a copy outside the app or open it in a spreadsheet.</p>
  </header>
  {notice}
  <section class="import-section" aria-labelledby="export-form-heading">
    <h2 id="export-form-heading">Choose a date range</h2>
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
  <div id="status" role="status" aria-live="polite" class="sr-only"></div>
</main>"##,
        notice = render_notice(notice),
    );

    super::layout::page("Export", body, Active::Export, todos_href)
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
  <p><a class="button" href="/export">Try again</a></p>
</main>"##
        .to_string();
    super::layout::page("Export unavailable", body, Active::Export, todos_href)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_the_export_form_as_a_get_to_the_csv_route() {
        let body = render("/", None).0;
        assert!(body.contains("id=\"export-form\""));
        assert!(body.contains("method=\"get\" action=\"/todos/export.csv\""));
        assert!(body.contains("id=\"export-start\" name=\"start\" type=\"date\" required"));
        assert!(body.contains("id=\"export-end\" name=\"end\" type=\"date\""));
        assert!(body.contains("<label for=\"export-start\">Start date</label>"));
        assert!(body.contains("<label for=\"export-end\">End date</label>"));
        assert!(body.contains("Download CSV"));
    }

    #[test]
    fn highlights_the_export_nav_entry() {
        let body = render("/", None).0;
        assert!(
            body.contains("href=\"/export\" class=\"nav-link is-active\" aria-current=\"page\"")
        );
        assert!(body.contains(">Export</a>"));
    }

    #[test]
    fn renders_page_notices_as_status_or_alert() {
        let page = render(
            "/",
            Some(PageNotice {
                message: "Range is <bad>",
                is_error: true,
            }),
        )
        .0;
        assert!(page.contains("class=\"notice is-error\" role=\"alert\""));
        assert!(page.contains("Range is &lt;bad&gt;"));

        let page = render(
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
        assert!(page.contains("href=\"/export\">Try again</a>"));
    }
}
