use axum::{
    extract::{Path, RawQuery, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use chrono::NaiveDate;

use crate::data::AppState;
use crate::views::day_view;

pub async fn root() -> Redirect {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    Redirect::temporary(&format!("/day/{today}"))
}

fn valid_date(date: &str) -> bool {
    NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok()
}

/// Day filter: `/day?date=YYYY-MM-DD` navigates to that day's TODOs.
pub async fn filter(RawQuery(query): RawQuery, headers: HeaderMap) -> Response {
    let params = super::parse_form(query.unwrap_or_default().as_bytes());
    let date = params.get("date").map(String::as_str).unwrap_or("");
    if date.is_empty() {
        return root().await.into_response();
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
    let todos = state.todos.list_for_date(&date).await;
    let categories = state.categories.list().await;
    let has_recorded = state.todos.has_recorded(&date).await;
    day_view::render(&date, &todos, &categories, has_recorded, None).into_response()
}

pub async fn add_row(State(state): State<AppState>, Path(date): Path<String>) -> Response {
    if !valid_date(&date) {
        return (StatusCode::BAD_REQUEST, "Invalid date").into_response();
    }
    let priority = state.todos.allocate_added_priority(&date).await;
    let categories = state.categories.list().await;
    day_view::new_row(&date, priority, &categories).into_response()
}
