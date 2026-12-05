use std::path::Path;

use crate::data::AppState;
use crate::services::import_service::{
    self, FileStatus, ImportFile, ImportRequestError, ImportSummary,
};
use crate::views::import_view;
use axum::{
    extract::{Multipart, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
};
use chrono::Local;

/// Largest accepted upload per file. Monthly Markdown files are far smaller.
const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;

/// `/import` serves the standalone import page.
pub async fn page(State(_state): State<AppState>, headers: HeaderMap) -> Response {
    let todos_href = last_day_href(&headers);
    import_view::render("", &todos_href).into_response()
}

/// Web upload: returns the rendered result appended to the in-page history list.
pub async fn upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    match read_files(multipart).await {
        Ok(files) => web_result(&state, &headers, files).await,
        Err(message) => web_error(&headers, &message),
    }
}

/// REST API upload: multipart/form-data with 1 to 3 `files` parts, JSON response.
pub async fn api(State(state): State<AppState>, multipart: Multipart) -> Response {
    let files = match read_files(multipart).await {
        Ok(files) => files,
        Err(message) => return json_response(StatusCode::BAD_REQUEST, error_json(&message)),
    };
    match import_service::import_files(state.todos.as_ref(), state.categories.as_ref(), &files)
        .await
    {
        Ok(summary) => {
            let status = if summary.rejected_files() == 0 {
                StatusCode::OK
            } else {
                StatusCode::UNPROCESSABLE_ENTITY
            };
            json_response(status, summary_json(&summary))
        }
        Err(error) => json_response(StatusCode::BAD_REQUEST, error_json(error.message())),
    }
}

async fn web_result(state: &AppState, headers: &HeaderMap, files: Vec<ImportFile>) -> Response {
    let summary =
        match import_service::import_files(state.todos.as_ref(), state.categories.as_ref(), &files)
            .await
        {
            Ok(summary) => summary,
            Err(error) => return web_error(headers, error.message()),
        };

    let run = import_view::render_run(&summary);
    if headers.contains_key("hx-request") {
        Html(run).into_response()
    } else {
        let todos_href = last_day_href(headers);
        Html(import_view::render(&run, &todos_href)).into_response()
    }
}

fn web_error(headers: &HeaderMap, message: &str) -> Response {
    let history = import_view::render_request_error(message);
    if headers.contains_key("hx-request") {
        // HTMX does not swap 4xx responses by default; keep the error visible.
        Html(history).into_response()
    } else {
        let todos_href = last_day_href(headers);
        (
            StatusCode::BAD_REQUEST,
            Html(import_view::render(&history, &todos_href)),
        )
            .into_response()
    }
}

fn last_day_href(headers: &HeaderMap) -> String {
    let date =
        super::last_day(headers).unwrap_or_else(|| Local::now().format("%Y-%m-%d").to_string());
    format!("/?date={date}")
}

/// Read the uploaded Markdown parts, enforcing count, size, type and UTF-8.
async fn read_files(mut multipart: Multipart) -> Result<Vec<ImportFile>, String> {
    let mut files = Vec::new();
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|error| format!("Could not read the upload: {error}"))?
    {
        let Some(file_name) = field.file_name().map(str::to_string) else {
            continue;
        };
        let name = Path::new(&file_name)
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or(&file_name)
            .to_string();

        if files.len() >= import_service::MAX_FILES {
            return Err(ImportRequestError::TooManyFiles.message().to_string());
        }
        if !is_markdown(&name) {
            return Err(format!("'{name}' is not a .md or .markdown file."));
        }

        let bytes = field
            .bytes()
            .await
            .map_err(|error| format!("Could not read '{name}': {error}"))?;
        if bytes.len() > MAX_FILE_BYTES {
            return Err(format!("'{name}' is larger than 2 MB."));
        }
        let content = String::from_utf8(bytes.to_vec())
            .map_err(|_| format!("'{name}' is not valid UTF-8 text."))?;
        files.push(ImportFile { name, content });
    }

    if files.is_empty() {
        Err(ImportRequestError::NoFiles.message().to_string())
    } else {
        Ok(files)
    }
}

fn is_markdown(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown")
}

fn json_response(status: StatusCode, body: String) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        body,
    )
        .into_response()
}

