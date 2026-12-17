//! CDC read-model JSON endpoints (018-05).
//!
//! `GET /api/todos/history/{id}` returns one TODO's ordered history, its
//! current state (or `deleted` status) and its metrics.
//! `GET /api/reports/cycle-times?from=YYYY-MM-DD&to=YYYY-MM-DD` returns the
//! aggregate over tasks first completed inside the range.
//!
//! Both read the stream through `TodoRepository::list_changes` (no raw Redis in
//! the controller) and run the pure `history_service` over the events. Events
//! are strictly validated: an event with missing/invalid `time_minutes` maps to
//! 422 `{"error":"invalid_change_event"}`; a store failure maps to 503
//! `{"error":"store_unavailable"}`, never zeros masquerading as data.

use axum::{
    extract::{Path, RawQuery, State},
    http::StatusCode,
    response::Response,
};
use chrono::Local;

use super::{error_json, json_response, json_string};
use crate::data::AppState;
use crate::data::error::RepositoryError;
use crate::services::export_service;
use crate::services::history_service::{
    self, CycleTimeStats, EventState, HistoryView, TaskMetrics,
};

/// `GET /api/todos/history/{id}`.
pub async fn todo_history(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let todo_id: u64 = match id.parse() {
        Ok(id) => id,
        Err(_) => return json_response(StatusCode::BAD_REQUEST, error_json("invalid_todo_id")),
    };
    let events = match state.todos.list_changes().await {
        Ok(events) => events,
        Err(error) => return repository_error_response(error),
    };
    match history_service::history_for(&events, todo_id) {
        Err(history_service::HistoryError::InvalidEvent) => invalid_event_response(),
        Ok(None) => json_response(StatusCode::NOT_FOUND, error_json("history_not_found")),
        Ok(Some(history)) => json_response(StatusCode::OK, history_json(&history)),
    }
}

/// `GET /api/reports/cycle-times?from=YYYY-MM-DD&to=YYYY-MM-DD`.
pub async fn cycle_times(State(state): State<AppState>, RawQuery(query): RawQuery) -> Response {
    let params = super::parse_form(query.unwrap_or_default().as_bytes());
    let today = Local::now().date_naive();
    let (from, to) = match export_service::resolve_range(
        params.get("from").map(String::as_str),
        params.get("to").map(String::as_str),
        today,
    ) {
        Ok(range) => range,
        Err(error) => {
            return json_response(StatusCode::BAD_REQUEST, error_json(error.code()));
        }
    };

    let events = match state.todos.list_changes().await {
        Ok(events) => events,
        Err(error) => return repository_error_response(error),
    };
    match history_service::cycle_times(&events, from, to) {
        Err(history_service::HistoryError::InvalidEvent) => invalid_event_response(),
        Ok(stats) => json_response(
            StatusCode::OK,
            cycle_times_json(
                &stats,
                &from.format("%Y-%m-%d").to_string(),
                &to.format("%Y-%m-%d").to_string(),
            ),
        ),
    }
}

fn repository_error_response(error: RepositoryError) -> Response {
    match error {
        RepositoryError::Validation(_) => invalid_event_response(),
        RepositoryError::Backend(_) => json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            error_json("store_unavailable"),
        ),
    }
}

fn invalid_event_response() -> Response {
    json_response(
        StatusCode::UNPROCESSABLE_ENTITY,
        error_json("invalid_change_event"),
    )
}

fn state_json(state: &EventState) -> String {
    format!(
        "{{\"date\":{},\"priority\":{},\"todo\":{},\"category\":{},\"is_done\":{},\"time_minutes\":{}}}",
        json_string(&state.date),
        state.priority,
        json_string(&state.todo),
        json_string(&state.category),
        state.is_done,
        state.time_minutes,
    )
}

fn opt_u32_json(value: Option<u32>) -> String {
    value
        .map(|value| value.to_string())
        .unwrap_or_else(|| "null".to_string())
}

fn opt_u64_json(value: Option<u64>) -> String {
    value
        .map(|value| value.to_string())
        .unwrap_or_else(|| "null".to_string())
}

fn opt_i64_json(value: Option<i64>) -> String {
    value
        .map(|value| value.to_string())
        .unwrap_or_else(|| "null".to_string())
}

fn opt_f64_json(value: Option<f64>) -> String {
    match value {
        Some(number) if number.is_finite() => format!("{number}"),
        _ => "null".to_string(),
    }
}

fn metrics_json(metrics: &TaskMetrics) -> String {
    format!(
        "{{\"baseline_origin\":{},\"lead_time_ms\":{},\"active_time_ms\":{},\"reopenings\":{},\"lateness_ms\":{},\"reported_minutes\":{}}}",
        metrics.baseline_origin,
        opt_i64_json(metrics.lead_time_ms),
        opt_i64_json(metrics.active_time_ms),
        metrics.reopenings,
        opt_i64_json(metrics.lateness_ms),
        opt_u32_json(metrics.reported_minutes),
    )
}

