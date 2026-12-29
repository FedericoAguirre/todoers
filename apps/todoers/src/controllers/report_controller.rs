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
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::data::cached_todo_repository::CachedTodoRepository;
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

    /// Counts full-history scans beneath the cache (015-06).
    #[derive(Clone, Default)]
    struct CountingTodoRepository {
        inner: MemoryTodoRepository,
        list_all_calls: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl TodoRepository for CountingTodoRepository {
        async fn get(&self, date: &str, priority: u32) -> Option<Todo> {
            self.inner.get(date, priority).await
        }
        async fn list_for_date(&self, date: &str) -> Vec<Todo> {
            self.inner.list_for_date(date).await
        }
        async fn save(&self, todo: &Todo) -> Result<(), String> {
            self.inner.save(todo).await
        }
        async fn save_many(&self, todos: &[Todo]) -> Result<(), String> {
            self.inner.save_many(todos).await
        }
        async fn delete_for_date(&self, date: &str) -> Result<(), String> {
            self.inner.delete_for_date(date).await
        }
        async fn set_done(&self, date: &str, priority: u32, done: bool) -> Result<(), String> {
            self.inner.set_done(date, priority, done).await
        }
        async fn allocate_added_priority(&self, date: &str) -> u32 {
            self.inner.allocate_added_priority(date).await
        }
        async fn has_recorded(&self, date: &str) -> bool {
            self.inner.has_recorded(date).await
        }
        async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError> {
            self.list_all_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.list_all().await
        }
    }

    /// 015-06: the page and its chart share one history scan; a write through
    /// the same state invalidates the cache so the next report is fresh.
    #[tokio::test]
    async fn page_and_chart_share_one_scan_until_a_write() {
        let counting = CountingTodoRepository::default();
        counting
            .inner
            .save(&Todo::new("2026-12-03", "First", 1, false, "Work").unwrap())
            .await
            .unwrap();
        let state = AppState {
            todos: Arc::new(CachedTodoRepository::new(Arc::new(counting.clone()))),
            categories: Arc::new(MemoryCategoryRepository::default()),
        };
        let query = || RawQuery(Some("period=week&date=2026-12-03".to_string()));

        let page = show(State(state.clone()), query(), HeaderMap::new()).await;
        assert_eq!(page.status(), StatusCode::OK);
        assert!(body_text(page).await.contains("<dt>Planned</dt><dd>1</dd>"));

        let chart = trend_svg(State(state.clone()), query()).await;
        assert_eq!(chart.status(), StatusCode::OK);
        assert_eq!(counting.list_all_calls.load(Ordering::SeqCst), 1);

        state
            .todos
            .save(&Todo::new("2026-12-03", "Second", 2, false, "").unwrap())
            .await
            .unwrap();
        let fresh = show(State(state), query(), HeaderMap::new()).await;
        assert_eq!(fresh.status(), StatusCode::OK);
        assert!(
            body_text(fresh)
                .await
                .contains("<dt>Planned</dt><dd>2</dd>")
        );
        assert_eq!(counting.list_all_calls.load(Ordering::SeqCst), 2);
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
