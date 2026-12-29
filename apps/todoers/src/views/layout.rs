use axum::{
    body::Bytes,
    extract::Path,
    http::{StatusCode, header},
    response::{Html, IntoResponse, Response},
};

use super::nav_view::{self, Active};

const CSS: &str = include_str!("../../../../static/styles.css");
const FAVICON: &str = include_str!("../../../../static/favicon.svg");
const HTMX: &[u8] = include_bytes!("../../../../static/htmx.min.js");
const DOM_JS: &str = include_str!("../../../../static/js/dom.js");
const TODO_JS: &str = include_str!("../../../../static/js/todo-form.js");
const CATEGORY_JS: &str = include_str!("../../../../static/js/category-form.js");

/// FNV-1a over the embedded bytes, evaluated at compile time. The result is a
/// stable fingerprint for an asset URL: when the file changes, the URL changes.
const fn fingerprint(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut index = 0;
    while index < bytes.len() {
        hash ^= bytes[index] as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        index += 1;
    }
    hash
}

const CSS_VERSION: u64 = fingerprint(CSS.as_bytes());
const FAVICON_VERSION: u64 = fingerprint(FAVICON.as_bytes());
const HTMX_VERSION: u64 = fingerprint(HTMX);
const DOM_JS_VERSION: u64 = fingerprint(DOM_JS.as_bytes());
const TODO_JS_VERSION: u64 = fingerprint(TODO_JS.as_bytes());
const CATEGORY_JS_VERSION: u64 = fingerprint(CATEGORY_JS.as_bytes());

/// HTML shell. Exactly one stylesheet and ES modules; no inline scripts.
/// The shared navigation partial is rendered here so it appears on every page.
///
/// Every asset URL carries a `?v=<fingerprint>` query. The assets themselves
/// are cached `immutable` for a year, so without the fingerprint a browser
/// would keep serving the old stylesheet or script after a deploy changed the
/// HTML around it.
pub fn page(title: &str, body: String, active: Active, todos_href: &str) -> Html<String> {
    let navigation = nav_view::render(active, todos_href);
    let css_url = format!("/static/styles.css?v={CSS_VERSION:x}");
    let favicon_url = format!("/static/favicon.svg?v={FAVICON_VERSION:x}");
    let htmx_url = format!("/static/htmx.min.js?v={HTMX_VERSION:x}");
    let dom_url = format!("/static/js/dom.js?v={DOM_JS_VERSION:x}");
    let todo_url = format!("/static/js/todo-form.js?v={TODO_JS_VERSION:x}");
    let category_url = format!("/static/js/category-form.js?v={CATEGORY_JS_VERSION:x}");
    Html(format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{title}</title>
  <link rel="icon" type="image/svg+xml" href="{favicon_url}">
  <link rel="stylesheet" href="{css_url}">
  <script src="{htmx_url}"></script>
  <script type="module" src="{dom_url}"></script>
  <script type="module" src="{todo_url}"></script>
  <script type="module" src="{category_url}"></script>
</head>
<body>
{navigation}
{body}
</body>
</html>"#,
        title = title,
        navigation = navigation,
        body = body,
        css_url = css_url,
        favicon_url = favicon_url,
        htmx_url = htmx_url,
        dom_url = dom_url,
        todo_url = todo_url,
        category_url = category_url,
    ))
}

/// Serve vendored assets embedded in the binary (works offline on the Pi).
///
/// The embedded bytes are served zero-copy and cached immutably for a year
/// (015-03). Immutable caching is safe because `page` links each asset with a
/// content fingerprint (`?v=…`): a changed file gets a new URL, so a browser
/// never reuses stale bytes with new HTML. The query is not part of the path.
pub async fn asset(Path(path): Path<String>) -> Response {
    let (content_type, bytes): (&'static str, &'static [u8]) = match path.as_str() {
        "styles.css" => ("text/css; charset=utf-8", CSS.as_bytes()),
        "favicon.svg" => ("image/svg+xml; charset=utf-8", FAVICON.as_bytes()),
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
        let cases: [(&str, &str, &[u8]); 6] = [
            ("styles.css", "text/css; charset=utf-8", CSS.as_bytes()),
            (
                "favicon.svg",
                "image/svg+xml; charset=utf-8",
                FAVICON.as_bytes(),
            ),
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

    #[test]
    fn the_page_links_every_asset_with_its_content_fingerprint() {
        let html = page("Todos", String::new(), Active::Todos, "/").0;
        for expected in [
            format!("/static/styles.css?v={CSS_VERSION:x}"),
            format!("/static/favicon.svg?v={FAVICON_VERSION:x}"),
            format!("/static/htmx.min.js?v={HTMX_VERSION:x}"),
            format!("/static/js/dom.js?v={DOM_JS_VERSION:x}"),
            format!("/static/js/todo-form.js?v={TODO_JS_VERSION:x}"),
            format!("/static/js/category-form.js?v={CATEGORY_JS_VERSION:x}"),
        ] {
            assert!(html.contains(&expected), "missing asset URL {expected}");
        }
    }

    #[test]
    fn favicon_uses_the_app_accent_and_surface_colors() {
        assert!(FAVICON.contains("fill=\"#1d4ed8\""));
        assert!(FAVICON.contains("stroke=\"#ffffff\""));
    }

    #[test]
    fn the_stylesheet_fingerprint_changes_with_the_css_content() {
        // Sanity check that the fingerprint is content-derived, not a constant:
        // the CSS asset and the JS asset do not share a fingerprint.
        assert_ne!(CSS_VERSION, TODO_JS_VERSION);
        assert_eq!(CSS_VERSION, fingerprint(CSS.as_bytes()));
    }
}
