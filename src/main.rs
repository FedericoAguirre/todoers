mod config;
mod controllers;
mod data;
mod models;
mod services;
mod views;

use std::sync::Arc;

use axum::{
    Router,
    extract::DefaultBodyLimit,
    routing::{delete, get, patch, post},
};
use tower_http::compression::CompressionLayer;

use crate::data::{
    AppState, cached_todo_repository::CachedTodoRepository, change_log::RedisChangeLog,
    change_log_repository::ChangeLogRepository, redis_category_repository::RedisCategoryRepository,
    redis_client, redis_todo_repository::RedisTodoRepository, traits::TodoRepository,
};

async fn health() -> &'static str {
    "ok"
}

/// The full application router, shared by `main` and the end-to-end tests.
fn app_router(state: AppState) -> Router {
    Router::new()
        .route("/", get(controllers::day_controller::root))
        .route("/health", get(health))
        .route("/day", get(controllers::day_controller::filter))
        .route("/day/{date}", get(controllers::day_controller::day))
        .route(
            "/day/{date}/todos",
            post(controllers::day_controller::add_row),
        )
        .route("/todos/clone", post(controllers::day_controller::clone_day))
        .route("/reports", get(controllers::report_controller::show))
        .route(
            "/reports/trend.svg",
            get(controllers::report_controller::trend_svg),
        )
        .route(
            "/import",
            get(controllers::import_controller::page)
                .post(controllers::import_controller::upload)
                .layer(DefaultBodyLimit::max(10 * 1024 * 1024)),
        )
        .route(
            "/todos/export.csv",
            get(controllers::export_controller::download),
        )
        .route("/export", get(controllers::export_controller::page))
        .route(
            "/api/todos/export",
            get(controllers::export_controller::api),
        )
        .route(
            "/api/import",
            post(controllers::import_controller::api)
                .layer(DefaultBodyLimit::max(10 * 1024 * 1024)),
        )
        .route(
            "/api/todos/history/{id}",
            get(controllers::history_controller::todo_history),
        )
        .route(
            "/api/reports/cycle-times",
            get(controllers::history_controller::cycle_times),
        )
        .route(
            "/todos/{date}/{priority}/description",
            patch(controllers::todo_controller::description),
        )
        .route(
            "/todos/{date}/{priority}/category",
            patch(controllers::todo_controller::category),
        )
        .route(
            "/todos/{date}/{priority}/done",
            patch(controllers::todo_controller::done),
        )
        .route(
            "/todos/{date}/{priority}/minutes",
            patch(controllers::todo_controller::minutes),
        )
        .route(
            "/categories",
            get(controllers::category_controller::page).post(controllers::category_controller::add),
        )
        .route(
            "/categories/{name}",
            delete(controllers::category_controller::remove),
        )
        .route("/static/{*path}", get(views::layout::asset))
        // Compress responses when the client accepts an encoding (015-07).
        .layer(CompressionLayer::new())
        .with_state(state)
}

