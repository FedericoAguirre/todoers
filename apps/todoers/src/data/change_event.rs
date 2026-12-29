//! Change event model for feature 018 (CDC).
//!
//! Every TODO change is recorded as one flat-field entry in the Redis Stream
//! `todo:changes`. Events carry the full **after-state** only; the
//! before-state of an event is the after-state of the previous event for the
//! same `todo_id`.
//!
//! `time_minutes` is the canonical, only time-tracking value in the event
//! (features 017/018): the self-reported whole minutes dedicated to the task,
//! an integer in `0..=10080`, always present. Construction and parsing reject
//! a missing, negative, fractional, non-numeric, or over-cap value with a
//! validation error — never a clamp, never a silent `0`. This strictness is
//! deliberate and must not be "fixed" into the TODO read path's tolerant
//! missing/malformed -> `0` parsing, which exists only so legacy hashes load.
//! No `hours`, `minutes`, `duration`, `elapsed`, or `active_time` field may
//! be added to the event; wall-clock metrics are derived by the read model
//! (018-05), never stored.

use std::fmt;

use crate::models::todo::{MAX_TIME_MINUTES, Todo};

/// What happened to a TODO, classified by state diff in the decorator (018-03).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeOp {
    Created,
    Updated,
    Completed,
    Reopened,
    Deleted,
    Baseline,
}

impl ChangeOp {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Updated => "updated",
            Self::Completed => "completed",
            Self::Reopened => "reopened",
            Self::Deleted => "deleted",
            Self::Baseline => "baseline",
        }
    }

    fn parse(raw: &str) -> Result<Self, ChangeLogError> {
        match raw {
            "created" => Ok(Self::Created),
            "updated" => Ok(Self::Updated),
            "completed" => Ok(Self::Completed),
            "reopened" => Ok(Self::Reopened),
            "deleted" => Ok(Self::Deleted),
            "baseline" => Ok(Self::Baseline),
            other => Err(ChangeLogError::InvalidEvent(format!(
                "unknown change op: {other}"
            ))),
        }
    }
}

/// Where a write came from. Clone/import intent cannot be inferred from a
/// state diff, so it travels through `save_many_tagged` (018-03).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeSource {
    App,
    Clone,
    Import,
}

impl ChangeSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Clone => "clone",
            Self::Import => "import",
        }
    }

    fn parse(raw: &str) -> Result<Self, ChangeLogError> {
        match raw {
            "app" => Ok(Self::App),
            "clone" => Ok(Self::Clone),
            "import" => Ok(Self::Import),
            other => Err(ChangeLogError::InvalidEvent(format!(
                "unknown change source: {other}"
            ))),
        }
    }
}

/// Failure reading or validating the change log. `InvalidEvent` is a data
/// problem in the stream (read endpoints answer 422); `Backend` is a store
/// failure (503). The two must never be conflated into zeros.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeLogError {
    InvalidEvent(String),
    Backend(String),
}

impl fmt::Display for ChangeLogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidEvent(message) => write!(f, "invalid change event: {message}"),
            Self::Backend(message) => write!(f, "change log unavailable: {message}"),
        }
    }
}

impl std::error::Error for ChangeLogError {}

/// One recorded TODO change: flat stream fields, schema version 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeEvent {
    /// Server-generated timestamp, epoch milliseconds UTC. The stream entry
    /// ID Redis assigns also gives total order; consumers order by entry ID
    /// (stream order) and measure durations by `ts_ms`.
    pub ts_ms: i64,
    pub op: ChangeOp,
    pub todo_id: u64,
    pub date: String,
    pub priority: u32,
    pub todo: String,
    pub category: String,
    pub is_done: bool,
    /// Self-reported whole minutes after the change (`0..=10080`), always
    /// present. The only time-tracking value in the event.
    pub time_minutes: u32,
    /// Source `todo_id` when `op=created` via clone; `None` otherwise.
    pub cloned_from: Option<u64>,
    pub source: ChangeSource,
}

impl ChangeEvent {
    /// Build an event from a TODO's after-state. Fails when the TODO has no
    /// stable id yet or its `time_minutes` is out of range, so an invalid
    /// event can never reach the stream.
    pub fn from_todo(
        op: ChangeOp,
        todo: &Todo,
        ts_ms: i64,
        source: ChangeSource,
        cloned_from: Option<u64>,
    ) -> Result<Self, String> {
        let todo_id = todo
            .id
            .ok_or_else(|| "cannot record a change event without a stable id".to_string())?;
        validate_time_minutes(todo.time_minutes)?;
        Ok(Self {
            ts_ms,
            op,
            todo_id,
            date: todo.date.clone(),
            priority: todo.priority,
            todo: todo.todo.clone(),
            category: todo.category.clone(),
            is_done: todo.is_done,
            time_minutes: todo.time_minutes,
            cloned_from,
            source,
        })
    }

