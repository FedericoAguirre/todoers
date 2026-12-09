use axum::{
    body::Bytes,
    extract::Path,
    http::{StatusCode, header},
    response::{Html, IntoResponse, Response},
};

use super::nav_view::{self, Active};

static CSS: &str = include_str!("../../static/styles.css");
static HTMX: &[u8] = include_bytes!("../../static/htmx.min.js");
static DOM_JS: &str = include_str!("../../static/js/dom.js");
static TODO_JS: &str = include_str!("../../static/js/todo-form.js");
static CATEGORY_JS: &str = include_str!("../../static/js/category-form.js");

/// HTML shell. Exactly one stylesheet and ES modules; no inline scripts.
/// The shared navigation partial is rendered here so it appears on every page.
pub fn page(title: &str, body: String, active: Active, todos_href: &str) -> Html<String> {
    let navigation = nav_view::render(active, todos_href);
    Html(format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{title}</title>
  <link rel="stylesheet" href="/static/styles.css">
  <script src="/static/htmx.min.js"></script>
  <script type="module" src="/static/js/dom.js"></script>
  <script type="module" src="/static/js/todo-form.js"></script>
  <script type="module" src="/static/js/category-form.js"></script>
</head>
<body>
{navigation}
{body}
</body>
</html>"#,
        title = title,
        navigation = navigation,
        body = body,
    ))
}

/// Serve vendored assets embedded in the binary (works offline on the Pi).
///
/// The embedded bytes are served zero-copy and cached immutably for a year
/// (015-03): they change only when a new binary is deployed, and a deploy
/// swaps the assets atomically with the HTML that references them.
pub async fn asset(Path(path): Path<String>) -> Response {
    let (content_type, bytes): (&'static str, &'static [u8]) = match path.as_str() {
        "styles.css" => ("text/css; charset=utf-8", CSS.as_bytes()),
        "htmx.min.js" => ("application/javascript; charset=utf-8", HTMX),
        "js/dom.js" => ("application/javascript; charset=utf-8", DOM_JS.as_bytes()),
        "js/todo-form.js" => ("application/javascript; charset=utf-8", TODO_JS.as_bytes()),
        "js/category-form.js" => (
            "application/javascript; charset=utf-8",
            CATEGORY_JS.as_bytes(),
        ),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        ],
        Bytes::from_static(bytes),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn body_bytes(response: Response) -> Vec<u8> {
        axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec()
    }

    #[tokio::test]
    async fn assets_are_served_zero_copy_with_immutable_caching() {
        let cases: [(&str, &str, &[u8]); 5] = [
            ("styles.css", "text/css; charset=utf-8", CSS.as_bytes()),
            ("htmx.min.js", "application/javascript; charset=utf-8", HTMX),
            (
                "js/dom.js",
                "application/javascript; charset=utf-8",
                DOM_JS.as_bytes(),
            ),
            (
                "js/todo-form.js",
                "application/javascript; charset=utf-8",
                TODO_JS.as_bytes(),
            ),
            (
                "js/category-form.js",
                "application/javascript; charset=utf-8",
                CATEGORY_JS.as_bytes(),
            ),
        ];
        for (path, content_type, expected) in cases {
            let response = asset(Path(path.to_string())).await;
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(
                response.headers().get(header::CACHE_CONTROL).unwrap(),
                "public, max-age=31536000, immutable"
            );
            assert_eq!(
                response.headers().get(header::CONTENT_TYPE).unwrap(),
                content_type
            );
            assert_eq!(body_bytes(response).await, expected);
        }
    }

    #[tokio::test]
    async fn unknown_assets_return_404_without_cache_control() {
        let response = asset(Path("nope.js".to_string())).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert!(response.headers().get(header::CACHE_CONTROL).is_none());
    }
}
