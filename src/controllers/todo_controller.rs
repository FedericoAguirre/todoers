use axum::{
    body::Bytes,
    extract::Path,
    extract::State,
    http::StatusCode,
    response::{Html, IntoResponse, Response},
};
use chrono::NaiveDate;

use super::{field_for, parse_form};
use crate::data::AppState;
use crate::models::todo::Todo;
use crate::services::todo_service::Progress;
use crate::views::{progress_view, todo_row_view};

async fn base_todo(state: &AppState, date: &str, priority: u32) -> Todo {
    let existing = state.todos.get(date, priority).await;
    let category = existing
        .as_ref()
        .map(|todo| todo.category.clone())
        .unwrap_or_default();
    let description = existing
        .as_ref()
        .map(|todo| todo.todo.clone())
        .unwrap_or_default();
    let done = existing.map(|todo| todo.is_done).unwrap_or(false);
    Todo::new(date, &description, priority, done, &category).unwrap_or_else(|_| {
        Todo::new("1970-01-01", "", priority, false, "").expect("fallback date is valid")
    })
}

fn valid_date(date: &str) -> bool {
    NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok()
}

/// Build the gadget's out-of-band fragment from the day's current TODOs.
async fn progress_fragment(state: &AppState, date: &str) -> String {
    let todos = state.todos.list_for_date(date).await;
    let progress = Progress::from_todos(&todos);
    progress_view::render_oob(date, &progress)
}

pub async fn description(
    State(state): State<AppState>,
    Path((date, priority)): Path<(String, u32)>,
    body: Bytes,
) -> Response {
    if !valid_date(&date) {
        return (StatusCode::BAD_REQUEST, "Invalid date").into_response();
    }
    let form = parse_form(&body);
    let value = field_for(&form, "todo", priority, "todo").unwrap_or("");
    let mut todo = base_todo(&state, &date, priority).await;
    todo.date = date.to_string();
    todo.priority = priority;
    todo.todo = value.to_string();
    if !todo.has_description() && state.todos.get(&date, priority).await.is_none() {
        return todo_row_view::status_fragment("Row left empty").into_response();
    }
    match state.todos.save(&todo).await {
        Ok(()) => {
            let status = todo_row_view::status_fragment("Saved").0;
            let gadget = progress_fragment(&state, &date).await;
            Html(format!("{status}{gadget}")).into_response()
        }
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    }
}

pub async fn category(
    State(state): State<AppState>,
    Path((date, priority)): Path<(String, u32)>,
    body: Bytes,
) -> Response {
    if !valid_date(&date) {
        return (StatusCode::BAD_REQUEST, "Invalid date").into_response();
    }
    let form = parse_form(&body);
    let value = field_for(&form, "category", priority, "category").unwrap_or("");
    if !value.is_empty() && !state.categories.contains(value).await {
        return (StatusCode::BAD_REQUEST, "Unknown category").into_response();
    }
    let mut todo = base_todo(&state, &date, priority).await;
    todo.date = date.to_string();
    todo.priority = priority;
    todo.category = value.to_string();
    match state.todos.save(&todo).await {
        Ok(()) => todo_row_view::status_fragment("Saved").into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    }
}

