use axum::{
    body::Bytes,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
};
use chrono::NaiveDate;

use super::{parse_form, remember_day};
use crate::data::AppState;
use crate::services::todo_service::{self, CloneError};
use crate::views::nav_view::Active;
use crate::views::{day_view, html, nav_view};

/// The default landing page: the Todos page for today (or a requested day).
pub async fn root(State(state): State<AppState>, RawQuery(query): RawQuery) -> Response {
    let params = super::parse_form(query.unwrap_or_default().as_bytes());
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let date = params
        .get("date")
        .filter(|date| valid_date(date))
        .cloned()
        .unwrap_or(today);
    render_day(&state, &date).await
}

/// Shared day renderer used by both `/` and `/day/{date}`.
async fn render_day(state: &AppState, date: &str) -> Response {
    let todos = state.todos.list_for_date(date).await;
    let categories = state.categories.list().await;
    let has_recorded = todos.iter().any(|todo| todo.has_description());
    let mut response =
        day_view::render(date, &todos, &categories, has_recorded, None).into_response();
    super::remember_day(&mut response, date);
    response
}

fn valid_date(date: &str) -> bool {
    NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok()
}

/// Day filter: `/day?date=YYYY-MM-DD` navigates to that day's TODOs.
pub async fn filter(RawQuery(query): RawQuery, headers: HeaderMap) -> Response {
    let params = super::parse_form(query.unwrap_or_default().as_bytes());
    let date = params.get("date").map(String::as_str).unwrap_or("");
    if date.is_empty() {
        return Redirect::temporary("/").into_response();
    }
    if !valid_date(date) {
        return (StatusCode::BAD_REQUEST, "Invalid date").into_response();
    }
    let target = format!("/day/{date}");
    if headers.contains_key("hx-request") {
        let mut response = StatusCode::OK.into_response();
        let redirect =
            HeaderValue::from_str(&target).unwrap_or_else(|_| HeaderValue::from_static("/"));
        response
            .headers_mut()
            .insert(HeaderName::from_static("hx-redirect"), redirect);
        return response;
    }
    Redirect::temporary(&target).into_response()
}

pub async fn day(State(state): State<AppState>, Path(date): Path<String>) -> Response {
    if !valid_date(&date) {
        return (StatusCode::BAD_REQUEST, "Invalid date").into_response();
    }
    render_day(&state, &date).await
}

pub async fn add_row(State(state): State<AppState>, Path(date): Path<String>) -> Response {
    if !valid_date(&date) {
        return (StatusCode::BAD_REQUEST, "Invalid date").into_response();
    }
    let priority = state.todos.allocate_added_priority(&date).await;
    let categories = state.categories.list().await;
    day_view::new_row(&date, priority, &categories).into_response()
}