fn history_json(history: &HistoryView) -> String {
    let events: Vec<String> = history
        .events
        .iter()
        .map(|entry| {
            let changed: Vec<String> = entry
                .changed
                .iter()
                .map(|field| json_string(field))
                .collect();
            format!(
                "{{\"ts\":{},\"op\":{},\"source\":{},\"time_minutes\":{},\"cloned_from\":{},\"changed\":[{}],\"state\":{}}}",
                entry.ts,
                json_string(entry.op.as_str()),
                json_string(entry.source.as_str()),
                entry.time_minutes,
                opt_u64_json(entry.cloned_from),
                changed.join(","),
                state_json(&entry.state),
            )
        })
        .collect();
    format!(
        "{{\"id\":{},\"deleted\":{},\"current\":{},\"events\":[{}],\"metrics\":{}}}",
        history.id,
        history.deleted,
        state_json(&history.current),
        events.join(","),
        metrics_json(&history.metrics),
    )
}

fn cycle_times_json(stats: &CycleTimeStats, from: &str, to: &str) -> String {
    format!(
        "{{\"from\":{},\"to\":{},\"count\":{},\"baseline_origin\":{},\"median_lead_time_ms\":{},\"mean_lead_time_ms\":{},\"median_lateness_ms\":{},\"total_reopenings\":{},\"total_reported_minutes\":{},\"median_reported_minutes\":{},\"mean_reported_minutes\":{}}}",
        json_string(from),
        json_string(to),
        stats.count,
        stats.baseline_origin,
        opt_f64_json(stats.median_lead_time_ms),
        opt_f64_json(stats.mean_lead_time_ms),
        opt_f64_json(stats.median_lateness_ms),
        stats.total_reopenings,
        stats.total_reported_minutes,
        opt_f64_json(stats.median_reported_minutes),
        opt_f64_json(stats.mean_reported_minutes),
    )
}