    /// Flat stream field map, schema v1. `cloned_from` serializes as the
    /// empty string when absent so every entry has the same shape.
    pub fn to_fields(&self) -> Vec<(String, String)> {
        vec![
            ("v".to_string(), "1".to_string()),
            ("ts".to_string(), self.ts_ms.to_string()),
            ("op".to_string(), self.op.as_str().to_string()),
            ("todo_id".to_string(), self.todo_id.to_string()),
            ("date".to_string(), self.date.clone()),
            ("priority".to_string(), self.priority.to_string()),
            ("todo".to_string(), self.todo.clone()),
            ("category".to_string(), self.category.clone()),
            ("is_done".to_string(), self.is_done.to_string()),
            ("time_minutes".to_string(), self.time_minutes.to_string()),
            (
                "cloned_from".to_string(),
                self.cloned_from
                    .map(|id| id.to_string())
                    .unwrap_or_default(),
            ),
            ("source".to_string(), self.source.as_str().to_string()),
        ]
    }

    /// Parse one stream entry. Strict by design (see module docs): unknown
    /// op, a `v` other than `1`, a missing required field, or a
    /// missing/invalid `time_minutes` is an `InvalidEvent` error, never a
    /// panic and never a silently defaulted event.
    pub fn from_fields(fields: &[(String, String)]) -> Result<Self, ChangeLogError> {
        let get = |name: &str| -> Option<&str> {
            fields
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        let required = |name: &str| -> Result<&str, ChangeLogError> {
            get(name).ok_or_else(|| ChangeLogError::InvalidEvent(format!("missing field: {name}")))
        };

        if required("v")? != "1" {
            return Err(ChangeLogError::InvalidEvent(format!(
                "unsupported event version: {}",
                required("v")?
            )));
        }
        let ts_ms: i64 = required("ts")?.trim().parse().map_err(|_| {
            ChangeLogError::InvalidEvent("ts is not an epoch-millisecond integer".to_string())
        })?;
        let op = ChangeOp::parse(required("op")?)?;
        let todo_id: u64 = required("todo_id")?.trim().parse().map_err(|_| {
            ChangeLogError::InvalidEvent("todo_id is not a positive integer".to_string())
        })?;
        if todo_id == 0 {
            return Err(ChangeLogError::InvalidEvent(
                "todo_id is not a positive integer".to_string(),
            ));
        }
        let priority: u32 = required("priority")?.trim().parse().map_err(|_| {
            ChangeLogError::InvalidEvent("priority is not a positive integer".to_string())
        })?;
        let is_done: bool = required("is_done")?
            .trim()
            .parse()
            .map_err(|_| ChangeLogError::InvalidEvent("is_done is not a boolean".to_string()))?;
        let time_minutes =
            parse_time_minutes_strict(get("time_minutes")).map_err(ChangeLogError::InvalidEvent)?;
        let cloned_from = match get("cloned_from") {
            None | Some("") => None,
            Some(raw) => Some(raw.trim().parse::<u64>().map_err(|_| {
                ChangeLogError::InvalidEvent("cloned_from is not a positive integer".to_string())
            })?),
        };
        Ok(Self {
            ts_ms,
            op,
            todo_id,
            date: required("date")?.to_string(),
            priority,
            todo: required("todo")?.to_string(),
            category: get("category").unwrap_or_default().to_string(),
            is_done,
            time_minutes,
            cloned_from,
            source: ChangeSource::parse(required("source")?)?,
        })
    }
}

/// The CDC `time_minutes` rule for an already-typed value: whole minutes in
/// `0..=10080`. Out-of-range aborts the write; nothing is clamped.
pub fn validate_time_minutes(value: u32) -> Result<(), String> {
    if value > MAX_TIME_MINUTES {
        return Err(format!(
            "time_minutes must be a whole number of minutes in 0..={MAX_TIME_MINUTES}"
        ));
    }
    Ok(())
}

/// Strict parse of the stored/event `time_minutes` field: base-10 whole
/// integer in `0..=10080` only. Missing, negative, fractional, non-numeric,
/// and over-cap values are validation errors.
pub fn parse_time_minutes_strict(raw: Option<&str>) -> Result<u32, String> {
    let raw = raw.ok_or_else(|| "missing field: time_minutes".to_string())?;
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!(
            "time_minutes must be a whole number of minutes in 0..={MAX_TIME_MINUTES}"
        ));
    }
    let value: u32 = raw.parse().map_err(|_| {
        format!("time_minutes must be a whole number of minutes in 0..={MAX_TIME_MINUTES}")
    })?;
    validate_time_minutes(value)?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(op: ChangeOp, time_minutes: u32) -> ChangeEvent {
        ChangeEvent {
            ts_ms: 1_766_000_000_123,
            op,
            todo_id: 42,
            date: "2026-12-16".to_string(),
            priority: 3,
            todo: "Revisar \"CDC\" — café ☕".to_string(),
            category: "".to_string(),
            is_done: false,
            time_minutes,
            cloned_from: None,
            source: ChangeSource::App,
        }
    }

    #[test]
    fn round_trip_is_lossless_for_every_op() {
        for op in [
            ChangeOp::Created,
            ChangeOp::Updated,
            ChangeOp::Completed,
            ChangeOp::Reopened,
            ChangeOp::Deleted,
            ChangeOp::Baseline,
        ] {
            for minutes in [0, 45] {
                let event = sample(op, minutes);
                let parsed = ChangeEvent::from_fields(&event.to_fields()).unwrap();
                assert_eq!(parsed, event, "{op:?} {minutes}");
            }
        }
    }

    #[test]
    fn cloned_from_round_trips_and_empty_means_none() {
        let mut event = sample(ChangeOp::Created, 0);
        event.source = ChangeSource::Clone;
        event.cloned_from = Some(7);
        let parsed = ChangeEvent::from_fields(&event.to_fields()).unwrap();
        assert_eq!(parsed.cloned_from, Some(7));
        assert_eq!(parsed.source, ChangeSource::Clone);

        let plain = sample(ChangeOp::Created, 0);
        assert!(
            plain
                .to_fields()
                .iter()
                .any(|(field, value)| field == "cloned_from" && value.is_empty())
        );
        assert_eq!(
            ChangeEvent::from_fields(&plain.to_fields())
                .unwrap()
                .cloned_from,
            None
        );
    }

    #[test]
    fn invalid_time_minutes_is_rejected_never_defaulted() {
        for raw in [
            None,
            Some(""),
            Some("-5"),
            Some("1.5"),
            Some("abc"),
            Some("10081"),
        ] {
            assert!(parse_time_minutes_strict(raw).is_err(), "{raw:?}");
        }
        assert_eq!(parse_time_minutes_strict(Some("0")).unwrap(), 0);
        assert_eq!(parse_time_minutes_strict(Some("45")).unwrap(), 45);
        assert_eq!(
            parse_time_minutes_strict(Some("10080")).unwrap(),
            MAX_TIME_MINUTES
        );

        // The same rejection applies through full event parsing.
        let mut fields = sample(ChangeOp::Updated, 45).to_fields();
        fields.retain(|(field, _)| field != "time_minutes");
        assert!(matches!(
            ChangeEvent::from_fields(&fields),
            Err(ChangeLogError::InvalidEvent(_))
        ));
    }

    #[test]
    fn unknown_op_and_wrong_version_fail_parsing() {
        let mut fields = sample(ChangeOp::Created, 0).to_fields();
        for (field, value) in fields.iter_mut() {
            if field == "op" {
                *value = "postponed".to_string();
            }
        }
        assert!(ChangeEvent::from_fields(&fields).is_err());

        let mut fields = sample(ChangeOp::Created, 0).to_fields();
        for (field, value) in fields.iter_mut() {
            if field == "v" {
                *value = "2".to_string();
            }
        }
        assert!(ChangeEvent::from_fields(&fields).is_err());
    }

    #[test]
    fn no_duplicate_time_field_is_ever_serialized() {
        for (field, _) in sample(ChangeOp::Completed, 45).to_fields() {
            assert!(
                !matches!(
                    field.as_str(),
                    "hours" | "minutes" | "duration" | "elapsed" | "active_time"
                ),
                "duplicate time field {field}"
            );
        }
    }

    #[test]
    fn from_todo_requires_id_and_valid_minutes() {
        let mut todo = Todo::new("2026-12-16", "x", 1, false, "").unwrap();
        assert!(
            ChangeEvent::from_todo(ChangeOp::Created, &todo, 0, ChangeSource::App, None).is_err()
        );
        todo.id = Some(1);
        todo.time_minutes = MAX_TIME_MINUTES + 1;
        assert!(
            ChangeEvent::from_todo(ChangeOp::Created, &todo, 0, ChangeSource::App, None).is_err()
        );
        todo.time_minutes = 45;
        let event =
            ChangeEvent::from_todo(ChangeOp::Created, &todo, 0, ChangeSource::App, None).unwrap();
        assert_eq!(event.time_minutes, 45);
    }
}
