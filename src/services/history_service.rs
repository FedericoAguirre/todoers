//! Pure CDC history and execution-time read model (018-05).
//!
//! No Redis here: the controller reads the stream through
//! `TodoRepository::list_changes` and passes the parsed events in. All events
//! are strictly validated first (especially `time_minutes` in `0..=10080`);
//! invalid input returns `InvalidEvent` so the endpoints answer 422 instead of
//! fabricating durations.
//!
//! `time_minutes` is the canonical self-reported effort. In this read model it
//! is exposed per event and as `reported_minutes` from the completion event.
//! `lead_time`/`active_time`/`lateness` are wall-clock values derived from
//! `ts` and are never presented as self-reported effort. Duplicate `baseline`
//! events for the same TODO (crash re-run case) are deduplicated by keeping
//! the first occurrence.

use std::collections::HashSet;

use chrono::{DateTime, FixedOffset, NaiveDate, TimeZone};

use crate::data::change_event::{ChangeEvent, ChangeOp, ChangeSource};

/// Mexico City is UTC-6 year-round for this app's purposes; using a fixed
/// offset avoids adding `chrono-tz` as a dependency.
const MEXICO_CITY_OFFSET_SECONDS: i32 = -6 * 3600;

const STATE_FIELDS: [&str; 6] = [
    "date",
    "priority",
    "todo",
    "category",
    "is_done",
    "time_minutes",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryError {
    InvalidEvent,
}

fn mexico_city_offset() -> FixedOffset {
    FixedOffset::east_opt(MEXICO_CITY_OFFSET_SECONDS).expect("valid fixed offset")
}

/// Validate every event consumed by the read model.
pub fn validate_events(events: &[ChangeEvent]) -> Result<(), HistoryError> {
    for event in events {
        event.validate().map_err(|_| HistoryError::InvalidEvent)?;
    }
    Ok(())
}

/// Drop duplicate `baseline` events after the first one per `todo_id`.
pub fn dedupe_baseline(events: &[ChangeEvent]) -> Vec<&ChangeEvent> {
    let mut seen_baseline = HashSet::new();
    let mut output = Vec::with_capacity(events.len());
    for event in events {
        if event.op == ChangeOp::Baseline && !seen_baseline.insert(event.todo_id) {
            continue;
        }
        output.push(event);
    }
    output
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventState {
    pub date: String,
    pub priority: u32,
    pub todo: String,
    pub category: String,
    pub is_done: bool,
    pub time_minutes: u32,
}

impl EventState {
    fn from_event(event: &ChangeEvent) -> Self {
        Self {
            date: event.date.clone(),
            priority: event.priority,
            todo: event.todo.clone(),
            category: event.category.clone(),
            is_done: event.is_done,
            time_minutes: event.time_minutes,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    pub ts: i64,
    pub op: ChangeOp,
    pub source: ChangeSource,
    pub time_minutes: u32,
    pub cloned_from: Option<u64>,
    pub state: EventState,
    pub changed: Vec<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskMetrics {
    pub baseline_origin: bool,
    pub lead_time_ms: Option<i64>,
    pub active_time_ms: Option<i64>,
    pub reopenings: usize,
    pub lateness_ms: Option<i64>,
    pub reported_minutes: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryView {
    pub id: u64,
    pub deleted: bool,
    pub current: EventState,
    pub events: Vec<HistoryEntry>,
    pub metrics: TaskMetrics,
}

fn changed_fields(previous: Option<&EventState>, current: &EventState) -> Vec<&'static str> {
    let Some(previous) = previous else {
        return STATE_FIELDS.to_vec();
    };
    let mut changed = Vec::new();
    if previous.date != current.date {
        changed.push("date");
    }
    if previous.priority != current.priority {
        changed.push("priority");
    }
    if previous.todo != current.todo {
        changed.push("todo");
    }
    if previous.category != current.category {
        changed.push("category");
    }
    if previous.is_done != current.is_done {
        changed.push("is_done");
    }
    if previous.time_minutes != current.time_minutes {
        changed.push("time_minutes");
    }
    changed
}

/// Build the ordered history and metrics for one TODO id.
pub fn history_for(
    events: &[ChangeEvent],
    todo_id: u64,
) -> Result<Option<HistoryView>, HistoryError> {
    validate_events(events)?;
    let deduped = dedupe_baseline(events);
    let todo_events: Vec<&ChangeEvent> = deduped
        .into_iter()
        .filter(|event| event.todo_id == todo_id)
        .collect();
    if todo_events.is_empty() {
        return Ok(None);
    }

    let mut entries = Vec::with_capacity(todo_events.len());
    let mut previous: Option<EventState> = None;
    for event in &todo_events {
        let state = EventState::from_event(event);
        let changed = changed_fields(previous.as_ref(), &state);
        entries.push(HistoryEntry {
            ts: event.ts,
            op: event.op,
            source: event.source,
            time_minutes: event.time_minutes,
            cloned_from: event.cloned_from,
            state: state.clone(),
            changed,
        });
        previous = Some(state);
    }
    let current = entries.last().expect("non-empty").state.clone();
    let deleted = entries.last().expect("non-empty").op == ChangeOp::Deleted;
    let metrics = metrics_for(&todo_events);
    Ok(Some(HistoryView {
        id: todo_id,
        deleted,
        current,
        events: entries,
        metrics,
    }))
}

fn end_of_planned_day_ms(date: &str) -> Option<i64> {
    let date = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    let local = date.and_hms_opt(23, 59, 59)?;
    mexico_city_offset()
        .from_local_datetime(&local)
        .single()
        .map(|datetime| datetime.timestamp_millis())
}

fn metrics_for(events: &[&ChangeEvent]) -> TaskMetrics {
    let baseline_origin = events
        .first()
        .map(|event| event.op == ChangeOp::Baseline)
        .unwrap_or(false);
    let reopenings = events
        .iter()
        .filter(|event| event.op == ChangeOp::Reopened)
        .count();
    let created = events
        .iter()
        .find(|event| event.op == ChangeOp::Created)
        .copied();
    let completions: Vec<&ChangeEvent> = events
        .iter()
        .filter(|event| event.op == ChangeOp::Completed)
        .copied()
        .collect();
    let first_completion = completions.first().copied();
    let final_completion = completions.last().copied();

    let reported_minutes = final_completion.map(|event| event.time_minutes);

    let (lead_time_ms, active_time_ms) = match created {
        Some(created) if !baseline_origin => {
            let lead = final_completion.map(|completed| completed.ts - created.ts);
            let active = active_time(created, events);
            (lead, active)
        }
        _ => (None, None),
    };

    let lateness_ms = first_completion.and_then(|completed| {
        end_of_planned_day_ms(&completed.date).map(|end_of_day| completed.ts - end_of_day)
    });

    TaskMetrics {
        baseline_origin,
        lead_time_ms,
        active_time_ms,
        reopenings,
        lateness_ms,
        reported_minutes,
    }
}

/// Wall-clock time the task was open before its first completion, excluding
/// any later reopened gaps. `lead_time` deliberately spans from creation to
/// final completion and therefore includes reopened gaps.
fn active_time(created: &ChangeEvent, events: &[&ChangeEvent]) -> Option<i64> {
    let mut started = false;
    let mut open_since = created.ts;
    let mut active = 0_i64;
    let mut in_reopened_gap = false;
    let mut completed_once = false;
    for event in events {
        if event.ts < created.ts {
            continue;
        }
        match event.op {
            ChangeOp::Created => {
                started = true;
                open_since = event.ts;
            }
            ChangeOp::Completed => {
                if started && !completed_once {
                    active += (event.ts - open_since).max(0);
                    completed_once = true;
                } else if started && !in_reopened_gap {
                    active += (event.ts - open_since).max(0);
                }
                in_reopened_gap = false;
                started = false;
            }
            ChangeOp::Reopened => {
                in_reopened_gap = true;
                started = true;
                open_since = event.ts;
            }
            _ => {}
        }
    }
    if completed_once { Some(active) } else { None }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CycleTimeStats {
    pub count: usize,
    pub baseline_origin: usize,
    pub median_lead_time_ms: Option<f64>,
    pub mean_lead_time_ms: Option<f64>,
    pub median_lateness_ms: Option<f64>,
    pub total_reopenings: usize,
    pub total_reported_minutes: u64,
    pub median_reported_minutes: Option<f64>,
    pub mean_reported_minutes: Option<f64>,
}

fn median(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let length = sorted.len();
    if length % 2 == 1 {
        Some(sorted[length / 2])
    } else {
        Some((sorted[length / 2 - 1] + sorted[length / 2]) / 2.0)
    }
}

fn mean(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    Some(values.iter().sum::<f64>() / values.len() as f64)
}

fn ts_local_date(ts_ms: i64) -> Option<NaiveDate> {
    DateTime::from_timestamp_millis(ts_ms)
        .map(|utc| utc.with_timezone(&mexico_city_offset()))
        .map(|local| local.date_naive())
}

/// Aggregate cycle-time statistics over tasks whose first completion falls in
/// `from..=to` (dates interpreted in America/Mexico_City). Empty input returns
/// zero counts and `None` medians/means, not an error.
pub fn cycle_times(
    events: &[ChangeEvent],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<CycleTimeStats, HistoryError> {
    validate_events(events)?;
    let deduped = dedupe_baseline(events);

    // Group by todo_id in first-seen order.
    let mut order: Vec<u64> = Vec::new();
    let mut grouped: std::collections::HashMap<u64, Vec<&ChangeEvent>> =
        std::collections::HashMap::new();
    for event in deduped {
        grouped
            .entry(event.todo_id)
            .or_insert_with(|| {
                order.push(event.todo_id);
                Vec::new()
            })
            .push(event);
    }

    let mut count = 0_usize;
    let mut baseline_origin = 0_usize;
    let mut leads = Vec::new();
    let mut latenesses = Vec::new();
    let mut total_reopenings = 0_usize;
    let mut reported = Vec::new();
    let mut total_reported_minutes = 0_u64;

    for todo_id in order {
        let todo_events = &grouped[&todo_id];
        let metrics = metrics_for(todo_events);
        let Some(first_completion) = todo_events
            .iter()
            .find(|event| event.op == ChangeOp::Completed)
        else {
            continue;
        };
        let Some(completed_date) = ts_local_date(first_completion.ts) else {
            continue;
        };
        if completed_date < from || completed_date > to {
            continue;
        }
        count += 1;
        if metrics.baseline_origin {
            baseline_origin += 1;
        }
        if let Some(lead) = metrics.lead_time_ms {
            leads.push(lead as f64);
        }
        if let Some(lateness) = metrics.lateness_ms {
            latenesses.push(lateness as f64);
        }
        total_reopenings += metrics.reopenings;
        if let Some(minutes) = metrics.reported_minutes {
            reported.push(minutes as f64);
            total_reported_minutes += minutes as u64;
        }
    }

    Ok(CycleTimeStats {
        count,
        baseline_origin,
        median_lead_time_ms: median(&leads),
        mean_lead_time_ms: mean(&leads),
        median_lateness_ms: median(&latenesses),
        total_reopenings,
        total_reported_minutes,
        median_reported_minutes: median(&reported),
        mean_reported_minutes: mean(&reported),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(
        ts: i64,
        op: ChangeOp,
        id: u64,
        date: &str,
        todo: &str,
        is_done: bool,
        minutes: u32,
    ) -> ChangeEvent {
        ChangeEvent::new(
            ts,
            op,
            id,
            date,
            1,
            todo,
            "Work",
            is_done,
            minutes,
            None,
            ChangeSource::App,
        )
        .unwrap()
    }

    fn date(value: &str) -> NaiveDate {
        NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn history_returns_ordered_transitions_with_changed_fields() {
        let events = vec![
            event(1_000, ChangeOp::Created, 7, "2026-12-16", "Task", false, 0),
            event(
                2_000,
                ChangeOp::Updated,
                7,
                "2026-12-16",
                "Renamed",
                false,
                0,
            ),
            event(
                3_000,
                ChangeOp::Updated,
                7,
                "2026-12-16",
                "Renamed",
                false,
                45,
            ),
            event(
                4_000,
                ChangeOp::Completed,
                7,
                "2026-12-16",
                "Renamed",
                true,
                45,
            ),
        ];
        let history = history_for(&events, 7).unwrap().unwrap();
        assert_eq!(history.events.len(), 4);
        assert_eq!(history.events[0].changed, STATE_FIELDS.to_vec());
        assert_eq!(history.events[1].changed, vec!["todo"]);
        assert_eq!(history.events[2].changed, vec!["time_minutes"]);
        assert_eq!(history.events[3].changed, vec!["is_done"]);
        assert_eq!(history.current.time_minutes, 45);
        assert!(!history.deleted);
        assert_eq!(history.metrics.lead_time_ms, Some(3_000));
        assert_eq!(history.metrics.active_time_ms, Some(3_000));
        assert_eq!(history.metrics.reported_minutes, Some(45));
        assert!(history_for(&events, 99).unwrap().is_none());
    }

    #[test]
    fn history_marks_deleted_status_and_last_minutes() {
        let events = vec![
            event(1_000, ChangeOp::Created, 1, "2026-12-16", "Task", false, 30),
            event(2_000, ChangeOp::Deleted, 1, "2026-12-16", "Task", false, 30),
        ];
        let history = history_for(&events, 1).unwrap().unwrap();
        assert!(history.deleted);
        assert_eq!(history.current.time_minutes, 30);
        assert_eq!(history.events.last().unwrap().op, ChangeOp::Deleted);
    }

    #[test]
    fn cycle_time_simple_reopen_active_lateness_and_reported_minutes() {
        let day_end = end_of_planned_day_ms("2026-12-16").unwrap();
        let created = day_end - 3_600_000; // 1 hour before end of planned day
        let events = vec![
            event(
                created,
                ChangeOp::Created,
                1,
                "2026-12-16",
                "Task",
                false,
                0,
            ),
            event(
                created + 600_000,
                ChangeOp::Completed,
                1,
                "2026-12-16",
                "Task",
                true,
                45,
            ),
            event(
                created + 1_200_000,
                ChangeOp::Reopened,
                1,
                "2026-12-16",
                "Task",
                false,
                45,
            ),
            event(
                created + 1_800_000,
                ChangeOp::Completed,
                1,
                "2026-12-16",
                "Task",
                true,
                45,
            ),
        ];
        let history = history_for(&events, 1).unwrap().unwrap();
        let metrics = &history.metrics;
        // Reopen gap is included in lead_time (final completion - created)
        // and excluded from active_time (the first open interval only).
        assert_eq!(metrics.lead_time_ms, Some(1_800_000));
        assert_eq!(metrics.active_time_ms, Some(600_000));
        assert_eq!(metrics.reopenings, 1);
        // Completed 1 hour before the planned day ended -> negative lateness.
        assert_eq!(metrics.lateness_ms, Some(-3_000_000));
        assert_eq!(metrics.reported_minutes, Some(45));
    }

    #[test]
    fn lateness_is_positive_days_after_the_planned_date() {
        let day_end = end_of_planned_day_ms("2026-12-16").unwrap();
        let completed_at = day_end + 2 * 86_400_000;
        let events = vec![
            event(
                completed_at - 1000,
                ChangeOp::Created,
                1,
                "2026-12-16",
                "Task",
                false,
                0,
            ),
            event(
                completed_at,
                ChangeOp::Completed,
                1,
                "2026-12-16",
                "Task",
                true,
                10,
            ),
        ];
        let metrics = history_for(&events, 1).unwrap().unwrap().metrics;
        assert_eq!(metrics.lateness_ms, Some(2 * 86_400_000));
        assert_eq!(metrics.reported_minutes, Some(10));
    }

    #[test]
    fn baseline_origin_is_excluded_from_lead_and_active_but_keeps_lateness_and_minutes() {
        let base_ts = mexico_city_offset()
            .with_ymd_and_hms(2026, 12, 16, 12, 0, 0)
            .single()
            .unwrap()
            .timestamp_millis();
        let events = vec![
            event(
                base_ts,
                ChangeOp::Baseline,
                5,
                "2026-12-16",
                "Legacy",
                false,
                45,
            ),
            // Duplicate baseline from a simulated crash re-run.
            event(
                base_ts,
                ChangeOp::Baseline,
                5,
                "2026-12-16",
                "Legacy",
                false,
                45,
            ),
            event(
                base_ts + 600_000,
                ChangeOp::Completed,
                5,
                "2026-12-16",
                "Legacy",
                true,
                60,
            ),
        ];
        let history = history_for(&events, 5).unwrap().unwrap();
        assert_eq!(history.events.len(), 2, "duplicate baseline deduped");
        assert!(history.metrics.baseline_origin);
        assert_eq!(history.metrics.lead_time_ms, None);
        assert_eq!(history.metrics.active_time_ms, None);
        assert!(history.metrics.lateness_ms.is_some());
        assert_eq!(history.metrics.reported_minutes, Some(60));

        let completed_date = date("2026-12-16");
        let stats = cycle_times(&events, completed_date, completed_date).unwrap();
        assert_eq!(stats.count, 1);
        assert_eq!(stats.baseline_origin, 1);
        assert_eq!(stats.median_lead_time_ms, None);
        assert_eq!(stats.mean_lead_time_ms, None);
        assert_eq!(stats.total_reported_minutes, 60);
    }

    #[test]
    fn aggregate_statistics_use_headline_median_and_even_count_average() {
        let day_end = end_of_planned_day_ms("2026-12-16").unwrap();
        let events = vec![
            event(
                day_end - 100_000,
                ChangeOp::Created,
                1,
                "2026-12-16",
                "A",
                false,
                0,
            ),
            event(
                day_end - 40_000,
                ChangeOp::Completed,
                1,
                "2026-12-16",
                "A",
                true,
                30,
            ),
            event(
                day_end - 200_000,
                ChangeOp::Created,
                2,
                "2026-12-16",
                "B",
                false,
                0,
            ),
            event(
                day_end - 100_000,
                ChangeOp::Completed,
                2,
                "2026-12-16",
                "B",
                true,
                50,
            ),
            event(
                day_end - 50_000,
                ChangeOp::Created,
                3,
                "2026-12-16",
                "C",
                false,
                0,
            ),
            event(
                day_end - 10_000,
                ChangeOp::Completed,
                3,
                "2026-12-16",
                "C",
                true,
                60,
            ),
            event(
                day_end - 100_000,
                ChangeOp::Created,
                4,
                "2026-12-16",
                "D",
                false,
                0,
            ),
            event(
                day_end - 20_000,
                ChangeOp::Completed,
                4,
                "2026-12-16",
                "D",
                true,
                90,
            ),
        ];
        let stats = cycle_times(&events, date("2026-12-16"), date("2026-12-16")).unwrap();
        assert_eq!(stats.count, 4);
        assert_eq!(stats.baseline_origin, 0);
        // Leads: 60s, 100s, 40s, 80s -> sorted 40,60,80,100 -> median 70s.
        assert_eq!(stats.median_lead_time_ms, Some(70_000.0));
        assert_eq!(stats.mean_lead_time_ms, Some(70_000.0));
        assert_eq!(stats.total_reported_minutes, 230);
        // Reported: 30,50,60,90 -> median 55, mean 57.5.
        assert_eq!(stats.median_reported_minutes, Some(55.0));
        assert_eq!(stats.mean_reported_minutes, Some(57.5));
        assert!(stats.median_lateness_ms.is_some());
    }

    #[test]
    fn aggregate_empty_range_returns_zeros_not_an_error() {
        let stats = cycle_times(&[], date("2026-12-16"), date("2026-12-16")).unwrap();
        assert_eq!(stats.count, 0);
        assert_eq!(stats.baseline_origin, 0);
        assert_eq!(stats.median_lead_time_ms, None);
        assert_eq!(stats.total_reopenings, 0);
        assert_eq!(stats.total_reported_minutes, 0);
        assert_eq!(stats.median_reported_minutes, None);
    }

    #[test]
    fn invalid_time_minutes_is_a_validation_error_on_both_read_paths() {
        let mut bad = event(1, ChangeOp::Updated, 1, "2026-12-16", "Task", false, 45);
        bad.time_minutes = 10081;
        assert_eq!(
            history_for(&[bad.clone()], 1),
            Err(HistoryError::InvalidEvent)
        );
        assert_eq!(
            cycle_times(&[bad], date("2026-12-16"), date("2026-12-16")),
            Err(HistoryError::InvalidEvent)
        );
    }
}
