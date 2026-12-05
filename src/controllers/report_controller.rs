use std::collections::HashMap;

use axum::{
    extract::{RawQuery, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Response},
};
use chrono::NaiveDate;

use crate::data::AppState;
use crate::models::report::{Notice, Period};
use crate::services::report_service;
use crate::views::report_chart_view::{self, Mode};
use crate::views::report_view;

/// `GET /reports`: the full page, or only the `<main id="report-body">`
/// fragment when HTMX asks for it. One whole-history read per request.
pub async fn show(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let params = super::parse_form(query.as_deref().unwrap_or_default().as_bytes());
    let (period, reference, invalid_date) = parse_request(&params);
    let today = today();

    let todos = match state.todos.list_all().await {
        Ok(todos) => todos,
        Err(error) => {
            // The error text is operator-facing and never contains a URL.
            eprintln!("reports: history read failed: {error}");
            return unavailable(&reports_location(query.as_deref()));
        }
    };

    let mut report = report_service::build(period, reference, today, &todos);
    if invalid_date {
        report.notices.insert(0, Notice::InvalidDate);
    }

    if headers.contains_key("hx-request") {
        Html(report_view::render_body(&report)).into_response()
    } else {
        let todos_href = super::last_day(&headers)
            .map(|day| format!("/?date={day}"))
            .unwrap_or_else(|| "/".to_string());
        report_view::render(&report, &todos_href).into_response()
    }
}

/// `GET /reports/trend.svg`: the same report rendered as a standalone SVG
/// attachment. It is an image export only (no data dump, no TODO text).
pub async fn trend_svg(State(state): State<AppState>, RawQuery(query): RawQuery) -> Response {
    let params = super::parse_form(query.as_deref().unwrap_or_default().as_bytes());
    let (period, reference, _) = parse_request(&params);
    let today = today();

    let todos = match state.todos.list_all().await {
        Ok(todos) => todos,
        Err(error) => {
            eprintln!("reports: history read failed: {error}");
            return unavailable(&trend_location(query.as_deref()));
        }
    };

    let report = report_service::build(period, reference, today, &todos);
    let svg = report_chart_view::render(&report, Mode::Download);
    // Built only from the resolved period and ISO dates; no user input.
    let filename = format!(
        "todoers-trend-{}-{}_{}.svg",
        report.period.as_str(),
        report.window.start.format("%Y-%m-%d"),
        report.window.end.format("%Y-%m-%d")
    );
    let disposition = format!("attachment; filename=\"{filename}\"");

    (
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("image/svg+xml; charset=utf-8"),
            ),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::from_str(&disposition).unwrap_or_else(|_| {
                    HeaderValue::from_static("attachment; filename=\"todoers-trend.svg\"")
                }),
            ),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
            (
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("default-src 'none'"),
            ),
        ],
        svg,
    )
        .into_response()
}

/// Shared validation so the page and the download cannot diverge:
/// `period` normalizes to week, a missing `date` is today, an invalid `date`
/// is today plus the `invalid` flag. Other parameters are ignored.
fn parse_request(params: &HashMap<String, String>) -> (Period, NaiveDate, bool) {
    let period = Period::parse(params.get("period").map(String::as_str));
    let today = today();
    match params.get("date").map(String::as_str) {
        None => (period, today, false),
        Some(raw) => match NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
            Ok(date) => (period, date, false),
            Err(_) => (period, today, true),
        },
    }
}

fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

fn reports_location(query: Option<&str>) -> String {
    match query {
        Some(query) if !query.is_empty() => format!("/reports?{query}"),
        _ => "/reports".to_string(),
    }
}

fn trend_location(query: Option<&str>) -> String {
    match query {
        Some(query) if !query.is_empty() => format!("/reports/trend.svg?{query}"),
        _ => "/reports/trend.svg".to_string(),
    }
}

