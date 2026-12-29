//! History and cycle-time read model (018-05): pure functions over the CDC
//! event list, mirroring `report_service` — no Redis in the math.
//!
//! Wall-clock metrics (`lead_time`, `active_time`, `lateness`) are
//! timestamp-derived and labelled as such; self-reported effort comes only
//! from `reported_minutes`, the `time_minutes` value on the completion
//! event. The two are never mixed: `time_minutes` is the single source of
//! task duration (017/018), and no `hours`/`minutes`/`duration`/`elapsed`
//! alias is read or stored.
//!
//! Read path is a stream scan (`XRANGE` + in-memory grouping), the same
//! posture as `list_all`. Deferred index, with trigger: if the full-stream
//! scan exceeds ~200 ms on the Pi or the stream passes ~50k entries, add a
//! per-TODO sorted set `todo:history:{id}` (score = stream entry ms, member
//! = entry ID) written by the decorator in the same atomic unit, backfilled
//! from the stream. Until then, the scan is the design, not a shortcut.

use std::collections::BTreeMap;

use chrono::{FixedOffset, NaiveDate, TimeZone};

use crate::data::change_event::{ChangeEvent, ChangeLogError, ChangeOp, validate_time_minutes};

/// America/Mexico_City has observed fixed UTC-6 year-round since DST was
/// abolished in 2022. Hardcoding the offset is acceptable for this
/// single-user app; `ts` stays UTC epoch ms everywhere and only the
/// lateness boundary and completion-date windowing convert.
fn mexico_city() -> FixedOffset {
    FixedOffset::west_opt(6 * 3600).expect("UTC-6 is a valid offset")
}

/// One event plus the fields it changed against the previous event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEvent {
    pub event: ChangeEvent,
    pub changed_fields: Vec<&'static str>,
}

/// A TODO's reconstructed history in stream order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskHistory {
    pub todo_id: u64,
    /// `deleted`, `done`, or `pending`, from the last event.
    pub status: &'static str,
    /// Last event's after-state (last known state when deleted).
    pub current: ChangeEvent,
    pub events: Vec<HistoryEvent>,
}

/// Group events by TODO, preserving stream order within each task and
/// deduplicating duplicate `baseline` events by first occurrence (the
/// 018-04 crash-rerun case).
fn group_by_todo(events: &[ChangeEvent]) -> BTreeMap<u64, Vec<ChangeEvent>> {
    let mut grouped: BTreeMap<u64, Vec<ChangeEvent>> = BTreeMap::new();
    for event in events {
        let task = grouped.entry(event.todo_id).or_default();
        if event.op == ChangeOp::Baseline && task.iter().any(|seen| seen.op == ChangeOp::Baseline) {
            continue;
        }
        task.push(event.clone());
    }
    grouped
}

/// Reject a log containing an event with an out-of-range `time_minutes`.
/// Redis parsing is already strict; this guards any other sink so read
/// endpoints answer 422 instead of reporting fabricated durations.
pub fn validate_events(events: &[ChangeEvent]) -> Result<(), ChangeLogError> {
    for event in events {
        validate_time_minutes(event.time_minutes).map_err(ChangeLogError::InvalidEvent)?;
    }
    Ok(())
}

