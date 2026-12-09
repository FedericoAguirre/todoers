use axum::{
    extract::{RawQuery, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;

use crate::data::AppState;
use crate::models::report::{Notice, Period};
use crate::services::report_service;
use crate::views::{report_chart_view, report_view};

pub async fn show(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let (period, reference, invalid_date, current_location) = parse_request(query.as_deref());
    let today = chrono::Local::now().date_naive();

    match state.todos.list_all().await {
        Err(_) => unavailable(&current_location),
        Ok(todos) => {
            let mut report = report_service::build(period, reference, today, &todos);
            if invalid_date {
                report.notices.insert(0, Notice::InvalidDate);
            }
            let todos_href = super::last_day(&headers)
                .map(|d| format!("/?date={d}"))
                .unwrap_or_else(|| "/".to_string());
            if headers.contains_key("hx-request") {
                report_view::render_body(&report).into_response()
            } else {
                report_view::render(&report, &todos_href).into_response()
            }
        }
    }
}

pub async fn trend_svg(State(state): State<AppState>, RawQuery(query): RawQuery) -> Response {
    let (period, reference, _invalid_date, current_location) = parse_request(query.as_deref());
    let today = chrono::Local::now().date_naive();
    match state.todos.list_all().await {
        Err(_) => unavailable(&current_location),
        Ok(todos) => {
            let report = report_service::build(period, reference, today, &todos);
            let svg = report_chart_view::render(&report, report_chart_view::Mode::Download);
            let filename = format!(
                "todoers-trend-{}-{}_{}.svg",
                period.as_str(),
                report.window.start.format("%Y-%m-%d"),
                report.window.end.format("%Y-%m-%d")
            );
            let mut response = (
                StatusCode::OK,
                [(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("image/svg+xml; charset=utf-8"),
                )],
                svg,
            )
                .into_response();
            let headers = response.headers_mut();
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            headers.insert(
                header::HeaderName::from_static("x-content-type-options"),
                HeaderValue::from_static("nosniff"),
            );
            headers.insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("default-src 'none'"),
            );
            if let Ok(value) =
                HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
            {
                headers.insert(header::CONTENT_DISPOSITION, value);
            }
            response
        }
    }
}

fn parse_request(query: Option<&str>) -> (Period, NaiveDate, bool, String) {
    let params = super::parse_form(query.unwrap_or_default().as_bytes());
    let period = Period::parse(params.get("period").map(String::as_str));
    let today = chrono::Local::now().date_naive();
    let (reference, invalid_date) = match params.get("date") {
        None => (today, false),
        Some(value) => match NaiveDate::parse_from_str(value, "%Y-%m-%d") {
            Ok(date) => (date, false),
            Err(_) => (today, true),
        },
    };
    let current_location = format!(
        "/reports?period={}&date={}",
        period.as_str(),
        reference.format("%Y-%m-%d")
    );
    (period, reference, invalid_date, current_location)
}

fn unavailable(current_location: &str) -> Response {
    let mut response = report_view::render_unavailable(current_location).into_response();
    *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
    response
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::data::error::RepositoryError;
    use crate::data::memory_repository::{MemoryCategoryRepository, MemoryTodoRepository};
    use crate::data::traits::TodoRepository;
    use crate::models::todo::Todo;
    use async_trait::async_trait;

    fn state_with(todos: Arc<MemoryTodoRepository>) -> AppState {
        AppState {
            todos,
            categories: Arc::new(MemoryCategoryRepository::default()),
        }
    }

    struct FailingRepo;
    #[async_trait]
    impl TodoRepository for FailingRepo {
        async fn get(&self, _date: &str, _priority: u32) -> Option<Todo> {
            None
        }
        async fn list_for_date(&self, _date: &str) -> Vec<Todo> {
            vec![]
        }
        async fn save(&self, _todo: &Todo) -> Result<(), String> {
            Ok(())
        }
        async fn save_many(&self, _todos: &[Todo]) -> Result<(), String> {
            Ok(())
        }
        async fn delete_for_date(&self, _date: &str) -> Result<(), String> {
            Ok(())
        }
        async fn set_done(&self, _date: &str, _priority: u32, _done: bool) -> Result<(), String> {
            Ok(())
        }
        async fn allocate_added_priority(&self, _date: &str) -> u32 {
            1
        }
        async fn has_recorded(&self, _date: &str) -> bool {
            false
        }
        async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError> {
            Err(RepositoryError::Backend("boom".to_string()))
        }
    }

    async fn body_text(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[tokio::test]
    async fn show_returns_page() {
        let todos = Arc::new(MemoryTodoRepository::default());
        todos
            .save(&Todo::new("2026-12-03", "x", 1, true, "Work").unwrap())
            .await
            .unwrap();
        let response = show(
            State(state_with(todos)),
            RawQuery(Some("period=week&date=2026-12-03".to_string())),
            HeaderMap::new(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("Reports"));
        assert!(body.contains("report-body"));
    }

    #[tokio::test]
    async fn invalid_date_falls_back_with_notice() {
        let todos = Arc::new(MemoryTodoRepository::default());
        let response = show(
            State(state_with(todos)),
            RawQuery(Some("period=week&date=nope".to_string())),
            HeaderMap::new(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("That date is not valid"));
    }

    #[tokio::test]
    async fn store_failure_returns_503() {
        let state = AppState {
            todos: Arc::new(FailingRepo),
            categories: Arc::new(MemoryCategoryRepository::default()),
        };
        let response = show(
            State(state),
            RawQuery(Some("period=week&date=2026-12-03".to_string())),
            HeaderMap::new(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers().get(header::RETRY_AFTER).unwrap(), "5");
        let body = body_text(response).await;
        assert!(body.contains("Try again"));
    }

    #[tokio::test]
    async fn no_query_defaults_to_current_week_and_today() {
        let todos = Arc::new(MemoryTodoRepository::default());
        let response = show(State(state_with(todos)), RawQuery(None), HeaderMap::new()).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        let today = chrono::Local::now()
            .date_naive()
            .format("%Y-%m-%d")
            .to_string();
        assert!(body.contains("<option value=\"week\" selected>Week</option>"));
        assert!(body.contains(&format!(
            "<input type=\"date\" id=\"report-date\" name=\"date\" value=\"{today}\""
        )));
    }

    #[tokio::test]
    async fn past_date_resolves_older_week_in_htmx_fragment() {
        let todos = Arc::new(MemoryTodoRepository::default());
        todos
            .save(&Todo::new("2026-11-18", "older", 1, true, "Work").unwrap())
            .await
            .unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("hx-request", HeaderValue::from_static("true"));
        let response = show(
            State(state_with(todos)),
            RawQuery(Some("period=week&date=2026-11-18".to_string())),
            headers,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.starts_with("<main id=\"report-body\""));
        assert!(!body.contains("main-nav"));
        assert!(body.contains("<time datetime=\"2026-11-16\">2026-11-16</time>"));
        assert!(body.contains("<time datetime=\"2026-11-22\">2026-11-22</time>"));
        assert!(body.contains("name=\"date\" value=\"2026-11-18\""));
        assert!(body.contains("<dd>100%</dd>"));
    }

    #[tokio::test]
    async fn past_month_date_resolves_that_month() {
        let todos = Arc::new(MemoryTodoRepository::default());
        let response = show(
            State(state_with(todos)),
            RawQuery(Some("period=month&date=2026-11-15".to_string())),
            HeaderMap::new(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("<option value=\"month\" selected>Month</option>"));
        assert!(body.contains("<time datetime=\"2026-11-01\">2026-11-01</time>"));
        assert!(body.contains("<time datetime=\"2026-11-30\">2026-11-30</time>"));
        assert!(body.contains("name=\"date\" value=\"2026-11-15\""));
    }

    #[tokio::test]
    async fn trend_svg_honors_the_selected_date() {
        let todos = Arc::new(MemoryTodoRepository::default());
        let response = trend_svg(
            State(state_with(todos)),
            RawQuery(Some("period=month&date=2026-11-15".to_string())),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response
                .headers()
                .get(header::CONTENT_DISPOSITION)
                .unwrap()
                .to_str()
                .unwrap()
                .contains("todoers-trend-month-2026-11-01_2026-11-30.svg")
        );
    }

    #[tokio::test]
    async fn trend_svg_returns_attachment() {
        let todos = Arc::new(MemoryTodoRepository::default());
        let response = trend_svg(
            State(state_with(todos)),
            RawQuery(Some("period=week&date=2026-12-03".to_string())),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "image/svg+xml; charset=utf-8"
        );
        assert!(
            response
                .headers()
                .get(header::CONTENT_DISPOSITION)
                .unwrap()
                .to_str()
                .unwrap()
                .contains("todoers-trend-week-")
        );
        let body = body_text(response).await;
        assert!(body.contains("<svg"));
        assert!(body.contains("<title"));
    }
}