/// Clone the source day's TODOs onto a target date and re-render that day.
pub async fn clone_day(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    let form = parse_form(&body);
    let source = form.get("source").map(String::as_str).unwrap_or("");
    let target = form.get("target").map(String::as_str).unwrap_or("");

    match todo_service::clone_day(state.todos.as_ref(), source, target).await {
        Ok(outcome) => {
            if !headers.contains_key("hx-request") {
                let mut response =
                    Redirect::to(&format!("/day/{}", outcome.target)).into_response();
                remember_day(&mut response, &outcome.target);
                return response;
            }
            let todos = state.todos.list_for_date(&outcome.target).await;
            let categories = state.categories.list().await;
            let has_recorded = todos.iter().any(|todo| todo.has_description());
            let weekday = NaiveDate::parse_from_str(&outcome.target, "%Y-%m-%d")
                .map(|date| date.format("%A").to_string())
                .unwrap_or_default();
            let noun = if outcome.cloned == 1 { "TODO" } else { "TODOs" };
            let message = format!(
                "Cloned {} {} from {} to {} ({}).",
                outcome.cloned, noun, source, outcome.target, weekday
            );
            let main = day_view::render_main(
                &outcome.target,
                &todos,
                &categories,
                has_recorded,
                Some(&message),
            );
            let todos_href = format!("/?date={}", outcome.target);
            let navigation = nav_view::render_oob(Active::Todos, &todos_href);
            let mut response = Html(format!("{main}{navigation}")).into_response();
            remember_day(&mut response, &outcome.target);
            response
        }
        Err(CloneError::InvalidDate) => (
            StatusCode::BAD_REQUEST,
            Html(html::escape(
                "Choose valid source and target dates (YYYY-MM-DD).",
            )),
        )
            .into_response(),
        Err(CloneError::NothingToClone) => (
            StatusCode::BAD_REQUEST,
            Html(html::escape("There are no TODOs to clone for this day.")),
        )
            .into_response(),
        Err(CloneError::Storage(error)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Html(html::escape(&error)),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::data::error::RepositoryError;
    use crate::data::memory_repository::{MemoryCategoryRepository, MemoryTodoRepository};
    use crate::data::traits::TodoRepository;
    use crate::models::todo::Todo;

    fn state_with(todos: Arc<MemoryTodoRepository>) -> AppState {
        AppState {
            todos,
            categories: Arc::new(MemoryCategoryRepository::default()),
        }
    }

    /// Counts day reads so tests can prove a render loads the day only once.
    #[derive(Clone, Default)]
    struct CountingTodoRepository {
        inner: MemoryTodoRepository,
        list_calls: Arc<AtomicUsize>,
        has_recorded_calls: Arc<AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl TodoRepository for CountingTodoRepository {
        async fn get(&self, date: &str, priority: u32) -> Option<Todo> {
            self.inner.get(date, priority).await
        }

        async fn list_for_date(&self, date: &str) -> Vec<Todo> {
            self.list_calls.fetch_add(1, Ordering::SeqCst);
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

        async fn allocate_ids(&self, count: usize) -> Result<Vec<u64>, String> {
            self.inner.allocate_ids(count).await
        }

        async fn has_recorded(&self, date: &str) -> bool {
            self.has_recorded_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.has_recorded(date).await
        }

        async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError> {
            self.inner.list_all().await
        }
    }

    fn counting_state(todos: CountingTodoRepository) -> AppState {
        AppState {
            todos: Arc::new(todos),
            categories: Arc::new(MemoryCategoryRepository::default()),
        }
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
    async fn clone_handler_renders_the_target_day_with_a_confirmation() {
        let todos = Arc::new(MemoryTodoRepository::default());
        todos
            .save(&Todo::new("2026-11-26", "Buy supplies", 1, true, "Shopping").unwrap())
            .await
            .unwrap();

        let response = clone_day(
            State(state_with(todos)),
            htmx_headers(),
            Bytes::from_static(b"source=2026-11-26&target=2026-12-01"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(axum::http::header::SET_COOKIE)
                .unwrap(),
            "todoers_day=2026-12-01; Path=/; SameSite=Lax"
        );
        let body = body_text(response).await;
        assert!(body.contains("id=\"day-main\""));
        assert!(body.contains("<time datetime=\"2026-12-01\">2026-12-01</time>"));
        assert!(body.contains("Cloned 1 TODO from 2026-11-26 to 2026-12-01 (Tuesday)."));
        assert!(body.contains("hx-swap-oob=\"outerHTML\""));
        assert!(body.contains("href=\"/?date=2026-12-01\""));
    }

    #[tokio::test]
    async fn clone_handler_rejects_a_day_with_nothing_to_clone() {
        let todos = Arc::new(MemoryTodoRepository::default());
        let response = clone_day(
            State(state_with(todos)),
            htmx_headers(),
            Bytes::from_static(b"source=2026-11-26&target=2026-12-01"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(
            body_text(response)
                .await
                .contains("There are no TODOs to clone for this day.")
        );
    }

    #[tokio::test]
    async fn clone_handler_redirects_to_the_target_without_htmx() {
        let todos = Arc::new(MemoryTodoRepository::default());
        todos
            .save(&Todo::new("2026-11-26", "Buy supplies", 1, false, "").unwrap())
            .await
            .unwrap();

        let response = clone_day(
            State(state_with(todos)),
            HeaderMap::new(),
            Bytes::from_static(b"source=2026-11-26&target=2026-12-01"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            response
                .headers()
                .get(axum::http::header::LOCATION)
                .unwrap(),
            "/day/2026-12-01"
        );
        assert_eq!(
            response
                .headers()
                .get(axum::http::header::SET_COOKIE)
                .unwrap(),
            "todoers_day=2026-12-01; Path=/; SameSite=Lax"
        );
    }

    /// Regression for 014: cloning a PAST day selected in the calendar must copy
    /// that day's TODOs (not today's) and say so in the confirmation.
    #[tokio::test]
    async fn clone_handler_clones_a_past_day_selected_in_the_calendar() {
        let today = chrono::Local::now().date_naive();
        let source = (today - chrono::Duration::days(7))
            .format("%Y-%m-%d")
            .to_string();
        let target = (today + chrono::Duration::days(3))
            .format("%Y-%m-%d")
            .to_string();
        let todos = Arc::new(MemoryTodoRepository::default());
        todos
            .save(&Todo::new(&source, "Past routine", 1, true, "Work").unwrap())
            .await
            .unwrap();

        let body = format!("source={source}&target={target}");
        let response = clone_day(
            State(state_with(todos.clone())),
            htmx_headers(),
            Bytes::from(body),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let text = body_text(response).await;
        assert!(text.contains(&format!("Cloned 1 TODO from {source} to {target}")));
        assert!(text.contains(&format!("<time datetime=\"{target}\">{target}</time>")));

        let copied = todos.list_for_date(&target).await;
        assert_eq!(copied.len(), 1);
        assert_eq!(copied[0].todo, "Past routine");
        assert!(!copied[0].is_done);
        let untouched = todos.list_for_date(&source).await;
        assert_eq!(untouched.len(), 1);
        assert!(untouched[0].is_done);
    }

    /// Regression for 014: a PLANNED future day can be cloned the same way.
    #[tokio::test]
    async fn clone_handler_clones_a_planned_future_day() {
        let today = chrono::Local::now().date_naive();
        let source = (today + chrono::Duration::days(10))
            .format("%Y-%m-%d")
            .to_string();
        let target = (today + chrono::Duration::days(20))
            .format("%Y-%m-%d")
            .to_string();
        let todos = Arc::new(MemoryTodoRepository::default());
        todos
            .save(&Todo::new(&source, "Planned routine", 1, false, "").unwrap())
            .await
            .unwrap();

        let body = format!("source={source}&target={target}");
        let response = clone_day(
            State(state_with(todos.clone())),
            htmx_headers(),
            Bytes::from(body),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let text = body_text(response).await;
        assert!(text.contains(&format!("Cloned 1 TODO from {source} to {target}")));
        let copied = todos.list_for_date(&target).await;
        assert_eq!(copied.len(), 1);
        assert_eq!(copied[0].todo, "Planned routine");
        assert!(!copied[0].is_done);
    }

    /// Regression for 014: the day page wires the clone form's hidden source to
    /// the displayed day, so navigating to a past day clones that day.
    #[tokio::test]
    async fn day_page_clone_form_sources_the_displayed_past_day() {
        let todos = Arc::new(MemoryTodoRepository::default());
        todos
            .save(&Todo::new("2026-11-26", "Buy supplies", 1, false, "").unwrap())
            .await
            .unwrap();

        let response = day(State(state_with(todos)), Path("2026-11-26".to_string())).await;

        assert_eq!(response.status(), StatusCode::OK);
        let text = body_text(response).await;
        assert!(text.contains("name=\"source\" value=\"2026-11-26\""));
        assert!(text.contains("The source is the selected day (2026-11-26)"));
    }

    /// 015-01: a day render must read the day exactly once and derive
    /// `has_recorded` from the loaded TODOs instead of a second repository call.
    #[tokio::test]
    async fn day_render_reads_the_day_exactly_once() {
        let counting = CountingTodoRepository::default();
        counting
            .inner
            .save(&Todo::new("2026-11-26", "Buy supplies", 1, false, "").unwrap())
            .await
            .unwrap();

        let response = day(
            State(counting_state(counting.clone())),
            Path("2026-11-26".to_string()),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(counting.list_calls.load(Ordering::SeqCst), 1);
        assert_eq!(counting.has_recorded_calls.load(Ordering::SeqCst), 0);
    }

    /// 015-01: the clone re-render likewise derives `has_recorded` from the
    /// target day's TODOs it already loaded, with no `has_recorded` call.
    #[tokio::test]
    async fn clone_render_does_not_call_has_recorded() {
        let counting = CountingTodoRepository::default();
        counting
            .inner
            .save(&Todo::new("2026-11-26", "Buy supplies", 1, false, "").unwrap())
            .await
            .unwrap();

        let response = clone_day(
            State(counting_state(counting.clone())),
            htmx_headers(),
            Bytes::from_static(b"source=2026-11-26&target=2026-12-01"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(counting.has_recorded_calls.load(Ordering::SeqCst), 0);
    }

    /// 015-01: a loaded TODO with a description makes the day recorded —
    /// no record notice and an enabled clone control.
    #[tokio::test]
    async fn day_with_a_description_is_recorded() {
        let todos = Arc::new(MemoryTodoRepository::default());
        todos
            .save(&Todo::new("2026-11-26", "Buy supplies", 1, false, "").unwrap())
            .await
            .unwrap();

        let response = day(State(state_with(todos)), Path("2026-11-26".to_string())).await;

        let text = body_text(response).await;
        assert!(!text.contains("Add a description to record at least one TODO"));
        assert!(!text.contains("There are no TODOs to clone for this day."));
        assert!(text.contains("<button type=\"submit\" class=\"button\">Clone day</button>"));
    }

    /// 015-01: an empty day or a day with only blank rows is not recorded —
    /// the record notice shows and the clone control stays disabled.
    #[tokio::test]
    async fn empty_and_blank_only_days_are_not_recorded() {
        let empty = Arc::new(MemoryTodoRepository::default());
        let response = day(State(state_with(empty)), Path("2026-11-26".to_string())).await;
        let text = body_text(response).await;
        assert!(text.contains("Add a description to record at least one TODO"));
        assert!(text.contains("There are no TODOs to clone for this day."));
        assert!(text.contains("disabled>Clone day</button>"));

        let blank = Arc::new(MemoryTodoRepository::default());
        blank
            .save(&Todo::new("2026-11-26", "   ", 1, false, "").unwrap())
            .await
            .unwrap();
        let response = day(State(state_with(blank)), Path("2026-11-26".to_string())).await;
        let text = body_text(response).await;
        assert!(text.contains("Add a description to record at least one TODO"));
        assert!(text.contains("There are no TODOs to clone for this day."));
        assert!(text.contains("disabled>Clone day</button>"));
    }
}