/// The only sanctioned 5xx (§7.4): an accessible page with a retry link,
/// never zeros. Used by both routes.
fn unavailable(location: &str) -> Response {
    let mut response = report_view::render_unavailable(location).into_response();
    *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
    response
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use async_trait::async_trait;
    use chrono::Datelike;

    use super::*;
    use crate::data::memory_repository::{MemoryCategoryRepository, MemoryTodoRepository};
    use crate::data::traits::TodoRepository;
    use crate::models::todo::Todo;

    /// Repository double whose whole-history read always fails.
    struct FailingRepository;

    #[async_trait]
    impl TodoRepository for FailingRepository {
        async fn get(&self, _date: &str, _priority: u32) -> Option<Todo> {
            None
        }
        async fn list_for_date(&self, _date: &str) -> Vec<Todo> {
            Vec::new()
        }
        async fn list_all(&self) -> Result<Vec<Todo>, crate::data::error::RepositoryError> {
            Err(crate::data::error::RepositoryError::Backend(
                "connection refused".to_string(),
            ))
        }
        async fn save(&self, _todo: &Todo) -> Result<(), String> {
            Ok(())
        }
        async fn set_done(&self, _date: &str, _priority: u32, _done: bool) -> Result<(), String> {
            Ok(())
        }
        async fn allocate_added_priority(&self, _date: &str) -> u32 {
            7
        }
        async fn has_recorded(&self, _date: &str) -> bool {
            false
        }
    }

    fn state_with(todos: Arc<dyn TodoRepository>) -> AppState {
        AppState {
            todos,
            categories: Arc::new(MemoryCategoryRepository::default()),
        }
    }

    async fn seeded_state() -> AppState {
        let repository = Arc::new(MemoryTodoRepository::default());
        for (date, done) in [
            ("2026-11-30", true),
            ("2026-12-01", false),
            ("2026-12-02", true),
        ] {
            repository
                .save(&Todo::new(date, "Task", 1, done, "Work").unwrap())
                .await
                .unwrap();
        }
        state_with(repository)
    }

    async fn body_text(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    fn htmx_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("hx-request", HeaderValue::from_static("true"));
        headers
    }

    #[tokio::test]
    async fn default_request_renders_the_current_week() {
        let response = show(
            State(seeded_state().await),
            RawQuery(None),
            HeaderMap::new(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("<html"));
        assert!(body.contains("id=\"report-body\""));
        assert!(body.contains("<option value=\"week\" selected>Week</option>"));
        assert!(body.contains("Completion rate"));
        assert!(
            body.contains("href=\"/reports\" class=\"nav-link is-active\" aria-current=\"page\"")
        );
    }

    #[tokio::test]
    async fn month_period_with_a_date_resolves_that_month() {
        let response = show(
            State(seeded_state().await),
            RawQuery(Some("period=month&date=2026-11-15".to_string())),
            HeaderMap::new(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("<option value=\"month\" selected>Month</option>"));
        assert!(body.contains("Month report: 1 Nov 2026 to 30 Nov 2026"));
        assert!(body.contains("name=\"date\" value=\"2026-11-15\""));
    }

    #[tokio::test]
    async fn unknown_period_and_custom_range_normalize_to_week_without_error() {
        let response = show(
            State(seeded_state().await),
            RawQuery(Some(
                "period=day&start=2026-01-01&end=2026-12-31".to_string(),
            )),
            HeaderMap::new(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("<option value=\"week\" selected>Week</option>"));
        assert!(!body.contains("period=day"));
    }

    #[tokio::test]
    async fn invalid_date_falls_back_to_today_with_a_notice() {
        let response = show(
            State(seeded_state().await),
            RawQuery(Some("date=not-a-date".to_string())),
            HeaderMap::new(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("That date is not valid; showing today instead."));
        let today = chrono::Local::now()
            .date_naive()
            .format("%Y-%m-%d")
            .to_string();
        assert!(body.contains(&format!("name=\"date\" value=\"{today}\"")));
    }

    #[tokio::test]
    async fn htmx_requests_receive_only_the_report_body_fragment() {
        let response = show(State(seeded_state().await), RawQuery(None), htmx_headers()).await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.starts_with("<main id=\"report-body\""));
        assert!(body.trim_end().ends_with("</main>"));
        assert!(!body.contains("<html"));
        assert!(body.contains("class=\"report-form\""));
    }

    #[tokio::test]
    async fn a_failing_repository_returns_the_503_retry_page() {
        let response = show(
            State(state_with(Arc::new(FailingRepository))),
            RawQuery(Some("period=month".to_string())),
            HeaderMap::new(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers().get(header::RETRY_AFTER).unwrap(), "5");
        let body = body_text(response).await;
        assert!(body.contains("Try again"));
        assert!(body.contains("href=\"/reports?period=month\""));
        assert!(!body.contains("Completion rate"));
    }

    #[tokio::test]
    async fn trend_svg_serves_a_standalone_attachment() {
        let response = trend_svg(
            State(seeded_state().await),
            RawQuery(Some("period=quarter&date=2026-11-15".to_string())),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers();
        assert_eq!(
            headers.get(header::CONTENT_TYPE).unwrap(),
            "image/svg+xml; charset=utf-8"
        );
        assert_eq!(
            headers.get(header::CONTENT_DISPOSITION).unwrap(),
            "attachment; filename=\"todoers-trend-quarter-2026-10-01_2026-12-31.svg\""
        );
        assert_eq!(headers.get(header::CACHE_CONTROL).unwrap(), "no-store");
        assert_eq!(
            headers.get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
            "nosniff"
        );
        assert_eq!(
            headers.get(header::CONTENT_SECURITY_POLICY).unwrap(),
            "default-src 'none'"
        );

        let body = body_text(response).await;
        assert!(body.starts_with("<svg"));
        assert!(body.contains("<title id=\"trend-title\">"));
        assert!(body.contains("<desc id=\"trend-desc\">"));
        assert!(body.contains("Quarter · 2026-10-01–2026-12-31"));
        assert!(!body.contains("Task"));
    }

    #[tokio::test]
    async fn trend_svg_filenames_follow_the_resolved_window() {
        for (period, start, end) in [
            ("week", "2026-11-09", "2026-11-15"),
            ("month", "2026-11-01", "2026-11-30"),
            ("quarter", "2026-10-01", "2026-12-31"),
            ("year", "2026-01-01", "2026-12-31"),
        ] {
            let response = trend_svg(
                State(seeded_state().await),
                RawQuery(Some(format!("period={period}&date=2026-11-15"))),
            )
            .await;
            let expected =
                format!("attachment; filename=\"todoers-trend-{period}-{start}_{end}.svg\"");
            assert_eq!(
                response
                    .headers()
                    .get(header::CONTENT_DISPOSITION)
                    .unwrap()
                    .to_str()
                    .unwrap(),
                expected
            );
        }
    }

    #[tokio::test]
    async fn trend_svg_with_an_invalid_date_behaves_like_the_page() {
        let response = trend_svg(
            State(seeded_state().await),
            RawQuery(Some("date=not-a-date".to_string())),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let today = chrono::Local::now().date_naive();
        let monday = today - chrono::Duration::days(today.weekday().num_days_from_monday() as i64);
        let sunday = monday + chrono::Duration::days(6);
        let expected = format!(
            "attachment; filename=\"todoers-trend-week-{}_{}.svg\"",
            monday.format("%Y-%m-%d"),
            sunday.format("%Y-%m-%d")
        );
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_DISPOSITION)
                .unwrap()
                .to_str()
                .unwrap(),
            expected
        );
    }

    #[tokio::test]
    async fn trend_svg_returns_the_503_page_when_the_store_fails() {
        let response = trend_svg(
            State(state_with(Arc::new(FailingRepository))),
            RawQuery(Some("period=week".to_string())),
        )
        .await;

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers().get(header::RETRY_AFTER).unwrap(), "5");
        let body = body_text(response).await;
        assert!(body.contains("Try again"));
        assert!(body.contains("href=\"/reports/trend.svg?period=week\""));
        assert!(!body.starts_with("<svg"));
    }
}