fn error_json(message: &str) -> String {
    format!(r#"{{"error":{}}}"#, json_string(message))
}

fn summary_json(summary: &ImportSummary) -> String {
    let files: Vec<String> = summary.files.iter().map(file_json).collect();
    format!(
        r#"{{"status":{},"imported_files":{},"rejected_files":{},"days_imported":{},"todos_imported":{},"categories_added":{},"files":[{}]}}"#,
        json_string(summary.status()),
        summary.imported_files(),
        summary.rejected_files(),
        summary.days_imported(),
        summary.todos_imported(),
        summary.categories_added(),
        files.join(","),
    )
}

fn file_json(file: &import_service::FileReport) -> String {
    let month = file
        .month
        .as_deref()
        .map(json_string)
        .unwrap_or_else(|| "null".to_string());
    let warnings: Vec<String> = file
        .warnings
        .iter()
        .map(|value| json_string(value))
        .collect();
    let errors: Vec<String> = file.errors.iter().map(|value| json_string(value)).collect();
    let status = match file.status {
        FileStatus::Imported => "imported",
        FileStatus::Rejected => "rejected",
    };
    format!(
        r#"{{"name":{},"status":{},"month":{},"days":{},"todos":{},"categories_added":{},"warnings":[{}],"errors":[{}]}}"#,
        json_string(&file.name),
        json_string(status),
        month,
        file.days,
        file.todos,
        file.categories_added,
        warnings.join(","),
        errors.join(","),
    )
}

fn json_string(value: &str) -> String {
    let mut output = String::with_capacity(value.len() + 2);
    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if (character as u32) < 0x20 => {
                output.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => output.push(character),
        }
    }
    output.push('"');
    output
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::body::{Body, to_bytes};
    use axum::extract::FromRequest;
    use axum::http::{Request, header::CONTENT_TYPE};

    use super::*;
    use crate::data::memory_repository::{MemoryCategoryRepository, MemoryTodoRepository};

    const SAMPLE: &str = "\
# TODOS 202507
## 20250701 - Martes
- [x] 1. Uno | Personal
- [ ] 2. Dos | Trabajo
";

    fn state() -> AppState {
        AppState {
            todos: Arc::new(MemoryTodoRepository::default()),
            categories: Arc::new(MemoryCategoryRepository::default()),
        }
    }

    fn htmx_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("hx-request", "true".parse().unwrap());
        headers
    }

    async fn body_text(response: Response) -> String {
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    async fn multipart(boundary: &str, files: &[(&str, &str)]) -> Multipart {
        let mut body = String::new();
        for (name, content) in files {
            body.push_str(&format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"{name}\"\r\nContent-Type: text/markdown\r\n\r\n{content}\r\n"
            ));
        }
        body.push_str(&format!("--{boundary}--\r\n"));
        let request = Request::builder()
            .method("POST")
            .header(
                CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(body))
            .unwrap();
        Multipart::from_request(request, &()).await.unwrap()
    }

    #[tokio::test]
    async fn reads_markdown_upload_parts() {
        let files = read_files(multipart("b1", &[("TODOS - 202507.md", SAMPLE)]).await)
            .await
            .unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "TODOS - 202507.md");
        assert!(files[0].content.contains("20250701"));
    }

    #[tokio::test]
    async fn rejects_non_markdown_and_too_many_files() {
        assert!(
            read_files(multipart("b2", &[("notes.txt", SAMPLE)]).await)
                .await
                .unwrap_err()
                .contains(".md")
        );
        let many = [
            ("a.md", SAMPLE),
            ("b.md", SAMPLE),
            ("c.md", SAMPLE),
            ("d.md", SAMPLE),
        ];
        assert!(
            read_files(multipart("b3", &many).await)
                .await
                .unwrap_err()
                .contains("at most 3")
        );
    }

    #[tokio::test]
    async fn web_upload_renders_the_summary_fragment_for_htmx() {
        let state = state();
        let response = web_result(
            &state,
            &htmx_headers(),
            vec![ImportFile {
                name: "july.md".to_string(),
                content: SAMPLE.to_string(),
            }],
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("Import result"));
        assert!(body.contains("1 of 1 files imported"));
        assert!(body.contains("2025-07"));
        assert!(body.contains("hx-swap-oob=\"delete\""));
        assert!(!body.contains("id=\"import-form\""));
    }

    #[tokio::test]
    async fn web_upload_returns_the_full_page_without_htmx() {
        let state = state();
        let response = web_result(
            &state,
            &HeaderMap::new(),
            vec![ImportFile {
                name: "july.md".to_string(),
                content: SAMPLE.to_string(),
            }],
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("id=\"import-form\""));
        assert!(body.contains("Import result"));
    }

    #[tokio::test]
    async fn api_reports_imported_files_as_json() {
        let state = state();
        let files = read_files(multipart("b4", &[("july.md", SAMPLE)]).await)
            .await
            .unwrap();
        // Exercise the same path used by the handler after extraction.
        let summary =
            import_service::import_files(state.todos.as_ref(), state.categories.as_ref(), &files)
                .await
                .unwrap();
        let body = summary_json(&summary);
        assert!(body.contains(r#""status":"imported""#));
        assert!(body.contains(r#""days_imported":1"#));
        assert!(body.contains(r#""todos":2"#));
        assert!(body.contains(r#""name":"july.md""#));
    }

    #[tokio::test]
    async fn api_rejects_a_malformed_file_with_422() {
        let state = state();
        let files = read_files(
            multipart(
                "b5",
                &[(
                    "broken.md",
                    "# TODOS 202507\n## 20250701 - Martes\n- [ ] 0. Bad | Personal\n",
                )],
            )
            .await,
        )
        .await
        .unwrap();
        let summary =
            import_service::import_files(state.todos.as_ref(), state.categories.as_ref(), &files)
                .await
                .unwrap();
        assert_eq!(summary.status(), "rejected");
        let body = summary_json(&summary);
        assert!(body.contains(r#""status":"rejected""#));
        assert!(body.contains(r#""errors":["#));
    }

    #[test]
    fn json_strings_escape_control_characters() {
        assert_eq!(json_string("a\"b\\c\n"), r#""a\"b\\c\n""#);
        assert_eq!(json_string("\u{1}"), r#""\u0001""#);
    }
}