pub async fn done(
    State(state): State<AppState>,
    Path((date, priority)): Path<(String, u32)>,
    body: Bytes,
) -> Response {
    if !valid_date(&date) {
        return (StatusCode::BAD_REQUEST, "Invalid date").into_response();
    }
    let form = parse_form(&body);
    let raw = field_for(&form, "is_done", priority, "is_done");
    let is_done = matches!(raw, Some("true") | Some("on") | Some("1"));
    if state.todos.get(&date, priority).await.is_none() {
        return todo_row_view::status_fragment("Add a description first").into_response();
    }
    match state.todos.set_done(&date, priority, is_done).await {
        Ok(()) => {
            let checkbox = todo_row_view::checkbox_fragment(&date, priority, is_done).0;
            let gadget = progress_fragment(&state, &date).await;
            Html(format!("{checkbox}{gadget}")).into_response()
        }
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::data::memory_repository::{MemoryCategoryRepository, MemoryTodoRepository};
    use crate::data::traits::TodoRepository;

    fn state_with(todos: Arc<MemoryTodoRepository>) -> AppState {
        AppState {
            todos,
            categories: Arc::new(MemoryCategoryRepository::default()),
        }
    }

    async fn body_text(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[tokio::test]
    async fn done_returns_the_checkbox_and_an_out_of_band_progress_gadget() {
        let todos = Arc::new(MemoryTodoRepository::default());
        todos
            .save(&Todo::new("2026-11-26", "Buy supplies", 1, false, "").unwrap())
            .await
            .unwrap();
        todos
            .save(&Todo::new("2026-11-26", "Clean desk", 2, false, "").unwrap())
            .await
            .unwrap();

        let response = done(
            State(state_with(todos)),
            Path(("2026-11-26".to_string(), 1)),
            Bytes::from_static(b"is_done=on"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("hx-swap-oob=\"true\""));
        assert!(body.contains("id=\"progress-gadget-body\""));
        assert!(body.contains("hx-swap-oob=\"innerHTML\""));
        assert!(body.contains("aria-label=\"50 percent complete\""));
        assert!(body.contains("<dt>Completed</dt>"));
        assert!(body.contains(
            "<dd><span class=\"progress-check\" aria-hidden=\"true\">&#10003;</span>1</dd>"
        ));
    }

    #[tokio::test]
    async fn unchecking_a_todo_returns_zero_progress() {
        let todos = Arc::new(MemoryTodoRepository::default());
        todos
            .save(&Todo::new("2026-11-26", "Buy supplies", 1, true, "").unwrap())
            .await
            .unwrap();

        let response = done(
            State(state_with(todos)),
            Path(("2026-11-26".to_string(), 1)),
            Bytes::from_static(b"is_done=false"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("aria-label=\"0 percent complete\""));
        assert!(body.contains("<dd>1</dd>"));
    }

    #[tokio::test]
    async fn description_returns_the_gadget_out_of_band_when_a_todo_is_added() {
        let todos = Arc::new(MemoryTodoRepository::default());

        let response = description(
            State(state_with(todos)),
            Path(("2026-11-26".to_string(), 1)),
            Bytes::from_static(b"todo=Buy+supplies"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("Saved"));
        assert!(body.contains("hx-swap-oob=\"true\""));
        assert!(body.contains("id=\"progress-gadget-body\""));
        assert!(body.contains("hx-swap-oob=\"innerHTML\""));
        assert!(body.contains("<dt>Total</dt>"));
        assert!(body.contains("<dd>1</dd>"));
    }

    #[tokio::test]
    async fn description_returns_the_gadget_out_of_band_when_a_description_is_cleared() {
        let todos = Arc::new(MemoryTodoRepository::default());
        todos
            .save(&Todo::new("2026-11-26", "Buy supplies", 1, false, "").unwrap())
            .await
            .unwrap();

        let response = description(
            State(state_with(todos)),
            Path(("2026-11-26".to_string(), 1)),
            Bytes::from_static(b"todo="),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("progress-percent is-empty"));
        assert!(body.contains("aria-label=\"0 percent complete\""));
        assert!(body.contains("<dd>0</dd>"));
    }

    #[tokio::test]
    async fn double_toggle_returns_the_latest_counts() {
        // Every response is built from the repository state at handling time,
        // so a rapid double toggle cannot reuse the earlier request's counts.
        let todos = Arc::new(MemoryTodoRepository::default());
        todos
            .save(&Todo::new("2026-11-26", "Buy supplies", 1, false, "").unwrap())
            .await
            .unwrap();
        let state = state_with(todos);

        let first = done(
            State(state.clone()),
            Path(("2026-11-26".to_string(), 1)),
            Bytes::from_static(b"is_done=on"),
        )
        .await;
        assert_eq!(first.status(), StatusCode::OK);
        assert!(
            body_text(first)
                .await
                .contains("aria-label=\"100 percent complete\"")
        );

        let second = done(
            State(state),
            Path(("2026-11-26".to_string(), 1)),
            Bytes::from_static(b"is_done=false"),
        )
        .await;
        assert_eq!(second.status(), StatusCode::OK);
        let body = body_text(second).await;
        assert!(body.contains("aria-label=\"0 percent complete\""));
        assert!(body.contains("<dt>Completed</dt>"));
        assert!(body.contains(
            "<dd><span class=\"progress-check\" aria-hidden=\"true\">&#10003;</span>0</dd>"
        ));
    }
}
