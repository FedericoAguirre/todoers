use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderValue, StatusCode, header::HeaderName},
    response::{Html, IntoResponse, Response},
};

use super::parse_form;
use crate::data::AppState;
use crate::views::html;

pub async fn add(State(state): State<AppState>, body: Bytes) -> Response {
    let form = parse_form(&body);
    let name = form.get("name").map(String::as_str).unwrap_or("");

    match state.categories.add(name).await {
        Ok(()) => {
            let mut response = Html(
                "<span id=\"status\" hx-swap-oob=\"true\" role=\"status\" aria-live=\"polite\">Category added</span>"
                    .to_string(),
            )
            .into_response();
            response.headers_mut().insert(
                HeaderName::from_static("hx-refresh"),
                HeaderValue::from_static("true"),
            );
            response
        }
        Err(error) if error == "duplicate category" => (
            StatusCode::CONFLICT,
            Html(format!(
                "<p role=\"alert\">{}</p>",
                html::escape("That category already exists")
            )),
        )
            .into_response(),
        Err(_) => (
            StatusCode::BAD_REQUEST,
            Html(format!(
                "<p role=\"alert\">{}</p>",
                html::escape("Enter a non-empty category name")
            )),
        )
            .into_response(),
    }
}
