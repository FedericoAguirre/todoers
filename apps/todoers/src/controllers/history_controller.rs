//! CDC read endpoints (018-05): per-TODO history and aggregate cycle times
//! as JSON. No HTML page in this feature; presentation is a future feature.
//!
//! JSON is hand-rendered with the shared `json_string` escaper, following
//! the export/import API precedent — no serde dependency. Wall-clock metrics
//! (`lead_time_ms`, `active_time_ms`, `lateness_ms`) are timestamp-derived;
//! `reported_minutes` is the completion event's `time_minutes`, the only
//! self-reported effort value. An event with a missing/invalid
//! `time_minutes` answers 422 `{"error":"invalid_change_event"}`, never
//! zeros; a store failure answers 503, never zeros masquerading as data.

use axum::{
    extract::{Path, RawQuery, State},
    http::StatusCode,
    response::Response,
};
use chrono::NaiveDate;

use super::{error_json, json_response, json_string};
use crate::data::AppState;
use crate::data::change_event::{ChangeEvent, ChangeLogError};
use crate::services::history_service::{self, CycleTimes, TaskHistory};

/// `GET /api/todos/history/{id}`: ordered events with changed-field diffs,
/// current state, and status. Unknown id -> 404 JSON.
pub async fn history(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Ok(todo_id) = id.parse::<u64>() else {
        return json_response(StatusCode::NOT_FOUND, error_json("todo_not_found"));
    };
    let events = match load_events(&state).await {
        Ok(events) => events,
        Err((status, code)) => return json_response(status, error_json(code)),
    };
    match history_service::history_for(&events, todo_id) {
        Some(history) => json_response(StatusCode::OK, history_json(&history)),
        None => json_response(StatusCode::NOT_FOUND, error_json("todo_not_found")),
    }
}

/// `GET /api/reports/cycle-times?from=YYYY-MM-DD&to=YYYY-MM-DD`: aggregate
/// metrics over tasks completed in the range. Missing/invalid/inverted
/// range -> 400 JSON; an empty metric set is a valid 200 with count 0.
pub async fn cycle_times(State(state): State<AppState>, RawQuery(query): RawQuery) -> Response {
    let params = super::parse_form(query.unwrap_or_default().as_bytes());
    let parse_date = |name: &str| {
        params
            .get(name)
            .and_then(|value| NaiveDate::parse_from_str(value, "%Y-%m-%d").ok())
    };
    let (Some(from), Some(to)) = (parse_date("from"), parse_date("to")) else {
        return json_response(StatusCode::BAD_REQUEST, error_json("invalid_range"));
    };
    if from > to {
        return json_response(StatusCode::BAD_REQUEST, error_json("invalid_range"));
    }
    let events = match load_events(&state).await {
        Ok(events) => events,
        Err((status, code)) => return json_response(status, error_json(code)),
    };
    let metrics = history_service::cycle_times(&events, from, to);
    json_response(StatusCode::OK, cycle_times_json(&metrics))
}

/// Read and validate the whole log, mapping failures to the API contract:
/// malformed event -> 422, store failure -> 503.
async fn load_events(state: &AppState) -> Result<Vec<ChangeEvent>, (StatusCode, &'static str)> {
    let events = state
        .todos
        .list_changes()
        .await
        .map_err(|error| match error {
            ChangeLogError::InvalidEvent(_) => {
                (StatusCode::UNPROCESSABLE_ENTITY, "invalid_change_event")
            }
            ChangeLogError::Backend(_) => (StatusCode::SERVICE_UNAVAILABLE, "store_unavailable"),
        })?;
    history_service::validate_events(&events)
        .map_err(|_| (StatusCode::UNPROCESSABLE_ENTITY, "invalid_change_event"))?;
    Ok(events)
}

fn event_json(event: &ChangeEvent) -> String {
    format!(
        concat!(
            "{{",
            "\"ts\":{},\"op\":{},\"source\":{},\"todo_id\":{},",
            "\"date\":{},\"priority\":{},\"todo\":{},\"category\":{},",
            "\"is_done\":{},\"time_minutes\":{},\"cloned_from\":{}",
            "}}"
        ),
        event.ts_ms,
        json_string(event.op.as_str()),
        json_string(event.source.as_str()),
        event.todo_id,
        json_string(&event.date),
        event.priority,
        json_string(&event.todo),
        json_string(&event.category),
        event.is_done,
        event.time_minutes,
        event
            .cloned_from
            .map(|id| id.to_string())
            .unwrap_or_else(|| "null".to_string()),
    )
}