/// Full ordered history for one TODO, or `None` for an unknown id.
pub fn history_for(events: &[ChangeEvent], todo_id: u64) -> Option<TaskHistory> {
    let task = group_by_todo(events).remove(&todo_id)?;
    let current = task.last()?.clone();
    let status = if current.op == ChangeOp::Deleted {
        "deleted"
    } else if current.is_done {
        "done"
    } else {
        "pending"
    };
    let mut history = Vec::with_capacity(task.len());
    let mut previous: Option<&ChangeEvent> = None;
    for event in &task {
        let changed_fields = match previous {
            None => vec![
                "date",
                "priority",
                "todo",
                "category",
                "is_done",
                "time_minutes",
            ],
            Some(prev) => {
                let mut changed = Vec::new();
                if prev.date != event.date {
                    changed.push("date");
                }
                if prev.priority != event.priority {
                    changed.push("priority");
                }
                if prev.todo != event.todo {
                    changed.push("todo");
                }
                if prev.category != event.category {
                    changed.push("category");
                }
                if prev.is_done != event.is_done {
                    changed.push("is_done");
                }
                if prev.time_minutes != event.time_minutes {
                    changed.push("time_minutes");
                }
                changed
            }
        };
        history.push(HistoryEvent {
            event: event.clone(),
            changed_fields,
        });
        previous = Some(event);
    }
    Some(TaskHistory {
        todo_id,
        status,
        current,
        events: history,
    })
}

/// Aggregate cycle-time metrics over tasks completed in a date range.
///
/// `count` is the exact-metric sample: tasks with a real `created` event
/// whose first completion falls in the range. Baseline-origin tasks
/// completed in the range are excluded from lead/active aggregates and
/// reported in `baseline_origin`; their lateness, reopenings, and
/// `reported_minutes` are recorded state, so they still contribute there.
/// Median is the headline statistic; means are reported but task times are
/// heavy-tailed.
#[derive(Clone, Debug, PartialEq)]
pub struct CycleTimes {
    pub count: usize,
    pub median_lead_time_ms: Option<f64>,
    pub mean_lead_time_ms: Option<f64>,
    pub median_active_time_ms: Option<f64>,
    pub median_lateness_ms: Option<f64>,
    pub total_reopenings: usize,
    pub reported_minutes_total: u64,
    pub reported_minutes_median: Option<f64>,
    pub reported_minutes_mean: Option<f64>,
    pub baseline_origin: usize,
}

/// End of the planned date (23:59:59 America/Mexico_City) as epoch ms UTC.
fn end_of_planned_day_ms(date: &str) -> Option<i64> {
    let planned = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    let end = planned
        .and_hms_opt(23, 59, 59)
        .expect("23:59:59 is a valid time");
    mexico_city()
        .from_local_datetime(&end)
        .single()
        .map(|moment| moment.timestamp_millis())
}

/// Mexico City calendar date of an epoch-ms timestamp, for range windowing.
fn completion_date(ts_ms: i64) -> Option<NaiveDate> {
    chrono::DateTime::from_timestamp_millis(ts_ms)
        .map(|moment| moment.with_timezone(&mexico_city()).date_naive())
}

/// Wall-clock sum of not-done intervals from creation to the final
/// completion, excluding reopened gaps. An upper bound at day-granularity
/// planning; never presented as self-reported effort.
fn active_time_ms(task: &[ChangeEvent]) -> Option<i64> {
    let created = task.iter().find(|event| event.op == ChangeOp::Created)?;
    let final_completed = task
        .iter()
        .rev()
        .find(|event| event.op == ChangeOp::Completed)?;
    let mut total = 0_i64;
    let mut cursor = created.ts_ms;
    let mut done = created.is_done;
    for event in task {
        if event.ts_ms <= created.ts_ms || event.ts_ms > final_completed.ts_ms {
            continue;
        }
        if !done {
            total += event.ts_ms - cursor;
        }
        cursor = event.ts_ms;
        done = event.is_done;
    }
    if !done {
        total += final_completed.ts_ms - cursor;
    }
    Some(total)
}

fn median(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).expect("metrics are finite"));
    let middle = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        Some(sorted[middle])
    } else {
        Some((sorted[middle - 1] + sorted[middle]) / 2.0)
    }
}

fn mean(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        None
    } else {
        Some(values.iter().sum::<f64>() / values.len() as f64)
    }
}

