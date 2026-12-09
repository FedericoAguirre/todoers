use axum::{
    extract::{RawQuery, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{Local, NaiveDate};

use super::{error_json, json_response, last_day_href};
use crate::data::AppState;
use crate::services::export_service;
use crate::views::export_view;

/// `/export` serves the standalone Export page with the date-range form.
pub async fn page(State(_state): State<AppState>, headers: HeaderMap) -> Response {
    export_view::render(&last_day_href(&headers), None).into_response()
}

/// Web download: `GET /todos/export.csv?start=YYYY-MM-DD&end=YYYY-MM-DD`.
///
/// Serves the CSV as an attachment. Validation problems and an empty range
/// re-render the Export page with a notice instead of downloading a file.
pub async fn download(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let (start, end) = match requested_range(query.as_deref()) {
        Ok(range) => range,
        Err(error) => {
            return page_with_notice(&headers, error.message(), true, StatusCode::BAD_REQUEST);
        }
    };

    match state.todos.list_all().await {
        Err(_) => unavailable(&headers),
        Ok(todos) => match export_service::export_csv(&todos, start, end) {
            Some(csv) => csv_response(csv, start, end),
            None => page_with_notice(
                &headers,
                &empty_range_message(start, end),
                false,
                StatusCode::OK,
            ),
        },
    }
}

/// REST API: `GET /api/todos/export?start=YYYY-MM-DD&end=YYYY-MM-DD`.
///
/// Shares the range validation and the CSV service with the web route, but
/// answers with JSON errors instead of re-rendering the Import page.
pub async fn api(State(state): State<AppState>, RawQuery(query): RawQuery) -> Response {
    let (start, end) = match requested_range(query.as_deref()) {
        Ok(range) => range,
        Err(error) => {
            return json_response(StatusCode::BAD_REQUEST, error_json(error.code()));
        }
    };

    match state.todos.list_all().await {
        Err(_) => json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            error_json("store_unavailable"),
        ),
        Ok(todos) => match export_service::export_csv(&todos, start, end) {
            Some(csv) => csv_response(csv, start, end),
            None => json_response(StatusCode::NOT_FOUND, error_json("no_todos_in_range")),
        },
    }
}

/// Parse the query string and resolve the validated range, defaulting a
/// missing end date to today.
fn requested_range(
    query: Option<&str>,
) -> Result<(NaiveDate, NaiveDate), export_service::ExportError> {
    let params = super::parse_form(query.unwrap_or_default().as_bytes());
    let today = Local::now().date_naive();
    export_service::resolve_range(
        params.get("start").map(String::as_str),
        params.get("end").map(String::as_str),
        today,
    )
}

/// `todos_YYYYMMDD_YYYYMMDD.csv` with both range ends, even for a single day.
fn filename(start: NaiveDate, end: NaiveDate) -> String {
    format!(
        "todos_{}_{}.csv",
        start.format("%Y%m%d"),
        end.format("%Y%m%d")
    )
}

fn csv_response(csv: String, start: NaiveDate, end: NaiveDate) -> Response {
    let mut response = (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/csv; charset=utf-8"),
        )],
        csv,
    )
        .into_response();

    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    if let Ok(value) = HeaderValue::from_str(&format!(
        "attachment; filename=\"{}\"",
        filename(start, end)
    )) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    response
}

fn page_with_notice(
    headers: &HeaderMap,
    message: &str,
    is_error: bool,
    status: StatusCode,
) -> Response {
    let page = export_view::render(
        &last_day_href(headers),
        Some(export_view::PageNotice { message, is_error }),
    );
    (status, page).into_response()
}

fn unavailable(headers: &HeaderMap) -> Response {
    let mut response = export_view::render_unavailable(&last_day_href(headers)).into_response();
    *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
    response
}

