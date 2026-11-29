use axum::{
    body::Bytes,
    extract::Path,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;

use super::{field_for, parse_form};
use crate::data::AppState;
use crate::models::todo::Todo;
use crate::views::todo_row_view;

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
        Ok(()) => todo_row_view::status_fragment("Saved").into_response(),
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
        Ok(()) => todo_row_view::checkbox_fragment(&date, priority, is_done).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    }
}
