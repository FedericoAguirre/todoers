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

use crate::data::{
    AppState, redis_category_repository::RedisCategoryRepository, redis_client,
    redis_todo_repository::RedisTodoRepository,
};

async fn health() -> &'static str {
    "ok"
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

    let state = AppState {
        todos: Arc::new(RedisTodoRepository::new(connection.clone())),
        categories: Arc::new(categories),
    };

    let app = Router::new()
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
            "/categories",
            get(controllers::category_controller::page).post(controllers::category_controller::add),
        )
        .route(
            "/categories/{name}",
            delete(controllers::category_controller::remove),
        )
        .route("/static/{*path}", get(views::layout::asset))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000")
        .await
        .expect("failed to bind port 3000");
    println!("todoers listening on {}", listener.local_addr().unwrap());
    axum::serve(listener, app).await.expect("server failed");
}