/// Compute aggregate metrics for tasks first completed in `[from, to]`
/// (Mexico City dates). An empty range yields zeros with count 0.
pub fn cycle_times(events: &[ChangeEvent], from: NaiveDate, to: NaiveDate) -> CycleTimes {
    let mut lead_times = Vec::new();
    let mut active_times = Vec::new();
    let mut latenesses = Vec::new();
    let mut reported = Vec::new();
    let mut total_reopenings = 0_usize;
    let mut baseline_origin = 0_usize;

    for task in group_by_todo(events).into_values() {
        let Some(first_completed) = task.iter().find(|event| event.op == ChangeOp::Completed)
        else {
            continue;
        };
        let Some(completed_on) = completion_date(first_completed.ts_ms) else {
            continue;
        };
        if completed_on < from || completed_on > to {
            continue;
        }

        // Recorded state, available for every origin.
        reported.push(f64::from(first_completed.time_minutes));
        total_reopenings += task
            .iter()
            .filter(|event| event.op == ChangeOp::Reopened)
            .count();
        if let Some(end_of_day) = end_of_planned_day_ms(&first_completed.date) {
            latenesses.push((first_completed.ts_ms - end_of_day) as f64);
        }

        // Exact wall-clock metrics need a real creation time. Baseline
        // `ts` is migration time and must never pose as creation.
        match task.iter().find(|event| event.op == ChangeOp::Created) {
            Some(created) => {
                lead_times.push((first_completed.ts_ms - created.ts_ms) as f64);
                if let Some(active) = active_time_ms(&task) {
                    active_times.push(active as f64);
                }
            }
            None => baseline_origin += 1,
        }
    }

    CycleTimes {
        count: lead_times.len(),
        median_lead_time_ms: median(&lead_times),
        mean_lead_time_ms: mean(&lead_times),
        median_active_time_ms: median(&active_times),
        median_lateness_ms: median(&latenesses),
        total_reopenings,
        reported_minutes_total: reported.iter().sum::<f64>() as u64,
        reported_minutes_median: median(&reported),
        reported_minutes_mean: mean(&reported),
        baseline_origin,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::change_event::ChangeSource;

    const HOUR: i64 = 3_600_000;
    // 2026-12-16 12:00 America/Mexico_City = 18:00 UTC.
    fn noon_ms() -> i64 {
        chrono::DateTime::parse_from_rfc3339("2026-12-16T18:00:00Z")
            .unwrap()
            .timestamp_millis()
    }

    fn event(op: ChangeOp, ts_ms: i64, is_done: bool, time_minutes: u32) -> ChangeEvent {
        ChangeEvent {
            ts_ms,
            op,
            todo_id: 1,
            date: "2026-12-16".to_string(),
            priority: 1,
            todo: "Task".to_string(),
            category: "Work".to_string(),
            is_done,
            time_minutes,
            cloned_from: None,
            source: ChangeSource::App,
        }
    }

    fn range() -> (NaiveDate, NaiveDate) {
        (
            NaiveDate::parse_from_str("2026-12-01", "%Y-%m-%d").unwrap(),
            NaiveDate::parse_from_str("2026-12-31", "%Y-%m-%d").unwrap(),
        )
    }

    #[test]
    fn simple_create_to_complete_metrics() {
        let events = vec![
            event(ChangeOp::Created, noon_ms(), false, 0),
            event(ChangeOp::Completed, noon_ms() + 2 * HOUR, true, 45),
        ];
        let (from, to) = range();
        let metrics = cycle_times(&events, from, to);
        assert_eq!(metrics.count, 1);
        assert_eq!(metrics.median_lead_time_ms, Some((2 * HOUR) as f64));
        assert_eq!(metrics.median_active_time_ms, Some((2 * HOUR) as f64));
        // Completed at 14:00 local on the planned date: 9:59:59 early.
        assert_eq!(
            metrics.median_lateness_ms,
            Some(-(9 * HOUR + 59 * 60_000 + 59_000) as f64)
        );
        assert_eq!(metrics.reported_minutes_total, 45);
        assert_eq!(metrics.reported_minutes_median, Some(45.0));
        assert_eq!(metrics.baseline_origin, 0);
    }

    #[test]
    fn reopen_gaps_leave_active_but_not_lead() {
        let events = vec![
            event(ChangeOp::Created, noon_ms(), false, 0),
            event(ChangeOp::Completed, noon_ms() + HOUR, true, 30),
            event(ChangeOp::Reopened, noon_ms() + 3 * HOUR, false, 30),
            event(ChangeOp::Completed, noon_ms() + 4 * HOUR, true, 45),
        ];
        let (from, to) = range();
        let metrics = cycle_times(&events, from, to);
        // Lead: creation to first completion.
        assert_eq!(metrics.median_lead_time_ms, Some(HOUR as f64));
        // Active: 1h before first completion + 1h after reopening.
        assert_eq!(metrics.median_active_time_ms, Some((2 * HOUR) as f64));
        assert_eq!(metrics.total_reopenings, 1);
        // Reported effort is the first completion's time_minutes.
        assert_eq!(metrics.reported_minutes_total, 30);
    }

    #[test]
    fn late_completion_has_positive_lateness() {
        let events = vec![
            event(ChangeOp::Created, noon_ms(), false, 0),
            // Two days after the planned date, at noon local.
            event(ChangeOp::Completed, noon_ms() + 48 * HOUR, true, 10),
        ];
        let (from, to) = range();
        let metrics = cycle_times(&events, from, to);
        assert_eq!(metrics.median_lateness_ms, Some((36 * HOUR + 1_000) as f64));
    }

    #[test]
    fn baseline_origin_is_excluded_from_lead_but_keeps_reported() {
        let events = vec![
            event(ChangeOp::Baseline, noon_ms(), false, 20),
            // Duplicate baseline from a crash rerun: deduplicated.
            event(ChangeOp::Baseline, noon_ms() + HOUR, false, 20),
            event(ChangeOp::Completed, noon_ms() + 2 * HOUR, true, 45),
        ];
        let (from, to) = range();
        let metrics = cycle_times(&events, from, to);
        assert_eq!(metrics.count, 0);
        assert_eq!(metrics.baseline_origin, 1);
        assert_eq!(metrics.median_lead_time_ms, None);
        assert_eq!(metrics.reported_minutes_total, 45);

        let history = history_for(&events, 1).unwrap();
        assert_eq!(history.events.len(), 2);
        assert_eq!(history.status, "done");
    }

    #[test]
    fn history_diffs_include_time_minutes() {
        let events = vec![
            event(ChangeOp::Created, noon_ms(), false, 0),
            event(ChangeOp::Updated, noon_ms() + HOUR, false, 45),
            event(ChangeOp::Deleted, noon_ms() + 2 * HOUR, false, 45),
        ];
        let history = history_for(&events, 1).unwrap();
        assert_eq!(history.status, "deleted");
        assert_eq!(history.current.time_minutes, 45);
        assert_eq!(history.events[1].changed_fields, vec!["time_minutes"]);
        assert!(history_for(&events, 999).is_none());
    }

    #[test]
    fn empty_range_is_zeros_not_an_error() {
        let (from, to) = range();
        let metrics = cycle_times(&[], from, to);
        assert_eq!(metrics.count, 0);
        assert_eq!(metrics.median_lead_time_ms, None);
        assert_eq!(metrics.reported_minutes_total, 0);
    }

    #[test]
    fn invalid_minutes_in_log_is_a_validation_error() {
        let events = vec![event(ChangeOp::Created, noon_ms(), false, 10_081)];
        assert!(matches!(
            validate_events(&events),
            Err(ChangeLogError::InvalidEvent(_))
        ));
    }

    #[test]
    fn median_handles_even_and_odd_counts() {
        assert_eq!(median(&[1.0, 3.0, 2.0]), Some(2.0));
        assert_eq!(median(&[1.0, 2.0, 3.0, 4.0]), Some(2.5));
        assert_eq!(median(&[]), None);
    }
}
