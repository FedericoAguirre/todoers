use axum::{
    extract::Path,
    http::{StatusCode, header},
    response::{Html, IntoResponse, Response},
};

static CSS: &str = include_str!("../../static/styles.css");
static HTMX: &[u8] = include_bytes!("../../static/htmx.min.js");
static DOM_JS: &str = include_str!("../../static/js/dom.js");
static TODO_JS: &str = include_str!("../../static/js/todo-form.js");
static CATEGORY_JS: &str = include_str!("../../static/js/category-picker.js");

/// HTML shell. Exactly one stylesheet and ES modules; no inline scripts.
pub fn page(title: &str, body: String) -> Html<String> {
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
  <script type="module" src="/static/js/category-picker.js"></script>
</head>
<body>
{body}
</body>
</html>"#,
        title = title,
        body = body,
    ))
}

/// Serve vendored assets embedded in the binary (works offline on the Pi).
pub async fn asset(Path(path): Path<String>) -> Response {
    let (content_type, bytes): (&'static str, Vec<u8>) = match path.as_str() {
        "styles.css" => ("text/css; charset=utf-8", CSS.as_bytes().to_vec()),
        "htmx.min.js" => ("application/javascript; charset=utf-8", HTMX.to_vec()),
        "js/dom.js" => (
            "application/javascript; charset=utf-8",
            DOM_JS.as_bytes().to_vec(),
        ),
        "js/todo-form.js" => (
            "application/javascript; charset=utf-8",
            TODO_JS.as_bytes().to_vec(),
        ),
        "js/category-picker.js" => (
            "application/javascript; charset=utf-8",
            CATEGORY_JS.as_bytes().to_vec(),
        ),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    ([(header::CONTENT_TYPE, content_type)], bytes).into_response()
}
