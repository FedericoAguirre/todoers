use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
};
use chrono::Local;

use super::parse_form;
use crate::data::AppState;
use crate::views::{category_view, html};

/// `/categories` serves the standalone Categories page.
pub async fn page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let categories = state.categories.list().await;
    let date =
        super::last_day(&headers).unwrap_or_else(|| Local::now().format("%Y-%m-%d").to_string());
    let todos_href = format!("/?date={date}");
    category_view::render(&categories, &todos_href).into_response()
}

/// Add a category and return the refreshed list plus an out-of-band status.
pub async fn add(State(state): State<AppState>, body: Bytes) -> Response {
    let form = parse_form(&body);
    let name = form.get("name").map(String::as_str).unwrap_or("");

    match state.categories.add(name).await {
        Ok(()) => {
            let categories = state.categories.list().await;
            Html(format!(
                "{}{}",
                category_view::list(&categories),
                html::oob_status("Category added")
            ))
            .into_response()
        }
        Err(error) if error == "duplicate category" => (
            StatusCode::CONFLICT,
            Html(html::escape("That category already exists")),
        )
            .into_response(),
        Err(_) => (
            StatusCode::BAD_REQUEST,
            Html(html::escape("Enter a non-empty category name")),
        )
            .into_response(),
    }
}

/// Delete a category and return the refreshed list plus an out-of-band status.
pub async fn remove(State(state): State<AppState>, Path(name): Path<String>) -> Response {
    match state.categories.remove(&name).await {
        Ok(()) => {
            let categories = state.categories.list().await;
            Html(format!(
                "{}{}",
                category_view::list(&categories),
                html::oob_status("Category deleted")
            ))
            .into_response()
        }
        Err(_) => (
            StatusCode::NOT_FOUND,
            Html(html::escape("Category not found")),
        )
            .into_response(),
    }
}