fn empty_range_message(start: NaiveDate, end: NaiveDate) -> String {
    format!(
        "No TODOs were recorded between {} and {}, so there is no file to download.",
        start.format("%Y-%m-%d"),
        end.format("%Y-%m-%d")
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use async_trait::async_trait;

    use super::*;
    use crate::data::error::RepositoryError;
    use crate::data::memory_repository::{MemoryCategoryRepository, MemoryTodoRepository};
    use crate::data::traits::TodoRepository;
    use crate::models::todo::Todo;

    fn state(todos: MemoryTodoRepository) -> AppState {
        AppState {
            todos: Arc::new(todos),
            categories: Arc::new(MemoryCategoryRepository::default()),
        }
    }

    async fn save(todos: &MemoryTodoRepository, date: &str, priority: u32, done: bool) {
        todos
            .save(&Todo::new(date, "Task", priority, done, "Work").unwrap())
            .await
            .unwrap();
    }

    async fn body_text(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    fn query(value: &str) -> RawQuery {
        RawQuery(Some(value.to_string()))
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

    #[tokio::test]
    async fn web_download_serves_csv_with_filename_and_content_type() {
        let todos = MemoryTodoRepository::default();
        save(&todos, "2026-12-01", 1, false).await;
        save(&todos, "2026-12-05", 2, true).await;

        let response = download(
            State(state(todos)),
            query("start=2026-12-01&end=2026-12-05"),
            HeaderMap::new(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/csv; charset=utf-8"
        );
        assert_eq!(
            response.headers().get(header::CONTENT_DISPOSITION).unwrap(),
            "attachment; filename=\"todos_20261201_20261205.csv\""
        );
        let body = body_text(response).await;
        assert!(body.starts_with(export_service::HEADER));
        assert!(body.contains("todo:20261201:priority:1"));
        assert!(body.contains("todo:20261205:priority:2"));
    }

    #[tokio::test]
    async fn web_download_uses_today_when_end_is_missing() {
        let todos = MemoryTodoRepository::default();
        let today = Local::now().date_naive();
        let date = today.format("%Y-%m-%d").to_string();
        save(&todos, &date, 1, false).await;

        let response = download(
            State(state(todos)),
            query(&format!("start={date}")),
            HeaderMap::new(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let compact = today.format("%Y%m%d");
        assert_eq!(
            response.headers().get(header::CONTENT_DISPOSITION).unwrap(),
            &format!("attachment; filename=\"todos_{compact}_{compact}.csv\"")
        );
    }

    #[tokio::test]
    async fn web_download_rejects_missing_invalid_and_inverted_ranges() {
        for parameters in [
            "end=2026-12-05",
            "start=nope",
            "start=2026-12-05&end=2026-12-01",
        ] {
            let response = download(
                State(state(MemoryTodoRepository::default())),
                query(parameters),
                HeaderMap::new(),
            )
            .await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{parameters}");
            assert!(
                response
                    .headers()
                    .get(header::CONTENT_DISPOSITION)
                    .is_none()
            );
            let body = body_text(response).await;
            assert!(body.contains("role=\"alert\""), "{parameters}");
        }
    }

    #[tokio::test]
    async fn web_empty_range_shows_the_export_page_with_a_notice() {
        let response = download(
            State(state(MemoryTodoRepository::default())),
            query("start=2026-12-01&end=2026-12-05"),
            HeaderMap::new(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response
                .headers()
                .get(header::CONTENT_DISPOSITION)
                .is_none()
        );
        let body = body_text(response).await;
        assert!(body.contains("No TODOs were recorded between 2026-12-01 and 2026-12-05"));
        assert!(body.contains("id=\"export-form\""));
        assert!(body.contains("href=\"/export\" class=\"nav-link is-active\""));
    }

    #[tokio::test]
    async fn export_page_serves_the_form_and_active_nav() {
        let response = page(
            State(state(MemoryTodoRepository::default())),
            HeaderMap::new(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("id=\"export-form\""));
        assert!(body.contains("method=\"get\" action=\"/todos/export.csv\""));
        assert!(
            body.contains("href=\"/export\" class=\"nav-link is-active\" aria-current=\"page\"")
        );
        assert!(!body.contains("id=\"import-form\""));
    }

    #[tokio::test]
    async fn api_returns_the_same_csv_and_filename() {
        let todos = MemoryTodoRepository::default();
        save(&todos, "2026-12-01", 1, true).await;

        let response = api(
            State(state(todos)),
            query("start=2026-12-01&end=2026-12-01"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/csv; charset=utf-8"
        );
        assert_eq!(
            response.headers().get(header::CONTENT_DISPOSITION).unwrap(),
            "attachment; filename=\"todos_20261201_20261201.csv\""
        );
    }

    #[tokio::test]
    async fn api_returns_404_json_when_the_range_is_empty() {
        let response = api(
            State(state(MemoryTodoRepository::default())),
            query("start=2026-12-01&end=2026-12-05"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let body = body_text(response).await;
        assert_eq!(body, r#"{"error":"no_todos_in_range"}"#);
    }

    #[tokio::test]
    async fn api_returns_400_json_for_invalid_parameters() {
        let response = api(
            State(state(MemoryTodoRepository::default())),
            query("end=2026-12-05"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(body_text(response).await, r#"{"error":"missing_start"}"#);
    }

    #[tokio::test]
    async fn a_store_failure_returns_503_on_both_routes() {
        let web = download(
            State(AppState {
                todos: Arc::new(FailingRepo),
                categories: Arc::new(MemoryCategoryRepository::default()),
            }),
            query("start=2026-12-01&end=2026-12-05"),
            HeaderMap::new(),
        )
        .await;
        assert_eq!(web.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(web.headers().get(header::RETRY_AFTER).unwrap(), "5");
        assert!(body_text(web).await.contains("Try again"));

        let api = api(
            State(AppState {
                todos: Arc::new(FailingRepo),
                categories: Arc::new(MemoryCategoryRepository::default()),
            }),
            query("start=2026-12-01&end=2026-12-05"),
        )
        .await;
        assert_eq!(api.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body_text(api).await, r#"{"error":"store_unavailable"}"#);
    }
}