#[tokio::main]
async fn main() {
    let config = config::Config::from_env();
    let connection = redis_client::connect(&config)
        .await
        .expect("failed to connect to Redis");

    let categories = RedisCategoryRepository::new(connection.clone());
    categories
        .seed_defaults()
        .await
        .expect("failed to seed category catalog");

    // Reports, the trend SVG and the CSV export share one cached history
    // read; every successful TODO write invalidates it (015-06). Decorator
    // order is binding (018-03): the cache wraps the CDC decorator, which
    // wraps the Redis repository, so a failed CDC write never invalidates
    // the cache and invalidation observes only recorded writes.
    let redis_todos: Arc<dyn TodoRepository> =
        Arc::new(RedisTodoRepository::new(connection.clone()));
    let change_log = Arc::new(RedisChangeLog::new(connection.clone()));
    let todos = Arc::new(CachedTodoRepository::new(Arc::new(
        ChangeLogRepository::new(redis_todos, change_log),
    )));

    // Startup order is binding (018-04): the 017 minutes backfill runs first,
    // then the CDC baseline. Both are fatal on failure so the server never
    // starts half-migrated or with a baseline that fabricated durations.
    todos
        .backfill_minutes()
        .await
        .expect("failed to backfill time_minutes");
    todos
        .backfill_baseline()
        .await
        .expect("failed to run CDC baseline migration");

    let state = AppState {
        todos,
        categories: Arc::new(categories),
    };

    let app = app_router(state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000")
        .await
        .expect("failed to bind port 3000");
    println!("todoers listening on {}", listener.local_addr().unwrap());
    axum::serve(listener, app).await.expect("server failed");
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;
    use crate::data::memory_repository::{MemoryCategoryRepository, MemoryTodoRepository};
    use crate::data::traits::TodoRepository;
    use crate::models::todo::Todo;

    /// Spawn the real router on an ephemeral port with one seeded TODO.
    async fn spawn_app() -> String {
        let todos = MemoryTodoRepository::default();
        todos
            .save(&Todo::new("2026-12-01", "Task", 1, false, "Work").unwrap())
            .await
            .unwrap();
        let state = AppState {
            todos: Arc::new(todos),
            categories: Arc::new(MemoryCategoryRepository::default()),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app_router(state)).await.unwrap();
        });
        address.to_string()
    }

    /// Minimal HTTP/1.1 GET over a raw socket; no client crate needed.
    async fn get(address: &str, path: &str) -> (u16, String, String) {
        let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
        let request =
            format!("GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        let (head, body) = response.split_once("\r\n\r\n").unwrap();
        let status = head
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        (status, head.to_string(), body.to_string())
    }

    /// Minimal HTTP/1.1 request with a form body for route-level CDC tests.
    async fn send_form(address: &str, method: &str, path: &str, body: &str) -> (u16, String) {
        let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        let (head, body) = response.split_once("\r\n\r\n").unwrap();
        let status = head
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        (status, body.to_string())
    }

    /// Full CDC stack on the memory backend, exercised through the router.
    async fn spawn_cdc_app() -> (String, Arc<crate::data::change_log::MemoryChangeLog>) {
        let memory = Arc::new(MemoryTodoRepository::default());
        let log = Arc::new(crate::data::change_log::MemoryChangeLog::new(
            memory.clone(),
        ));
        let cdc = Arc::new(
            crate::data::change_log_repository::ChangeLogRepository::new(memory, log.clone()),
        );
        let state = AppState {
            todos: Arc::new(crate::data::cached_todo_repository::CachedTodoRepository::new(cdc)),
            categories: Arc::new(MemoryCategoryRepository::default()),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app_router(state)).await.unwrap();
        });
        (address.to_string(), log)
    }

    /// 018-03/018-05/018-06: a full lifecycle through the real routes produces
    /// the expected event sequence and the read endpoints report it.
    #[tokio::test]
    async fn cdc_lifecycle_through_routes_feeds_history_and_cycle_times() {
        let (address, log) = spawn_cdc_app().await;
        let today = chrono::Local::now()
            .date_naive()
            .format("%Y-%m-%d")
            .to_string();

        let (status, _) = send_form(
            &address,
            "PATCH",
            &format!("/todos/{today}/1/description"),
            "todo-1=Write+specs",
        )
        .await;
        assert_eq!(status, 200);
        let (status, _) = send_form(
            &address,
            "PATCH",
            &format!("/todos/{today}/1/minutes"),
            "time_minutes-1=45",
        )
        .await;
        assert_eq!(status, 200);
        for done in ["true", "false", "true"] {
            let (status, _) = send_form(
                &address,
                "PATCH",
                &format!("/todos/{today}/1/done"),
                &format!("is_done-1={done}"),
            )
            .await;
            assert_eq!(status, 200);
        }
        let (status, _) = send_form(
            &address,
            "POST",
            "/todos/clone",
            &format!("source={today}&target=2099-01-02"),
        )
        .await;
        assert!((200..400).contains(&status), "clone status {status}");

        // Event stream: create, minutes update, complete, reopen, complete,
        // then the clone (new id, cloned_from source, zero minutes).
        let events = log.events();
        let first_events: Vec<&crate::data::change_event::ChangeEvent> =
            events.iter().filter(|event| event.todo_id == 1).collect();
        let ops: Vec<&str> = first_events.iter().map(|event| event.op.as_str()).collect();
        assert_eq!(
            ops,
            vec!["created", "updated", "completed", "reopened", "completed"]
        );
        assert_eq!(first_events[1].time_minutes, 45);
        assert!(first_events.iter().all(|event| event.todo_id == 1));
        let clone_event = events.last().unwrap();
        assert_eq!(clone_event.op.as_str(), "created");
        assert_eq!(clone_event.source.as_str(), "clone");
        assert_eq!(clone_event.cloned_from, Some(1));
        assert_eq!(clone_event.time_minutes, 0);

        let (status, _headers, history) = get(&address, "/api/todos/history/1").await;
        assert_eq!(status, 200);
        assert!(history.contains("\"reported_minutes\":45"));
        assert!(history.contains("\"reopenings\":1"));
        assert!(history.contains("\"deleted\":false"));

        let (status, _headers, aggregate) = get(
            &address,
            &format!("/api/reports/cycle-times?from={today}&to={today}"),
        )
        .await;
        assert_eq!(status, 200);
        assert!(aggregate.contains("\"count\":1"));
        assert!(aggregate.contains("\"total_reported_minutes\":45"));
        assert!(aggregate.contains("\"median_reported_minutes\":45"));

        let (status, _headers, unknown) = get(&address, "/api/todos/history/999").await;
        assert_eq!(status, 404);
        assert!(unknown.contains("\"error\""));
    }

    /// Minimal HTTP/1.0 GET returning raw bytes. HTTP/1.0 avoids chunked
    /// framing, so a compressed body can be read verbatim until close.
    async fn get_bytes(
        address: &str,
        path: &str,
        accept_encoding: Option<&str>,
    ) -> (u16, String, Vec<u8>) {
        let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
        let encoding = accept_encoding
            .map(|value| format!("Accept-Encoding: {value}\r\n"))
            .unwrap_or_default();
        let request = format!(
            "GET {path} HTTP/1.0\r\nHost: {address}\r\n{encoding}Connection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await.unwrap();
        let split = response
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .unwrap();
        let head = String::from_utf8(response[..split].to_vec()).unwrap();
        let body = response[split + 4..].to_vec();
        let status = head
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        (status, head, body)
    }

    /// 015-07: with `Accept-Encoding: gzip` the page arrives compressed and
    /// decodes to exactly the HTML served without the header.
    #[tokio::test]
    async fn gzip_request_gets_a_body_that_decodes_to_the_same_html() {
        use std::io::Read;

        let address = spawn_app().await;

        let (status, headers, plain) = get_bytes(&address, "/", None).await;
        assert_eq!(status, 200);
        assert!(!headers.to_lowercase().contains("content-encoding"));

        let (status, headers, compressed) = get_bytes(&address, "/", Some("gzip")).await;
        assert_eq!(status, 200);
        assert!(headers.to_lowercase().contains("content-encoding: gzip"));
        let mut decoded = String::new();
        flate2::read::GzDecoder::new(&compressed[..])
            .read_to_string(&mut decoded)
            .unwrap();
        assert_eq!(decoded, String::from_utf8(plain).unwrap());
        assert!(decoded.contains("Daily TODOs"));
    }

    /// Asset URLs carry a content fingerprint (`?v=…`), so the route must keep
    /// serving the embedded file when the query is present.
    #[tokio::test]
    async fn fingerprinted_asset_urls_still_serve_the_embedded_file() {
        let address = spawn_app().await;

        let (status, _headers, body) = get(&address, "/").await;
        assert_eq!(status, 200);
        assert!(body.contains("/static/styles.css?v="));
        assert!(body.contains("/static/js/todo-form.js?v="));

        let (status, headers, css) = get(&address, "/static/styles.css?v=abc123").await;
        assert_eq!(status, 200);
        let lower = headers.to_lowercase();
        assert!(lower.contains("content-type: text/css; charset=utf-8"));
        assert!(lower.contains("public, max-age=31536000, immutable"));
        assert!(css.contains(".todo-row"));
    }

    /// 015-07: the trend SVG compresses too, keeping every existing header.
    #[tokio::test]
    async fn trend_svg_compresses_without_losing_its_headers() {
        use std::io::Read;

        let address = spawn_app().await;
        let (status, headers, compressed) = get_bytes(
            &address,
            "/reports/trend.svg?period=week&date=2026-12-01",
            Some("gzip"),
        )
        .await;

        assert_eq!(status, 200);
        let lower = headers.to_lowercase();
        assert!(lower.contains("content-encoding: gzip"));
        assert!(lower.contains("content-type: image/svg+xml; charset=utf-8"));
        assert!(lower.contains("content-disposition: attachment"));
        assert!(lower.contains("cache-control: no-store"));
        assert!(lower.contains("x-content-type-options: nosniff"));
        assert!(lower.contains("content-security-policy: default-src 'none'"));
        let mut decoded = String::new();
        flate2::read::GzDecoder::new(&compressed[..])
            .read_to_string(&mut decoded)
            .unwrap();
        assert!(decoded.contains("<svg"));
    }

    #[tokio::test]
    async fn export_page_serves_the_menu_and_the_export_form() {
        let address = spawn_app().await;
        let (status, _headers, body) = get(&address, "/export").await;
        assert_eq!(status, 200);
        // Menu: Export is the active entry and appears in the nav.
        assert!(
            body.contains("href=\"/export\" class=\"nav-link is-active\" aria-current=\"page\"")
        );
        assert!(body.contains(">Export</a>"));
        // Webpage + form: a GET form posting to the CSV route with both dates.
        assert!(body.contains("id=\"export-form\""));
        assert!(body.contains("method=\"get\" action=\"/todos/export.csv\""));
        assert!(body.contains("id=\"export-start\" name=\"start\" type=\"date\""));
        assert!(body.contains("id=\"export-end\" name=\"end\" type=\"date\""));
        assert!(body.contains("Download CSV"));
        // The import form is not on this page.
        assert!(!body.contains("id=\"import-form\""));
    }

    #[tokio::test]
    async fn import_page_keeps_only_the_import_form() {
        let address = spawn_app().await;
        let (status, _headers, body) = get(&address, "/import").await;
        assert_eq!(status, 200);
        assert!(body.contains("id=\"import-form\""));
        assert!(!body.contains("id=\"export-form\""));
        assert!(body.contains("href=\"/import\" class=\"nav-link is-active\""));
        assert!(body.contains("href=\"/export\""));
    }

    #[tokio::test]
    async fn export_csv_route_serves_the_attachment_through_the_router() {
        let address = spawn_app().await;
        let (status, headers, body) = get(
            &address,
            "/todos/export.csv?start=2026-12-01&end=2026-12-01",
        )
        .await;
        assert_eq!(status, 200);
        assert!(headers.contains("content-type: text/csv; charset=utf-8"));
        assert!(
            headers.contains(
                "content-disposition: attachment; filename=\"todos_20261201_20261201.csv\""
            )
        );
        assert!(body.starts_with("key,date,weekday,priority,description,category,is_done"));
        assert!(body.contains("todo:20261201:priority:1"));
    }

    #[tokio::test]
    async fn api_export_route_serves_the_same_csv_through_the_router() {
        let address = spawn_app().await;
        let (status, headers, body) = get(
            &address,
            "/api/todos/export?start=2026-12-01&end=2026-12-01",
        )
        .await;
        assert_eq!(status, 200);
        assert!(headers.contains("content-type: text/csv; charset=utf-8"));
        assert!(body.contains("todo:20261201:priority:1"));
    }

    #[tokio::test]
    async fn export_routes_reject_bad_ranges_through_the_router() {
        let address = spawn_app().await;
        let (status, _headers, body) = get(&address, "/api/todos/export?end=2026-12-01").await;
        assert_eq!(status, 400);
        assert_eq!(body, r#"{"error":"missing_start"}"#);

        let (status, _headers, body) = get(
            &address,
            "/todos/export.csv?start=2026-12-05&end=2026-12-01",
        )
        .await;
        assert_eq!(status, 400);
        assert!(body.contains("role=\"alert\""));
    }
}