fn history_json(history: &TaskHistory) -> String {
    let events: Vec<String> = history
        .events
        .iter()
        .map(|entry| {
            let changed: Vec<String> = entry
                .changed_fields
                .iter()
                .map(|field| json_string(field))
                .collect();
            format!(
                "{{\"event\":{},\"changed_fields\":[{}]}}",
                event_json(&entry.event),
                changed.join(",")
            )
        })
        .collect();
    format!(
        "{{\"todo_id\":{},\"status\":{},\"current\":{},\"events\":[{}]}}",
        history.todo_id,
        json_string(history.status),
        event_json(&history.current),
        events.join(",")
    )
}

/// Render an optional metric: `null` when the sample is empty, otherwise a
/// plain JSON number (whole values without a decimal tail).
fn metric_json(value: Option<f64>) -> String {
    match value {
        None => "null".to_string(),
        Some(value) if value.fract() == 0.0 => format!("{}", value as i64),
        Some(value) => {
            let rendered = format!("{value:.1}");
            rendered
                .strip_suffix(".0")
                .map(str::to_string)
                .unwrap_or(rendered)
        }
    }
}

fn cycle_times_json(metrics: &CycleTimes) -> String {
    format!(
        concat!(
            "{{",
            "\"count\":{},",
            "\"median_lead_time_ms\":{},\"mean_lead_time_ms\":{},",
            "\"median_active_time_ms\":{},\"median_lateness_ms\":{},",
            "\"total_reopenings\":{},",
            "\"reported_minutes_total\":{},\"reported_minutes_median\":{},",
            "\"reported_minutes_mean\":{},\"baseline_origin\":{}",
            "}}"
        ),
        metrics.count,
        metric_json(metrics.median_lead_time_ms),
        metric_json(metrics.mean_lead_time_ms),
        metric_json(metrics.median_active_time_ms),
        metric_json(metrics.median_lateness_ms),
        metrics.total_reopenings,
        metrics.reported_minutes_total,
        metric_json(metrics.reported_minutes_median),
        metric_json(metrics.reported_minutes_mean),
        metrics.baseline_origin,
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::data::change_event::{ChangeOp, ChangeSource};
    use crate::data::change_log::{ChangeLogSink, MemoryChangeLog};
    use crate::data::changelog_repository::ChangeLogRepository;
    use crate::data::memory_repository::{MemoryCategoryRepository, MemoryTodoRepository};
    use crate::models::todo::Todo;
    use crate::services::todo_service;

    async fn body_text(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    /// Full memory stack: decorator over memory repository, as in production
    /// shape (minus the reports cache).
    fn stack() -> (MemoryChangeLog, AppState) {
        let log = MemoryChangeLog::default();
        let todos = ChangeLogRepository::new(
            Arc::new(MemoryTodoRepository::default()),
            ChangeLogSink::Memory(log.clone()),
        );
        (
            log,
            AppState {
                todos: Arc::new(todos),
                categories: Arc::new(MemoryCategoryRepository::default()),
            },
        )
    }

    /// End-to-end lifecycle (018-06): create, set minutes, complete, reopen,
    /// complete, clone — then read history and aggregate back.
    #[tokio::test]
    async fn lifecycle_history_and_aggregate_end_to_end() {
        let (_log, state) = stack();
        // `cycle_times` windows by the America/Mexico_City completion date
        // (018-05, fixed UTC-6), so the planned date and the query range must
        // use that calendar day. A `Local` date differs from it for six hours
        // every UTC day, which made this test fail on UTC runners between
        // 00:00 and 06:00 UTC.
        let mexico_city = chrono::FixedOffset::west_opt(6 * 3600).expect("UTC-6 is a valid offset");
        let today = chrono::Utc::now()
            .with_timezone(&mexico_city)
            .format("%Y-%m-%d")
            .to_string();
        let todo = Todo::new(&today, "Task", 1, false, "Work").unwrap();
        state.todos.save(&todo).await.unwrap();

        let mut timed = state.todos.list_for_date(&today).await.remove(0);
        let todo_id = timed.id.unwrap();
        timed.time_minutes = 45;
        state.todos.save(&timed).await.unwrap();
        state.todos.set_done(&today, 1, true).await.unwrap();
        state.todos.set_done(&today, 1, false).await.unwrap();
        state.todos.set_done(&today, 1, true).await.unwrap();
        todo_service::clone_day(state.todos.as_ref(), &today, &today)
            .await
            .unwrap();

        let response = history(State(state.clone()), Path(todo_id.to_string())).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("\"status\":\"done\""), "{body}");
        assert!(body.contains("\"time_minutes\":45"), "{body}");
        assert!(body.contains("\"op\":\"reopened\""), "{body}");
        assert!(!body.contains("\"duration\""), "{body}");

        let response = cycle_times(
            State(state),
            RawQuery(Some(format!("from={today}&to={today}"))),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert!(body.contains("\"count\":1"), "{body}");
        assert!(body.contains("\"total_reopenings\":1"), "{body}");
        assert!(body.contains("\"reported_minutes_total\":45"), "{body}");
    }

    /// Handler level (018-03): create + set minutes + toggle + clone through
    /// the real controller functions produces the expected event sequence,
    /// with `time_minutes` in each event and a stable id across edits even
    /// though the handlers rebuild the TODO without one.
    #[tokio::test]
    async fn handlers_produce_the_expected_event_sequence() {
        use axum::body::Bytes;
        use axum::extract::Path;
        use axum::http::HeaderMap;

        use crate::controllers::{day_controller, todo_controller};

        let (log, state) = stack();
        let date = "2026-12-16".to_string();
        let path = || Path((date.clone(), 1_u32));

        todo_controller::description(
            State(state.clone()),
            path(),
            Bytes::from_static(b"todo-1=Task"),
        )
        .await;
        todo_controller::minutes(
            State(state.clone()),
            path(),
            Bytes::from_static(b"time_minutes-1=45"),
        )
        .await;
        todo_controller::done(
            State(state.clone()),
            path(),
            Bytes::from_static(b"is_done-1=on"),
        )
        .await;
        day_controller::clone_day(
            State(state.clone()),
            HeaderMap::new(),
            Bytes::from_static(b"source=2026-12-16&target=2026-12-17"),
        )
        .await;

        let events = log.events();
        let ops: Vec<ChangeOp> = events.iter().map(|event| event.op).collect();
        assert_eq!(
            ops,
            vec![
                ChangeOp::Created,
                ChangeOp::Updated,
                ChangeOp::Completed,
                ChangeOp::Created,
            ]
        );
        assert_eq!(events[1].time_minutes, 45);
        assert_eq!(events[0].todo_id, events[2].todo_id);
        assert_eq!(events[3].source, ChangeSource::Clone);
        assert_eq!(events[3].cloned_from, Some(events[0].todo_id));
        assert_eq!(events[3].time_minutes, 0);
    }

    #[tokio::test]
    async fn unknown_id_is_404_and_bad_range_is_400() {
        let (_log, state) = stack();
        let response = history(State(state.clone()), Path("999".to_string())).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(body_text(response).await, r#"{"error":"todo_not_found"}"#);

        for query in [
            "",
            "from=2026-12-01",
            "from=2026-12-10&to=2026-12-01",
            "from=x&to=y",
        ] {
            let response =
                cycle_times(State(state.clone()), RawQuery(Some(query.to_string()))).await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
        }

        // Empty range is a valid answer with count 0.
        let response = cycle_times(
            State(state),
            RawQuery(Some("from=2026-12-01&to=2026-12-31".to_string())),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(body_text(response).await.contains("\"count\":0"));
    }

    #[tokio::test]
    async fn invalid_event_minutes_is_422_on_both_endpoints() {
        let (log, state) = stack();
        log.inject(ChangeEvent {
            ts_ms: 0,
            op: ChangeOp::Created,
            todo_id: 1,
            date: "2026-12-16".to_string(),
            priority: 1,
            todo: "Bad".to_string(),
            category: "".to_string(),
            is_done: false,
            time_minutes: 10_081,
            cloned_from: None,
            source: ChangeSource::App,
        });

        let response = history(State(state.clone()), Path("1".to_string())).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            r#"{"error":"invalid_change_event"}"#
        );

        let response = cycle_times(
            State(state),
            RawQuery(Some("from=2026-12-01&to=2026-12-31".to_string())),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[tokio::test]
    async fn store_without_change_log_is_503() {
        // A bare memory repository has no change log: the trait default
        // reports unavailable instead of an empty history.
        let state = AppState {
            todos: Arc::new(MemoryTodoRepository::default()),
            categories: Arc::new(MemoryCategoryRepository::default()),
        };
        let response = history(State(state), Path("1".to_string())).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body_text(response).await,
            r#"{"error":"store_unavailable"}"#
        );
    }
}
