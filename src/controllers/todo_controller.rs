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

/// Find the row in the already-loaded day list, or build a blank fallback.
/// Keeps the `1970-01-01` fallback behaviour for an invalid date.
fn row_from(todos: &[Todo], date: &str, priority: u32) -> Todo {
    let existing = todos.iter().find(|todo| todo.priority == priority);
    let category = existing
        .map(|todo| todo.category.clone())
        .unwrap_or_default();
    let description = existing.map(|todo| todo.todo.clone()).unwrap_or_default();
    let done = existing.map(|todo| todo.is_done).unwrap_or(false);
    Todo::new(date, &description, priority, done, &category).unwrap_or_else(|_| {
        Todo::new("1970-01-01", "", priority, false, "").expect("fallback date is valid")
    })
}

fn valid_date(date: &str) -> bool {
    NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok()
}

/// Build the gadget's out-of-band fragment from the day's TODOs with the
/// request's mutation already applied (015-02: no second read of the day).
fn progress_fragment(date: &str, todos: &[Todo]) -> String {
    let progress = Progress::from_todos(todos);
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
    let mut todos = state.todos.list_for_date(&date).await;
    let index = todos.iter().position(|todo| todo.priority == priority);
    let mut todo = row_from(&todos, &date, priority);
    todo.date = date.to_string();
    todo.priority = priority;
    todo.todo = value.to_string();
    if !todo.has_description() && index.is_none() {
        return todo_row_view::status_fragment("Row left empty").into_response();
    }
    match state.todos.save(&todo).await {
        Ok(()) => {
            match index {
                Some(position) => todos[position] = todo,
                None => todos.push(todo),
            }
            let status = todo_row_view::status_fragment("Saved").0;
            let gadget = progress_fragment(&date, &todos);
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
    let todos = state.todos.list_for_date(&date).await;
    let mut todo = row_from(&todos, &date, priority);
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
    let mut todos = state.todos.list_for_date(&date).await;
    let Some(index) = todos.iter().position(|todo| todo.priority == priority) else {
        return todo_row_view::status_fragment("Add a description first").into_response();
    };
    match state.todos.set_done(&date, priority, is_done).await {
        Ok(()) => {
            todos[index].is_done = is_done;
            let checkbox = todo_row_view::checkbox_fragment(&date, priority, is_done).0;
            let gadget = progress_fragment(&date, &todos);
            Html(format!("{checkbox}{gadget}")).into_response()
        }
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::data::error::RepositoryError;
    use crate::data::memory_repository::{MemoryCategoryRepository, MemoryTodoRepository};
    use crate::data::traits::{CategoryRepository, TodoRepository};

    fn state_with(todos: Arc<MemoryTodoRepository>) -> AppState {
        AppState {
            todos,
            categories: Arc::new(MemoryCategoryRepository::default()),
        }
    }

    /// Counts repository calls so tests can prove an edit reads the day once
    /// and writes once, with no extra `get` round trips (015-02).
    #[derive(Clone, Default)]
    struct CountingTodoRepository {
        inner: MemoryTodoRepository,
        list_calls: Arc<AtomicUsize>,
        get_calls: Arc<AtomicUsize>,
        save_calls: Arc<AtomicUsize>,
        set_done_calls: Arc<AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl TodoRepository for CountingTodoRepository {
        async fn get(&self, date: &str, priority: u32) -> Option<Todo> {
            self.get_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.get(date, priority).await
        }

        async fn list_for_date(&self, date: &str) -> Vec<Todo> {
            self.list_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.list_for_date(date).await
        }

        async fn save(&self, todo: &Todo) -> Result<(), String> {
            self.save_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.save(todo).await
        }

        async fn save_many(&self, todos: &[Todo]) -> Result<(), String> {
            self.inner.save_many(todos).await
        }

        async fn delete_for_date(&self, date: &str) -> Result<(), String> {
            self.inner.delete_for_date(date).await
        }

        async fn set_done(&self, date: &str, priority: u32, done: bool) -> Result<(), String> {
            self.set_done_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.set_done(date, priority, done).await
        }

        async fn allocate_added_priority(&self, date: &str) -> u32 {
            self.inner.allocate_added_priority(date).await
        }

        async fn has_recorded(&self, date: &str) -> bool {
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

    /// 015-02: a description edit reads the day once, writes once, and never
    /// issues a `get`; the gadget comes from the mutated in-memory list.
    #[tokio::test]
    async fn description_edit_reads_the_day_once_and_writes_once() {
        let counting = CountingTodoRepository::default();
        counting
            .inner
            .save(&Todo::new("2026-11-26", "Buy supplies", 1, false, "").unwrap())
            .await
            .unwrap();

        let response = description(
            State(counting_state(counting.clone())),
            Path(("2026-11-26".to_string(), 1)),
            Bytes::from_static(b"todo=Buy+supplies+and+food"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("Saved"));
        assert!(body.contains("id=\"progress-gadget-body\""));
        assert_eq!(counting.list_calls.load(Ordering::SeqCst), 1);
        assert_eq!(counting.save_calls.load(Ordering::SeqCst), 1);
        assert_eq!(counting.get_calls.load(Ordering::SeqCst), 0);
    }

    /// 015-02: a done toggle reads the day once and issues one `set_done`,
    /// with no existence `get` and no second day read for the gadget.
    #[tokio::test]
    async fn done_toggle_reads_the_day_once_and_writes_once() {
        let counting = CountingTodoRepository::default();
        counting
            .inner
            .save(&Todo::new("2026-11-26", "Buy supplies", 1, false, "").unwrap())
            .await
            .unwrap();

        let response = done(
            State(counting_state(counting.clone())),
            Path(("2026-11-26".to_string(), 1)),
            Bytes::from_static(b"is_done=on"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("aria-label=\"100 percent complete\""));
        assert_eq!(counting.list_calls.load(Ordering::SeqCst), 1);
        assert_eq!(counting.set_done_calls.load(Ordering::SeqCst), 1);
        assert_eq!(counting.save_calls.load(Ordering::SeqCst), 0);
        assert_eq!(counting.get_calls.load(Ordering::SeqCst), 0);
    }

    /// 015-02: a category edit reads the day once and writes once, keeping
    /// the unknown-category validation ahead of the read.
    #[tokio::test]
    async fn category_edit_reads_the_day_once_and_writes_once() {
        let counting = CountingTodoRepository::default();
        counting
            .inner
            .save(&Todo::new("2026-11-26", "Buy supplies", 1, false, "").unwrap())
            .await
            .unwrap();
        let categories = Arc::new(MemoryCategoryRepository::default());
        categories.add("Work").await.unwrap();
        let state = AppState {
            todos: Arc::new(counting.clone()),
            categories,
        };

        let response = category(
            State(state),
            Path(("2026-11-26".to_string(), 1)),
            Bytes::from_static(b"category=Work"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert!(body_text(response).await.contains("Saved"));
        assert_eq!(counting.list_calls.load(Ordering::SeqCst), 1);
        assert_eq!(counting.save_calls.load(Ordering::SeqCst), 1);
        assert_eq!(counting.get_calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            counting.inner.get("2026-11-26", 1).await.unwrap().category,
            "Work"
        );
    }

    /// 015-02: "Row left empty" is decided from the loaded day list — an
    /// absent row is not saved and no existence `get` is issued.
    #[tokio::test]
    async fn row_left_empty_uses_the_loaded_day_list() {
        let counting = CountingTodoRepository::default();

        let response = description(
            State(counting_state(counting.clone())),
            Path(("2026-11-26".to_string(), 1)),
            Bytes::from_static(b"todo="),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert!(body_text(response).await.contains("Row left empty"));
        assert_eq!(counting.list_calls.load(Ordering::SeqCst), 1);
        assert_eq!(counting.save_calls.load(Ordering::SeqCst), 0);
        assert_eq!(counting.get_calls.load(Ordering::SeqCst), 0);
    }

    /// 015-02: "Add a description first" is decided from the loaded day list —
    /// an absent row is not toggled and no existence `get` is issued.
    #[tokio::test]
    async fn add_a_description_first_uses_the_loaded_day_list() {
        let counting = CountingTodoRepository::default();

        let response = done(
            State(counting_state(counting.clone())),
            Path(("2026-11-26".to_string(), 1)),
            Bytes::from_static(b"is_done=on"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            body_text(response)
                .await
                .contains("Add a description first")
        );
        assert_eq!(counting.list_calls.load(Ordering::SeqCst), 1);
        assert_eq!(counting.set_done_calls.load(Ordering::SeqCst), 0);
        assert_eq!(counting.get_calls.load(Ordering::SeqCst), 0);
    }

    /// 015-02: existence means presence in the day list, not a description —
    /// a stored blank row can still be toggled, as before.
    #[tokio::test]
    async fn blank_existing_row_can_still_be_toggled() {
        let counting = CountingTodoRepository::default();
        counting
            .inner
            .save(&Todo::new("2026-11-26", "", 1, false, "").unwrap())
            .await
            .unwrap();

        let response = done(
            State(counting_state(counting.clone())),
            Path(("2026-11-26".to_string(), 1)),
            Bytes::from_static(b"is_done=on"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("id=\"progress-gadget-body\""));
        assert!(body.contains("aria-label=\"0 percent complete\""));
        assert_eq!(counting.set_done_calls.load(Ordering::SeqCst), 1);
        assert_eq!(counting.get_calls.load(Ordering::SeqCst), 0);
    }
}