/// Feed a fixed event list into the read endpoints in handler tests.
#[cfg(test)]
fn test_state(
    events: Result<Vec<crate::data::change_event::ChangeEvent>, RepositoryError>,
) -> AppState {
    use crate::data::change_event::ChangeEvent;
    use crate::data::memory_repository::MemoryCategoryRepository;
    use crate::data::traits::TodoRepository;
    use crate::models::todo::Todo;
    use async_trait::async_trait;
    use std::sync::Arc;

    struct EventsRepo(Result<Vec<ChangeEvent>, RepositoryError>);

    #[async_trait]
    impl TodoRepository for EventsRepo {
        async fn get(&self, _date: &str, _priority: u32) -> Option<Todo> {
            None
        }
        async fn list_for_date(&self, _date: &str) -> Vec<Todo> {
            vec![]
        }
        async fn save(&self, _todo: &Todo) -> Result<(), String> {
            Ok(())
        }
        async fn save_many(&self, _todos: &[Todo]) -> Result<(), String> {
            Ok(())
        }
        async fn delete_for_date(&self, _date: &str) -> Result<(), String> {
            Ok(())
        }
        async fn set_done(&self, _date: &str, _priority: u32, _done: bool) -> Result<(), String> {
            Ok(())
        }
        async fn allocate_added_priority(&self, _date: &str) -> u32 {
            1
        }
        async fn has_recorded(&self, _date: &str) -> bool {
            false
        }
        async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError> {
            Ok(vec![])
        }
        async fn list_changes(&self) -> Result<Vec<ChangeEvent>, RepositoryError> {
            match &self.0 {
                Ok(events) => Ok(events.clone()),
                Err(RepositoryError::Backend(message)) => {
                    Err(RepositoryError::Backend(message.clone()))
                }
                Err(RepositoryError::Validation(message)) => {
                    Err(RepositoryError::Validation(message.clone()))
                }
            }
        }
    }

    AppState {
        todos: Arc::new(EventsRepo(events)),
        categories: Arc::new(MemoryCategoryRepository::default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::change_event::{ChangeEvent, ChangeOp, ChangeSource};

    async fn body_text(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    fn event(ts: i64, op: ChangeOp, id: u64, date: &str, done: bool, minutes: u32) -> ChangeEvent {
        ChangeEvent::new(
            ts,
            op,
            id,
            date,
            1,
            "Task",
            "Work",
            done,
            minutes,
            None,
            ChangeSource::App,
        )
        .unwrap()
    }

    fn lifecycle_events() -> Vec<ChangeEvent> {
        vec![
            event(1_000, ChangeOp::Created, 7, "2026-12-16", false, 0),
            event(2_000, ChangeOp::Updated, 7, "2026-12-16", false, 45),
            event(3_000, ChangeOp::Completed, 7, "2026-12-16", true, 45),
            event(4_000, ChangeOp::Reopened, 7, "2026-12-16", false, 45),
            event(5_000, ChangeOp::Completed, 7, "2026-12-16", true, 45),
        ]
    }

    #[tokio::test]
    async fn history_returns_transitions_state_metrics_and_minutes() {
        let state = test_state(Ok(lifecycle_events()));
        let response = todo_history(State(state), Path("7".to_string())).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("\"id\":7"));
        assert!(body.contains("\"deleted\":false"));
        assert!(body.contains("\"current\":{"));
        assert!(body.contains("\"time_minutes\":45"));
        assert!(body.contains("\"op\":\"created\""));
        assert!(body.contains("\"op\":\"completed\""));
        assert!(body.contains("\"op\":\"reopened\""));
        assert!(body.contains("\"reported_minutes\":45"));
        assert!(body.contains("\"reopenings\":1"));
        assert!(body.contains("\"lead_time_ms\":4000"));
        assert!(body.contains(
            "\"changed\":[\"date\",\"priority\",\"todo\",\"category\",\"is_done\",\"time_minutes\"]"
        ));
    }

    #[tokio::test]
    async fn history_reports_deleted_status_and_unknown_id_404() {
        let events = vec![
            event(1_000, ChangeOp::Created, 3, "2026-12-16", false, 30),
            event(2_000, ChangeOp::Deleted, 3, "2026-12-16", false, 30),
        ];
        let response = todo_history(State(test_state(Ok(events))), Path("3".to_string())).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("\"deleted\":true"));
        assert!(body.contains("\"time_minutes\":30"));

        let response = todo_history(State(test_state(Ok(vec![]))), Path("99".to_string())).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert!(body_text(response).await.contains("\"error\""));
    }

    #[tokio::test]
    async fn invalid_events_return_422_on_both_endpoints_and_store_failure_503() {
        let validation = test_state(Err(RepositoryError::Validation("bad".to_string())));
        let response = todo_history(State(validation), Path("1".to_string())).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(
            body_text(response)
                .await
                .contains("\"error\":\"invalid_change_event\"")
        );

        let validation = test_state(Err(RepositoryError::Validation("bad".to_string())));
        let response = cycle_times(
            State(validation),
            RawQuery(Some("from=2026-12-01&to=2026-12-16".to_string())),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(
            body_text(response)
                .await
                .contains("\"error\":\"invalid_change_event\"")
        );

        let backend = test_state(Err(RepositoryError::Backend("down".to_string())));
        let response = todo_history(State(backend), Path("1".to_string())).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(
            body_text(response)
                .await
                .contains("\"error\":\"store_unavailable\"")
        );

        let backend = test_state(Err(RepositoryError::Backend("down".to_string())));
        let response = cycle_times(
            State(backend),
            RawQuery(Some("from=2026-12-01&to=2026-12-16".to_string())),
        )
        .await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(
            body_text(response)
                .await
                .contains("\"error\":\"store_unavailable\"")
        );
    }

    #[tokio::test]
    async fn cycle_times_validates_range_and_returns_zeros_for_empty_range() {
        for query in [
            "to=2026-12-16",
            "from=nope&to=2026-12-16",
            "from=2026-12-16&to=2026-12-01",
        ] {
            let response = cycle_times(
                State(test_state(Ok(lifecycle_events()))),
                RawQuery(Some(query.to_string())),
            )
            .await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
            let body = body_text(response).await;
            assert!(body.contains("\"error\""), "{query}");
        }

        let response = cycle_times(
            State(test_state(Ok(vec![]))),
            RawQuery(Some("from=2026-12-01&to=2026-12-16".to_string())),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("\"count\":0"));
        assert!(body.contains("\"median_lead_time_ms\":null"));
        assert!(body.contains("\"total_reported_minutes\":0"));
    }

    #[tokio::test]
    async fn cycle_times_reports_medians_means_and_reported_minutes() {
        let day = "2026-12-16";
        use chrono::TimeZone;
        let base = chrono::FixedOffset::west_opt(6 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 16, 12, 0, 0)
            .single()
            .unwrap()
            .timestamp_millis();
        let events = vec![
            event(base, ChangeOp::Created, 1, day, false, 0),
            event(base + 60_000, ChangeOp::Completed, 1, day, true, 30),
            event(base + 100_000, ChangeOp::Created, 2, day, false, 0),
            event(base + 200_000, ChangeOp::Completed, 2, day, true, 50),
        ];
        let response = cycle_times(
            State(test_state(Ok(events))),
            RawQuery(Some(format!("from={day}&to={day}"))),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("\"count\":2"));
        assert!(body.contains("\"median_lead_time_ms\":80000"));
        assert!(body.contains("\"total_reported_minutes\":80"));
        assert!(body.contains("\"median_reported_minutes\":40"));
        assert!(body.contains("\"mean_reported_minutes\":40"));
        assert!(body.contains("\"total_reopenings\":0"));
        assert!(body.contains("\"baseline_origin\":0"));
    }
}
