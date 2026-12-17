//! CDC change event model (018-02).
//!
//! An event is stored as a flat map of string fields in the `todo:changes`
//! Redis Stream, with no JSON payload and no serde dependency.
//!
//! `time_minutes` is the canonical self-reported whole-minute duration from
//! feature 017 and is the only time-tracking field in an event. Unlike the
//! tolerant TODO read path (missing/malformed -> `0`), event construction and
//! parsing are strict: only a base-10 whole integer in `0..=10080` is accepted,
//! and a missing, negative, fractional, non-numeric, or over-cap value is a
//! validation error. Never clamp or default it here. The 018-05 read model
//! consumes this field as elapsed effort (`reported_minutes`); wall-clock
//! metrics are derived from `ts` and are not stored as event fields.

use crate::models::todo::MAX_TIME_MINUTES;

/// Current (and only supported) event schema version.
pub const EVENT_VERSION: u32 = 1;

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
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Updated => "updated",
            Self::Completed => "completed",
            Self::Reopened => "reopened",
            Self::Deleted => "deleted",
            Self::Baseline => "baseline",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "created" => Some(Self::Created),
            "updated" => Some(Self::Updated),
            "completed" => Some(Self::Completed),
            "reopened" => Some(Self::Reopened),
            "deleted" => Some(Self::Deleted),
            "baseline" => Some(Self::Baseline),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeSource {
    App,
    Clone,
    Import,
}

impl ChangeSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Clone => "clone",
            Self::Import => "import",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "app" => Some(Self::App),
            "clone" => Some(Self::Clone),
            "import" => Some(Self::Import),
            _ => None,
        }
    }
}

/// Full after-state of one TODO at the moment of a change.
///
/// The before-state is the previous event's after-state for the same
/// `todo_id`; events never carry a before-state of their own. `deleted` events
/// carry the last known state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeEvent {
    pub version: u32,
    pub ts: i64,
    pub op: ChangeOp,
    pub todo_id: u64,
    pub date: String,
    pub priority: u32,
    pub todo: String,
    pub category: String,
    pub is_done: bool,
    /// Canonical whole minutes (`0..=10080`), required and validated.
    pub time_minutes: u32,
    /// Source todo_id for `created` events produced by clone; `None` otherwise.
    pub cloned_from: Option<u64>,
    pub source: ChangeSource,
}

impl ChangeEvent {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ts: i64,
        op: ChangeOp,
        todo_id: u64,
        date: &str,
        priority: u32,
        todo: &str,
        category: &str,
        is_done: bool,
        time_minutes: u32,
        cloned_from: Option<u64>,
        source: ChangeSource,
    ) -> Result<Self, String> {
        validate_minutes_value(time_minutes)?;
        Ok(Self {
            version: EVENT_VERSION,
            ts,
            op,
            todo_id,
            date: date.to_string(),
            priority,
            todo: todo.to_string(),
            category: category.to_string(),
            is_done,
            time_minutes,
            cloned_from,
            source,
        })
    }

    /// Re-validate a possibly mutated event before it is written or consumed.
    pub fn validate(&self) -> Result<(), String> {
        if self.version != EVENT_VERSION {
            return Err(format!("unsupported change event version {}", self.version));
        }
        validate_minutes_value(self.time_minutes)?;
        if self.priority == 0 {
            return Err("event priority must be a positive integer".to_string());
        }
        Ok(())
    }

    /// Flat stream field map in the schema v1 order.
    pub fn to_fields(&self) -> Vec<(String, String)> {
        vec![
            ("v".to_string(), self.version.to_string()),
            ("ts".to_string(), self.ts.to_string()),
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

    /// Parse and strictly validate a stream entry's field map.
    pub fn from_fields(fields: &[(String, String)]) -> Result<Self, String> {
        let required = |name: &str| -> Result<String, String> {
            fields
                .iter()
                .find(|(field, _)| field == name)
                .map(|(_, value)| value.clone())
                .ok_or_else(|| format!("missing change event field '{name}'"))
        };

        let version_raw = required("v")?;
        let version: u32 = version_raw
            .parse()
            .map_err(|_| format!("invalid event version '{version_raw}'"))?;
        if version != EVENT_VERSION {
            return Err(format!("unsupported change event version {version}"));
        }

        let ts_raw = required("ts")?;
        let ts: i64 = ts_raw
            .parse()
            .map_err(|_| format!("invalid event timestamp '{ts_raw}'"))?;

        let op_raw = required("op")?;
        let op = ChangeOp::parse(&op_raw).ok_or_else(|| format!("unknown event op '{op_raw}'"))?;

        let todo_id_raw = required("todo_id")?;
        let todo_id: u64 = todo_id_raw
            .parse()
            .map_err(|_| format!("invalid todo_id '{todo_id_raw}'"))?;

        let date = required("date")?;

        let priority_raw = required("priority")?;
        let priority: u32 = priority_raw
            .parse()
            .map_err(|_| format!("invalid event priority '{priority_raw}'"))?;
        if priority == 0 {
            return Err("event priority must be a positive integer".to_string());
        }

        let todo = required("todo")?;
        let category = required("category")?;

        let is_done_raw = required("is_done")?;
        let is_done = match is_done_raw.as_str() {
            "true" => true,
            "false" => false,
            _ => return Err(format!("invalid is_done value '{is_done_raw}'")),
        };

        let minutes_raw = required("time_minutes")?;
        let time_minutes = parse_strict_minutes(&minutes_raw)?;

        let cloned_from_raw = required("cloned_from")?;
        let cloned_from = if cloned_from_raw.is_empty() {
            None
        } else {
            Some(
                cloned_from_raw
                    .parse::<u64>()
                    .map_err(|_| format!("invalid cloned_from '{cloned_from_raw}'"))?,
            )
        };

        let source_raw = required("source")?;
        let source = ChangeSource::parse(&source_raw)
            .ok_or_else(|| format!("unknown event source '{source_raw}'"))?;

        let event = Self {
            version,
            ts,
            op,
            todo_id,
            date,
            priority,
            todo,
            category,
            is_done,
            time_minutes,
            cloned_from,
            source,
        };
        event.validate()?;
        Ok(event)
    }
}

/// Strict `time_minutes` validation for CDC: base-10 whole integer in cap.
pub fn parse_strict_minutes(raw: &str) -> Result<u32, String> {
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("invalid time_minutes '{raw}'; expected 0..=10080"));
    }
    let value: u32 = raw
        .parse()
        .map_err(|_| format!("invalid time_minutes '{raw}'; expected 0..=10080"))?;
    validate_minutes_value(value)?;
    Ok(value)
}

fn validate_minutes_value(value: u32) -> Result<(), String> {
    if value > MAX_TIME_MINUTES {
        return Err(format!(
            "invalid time_minutes '{value}'; expected 0..={MAX_TIME_MINUTES}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_event(op: ChangeOp, minutes: u32) -> ChangeEvent {
        ChangeEvent::new(
            1_700_000_000_123,
            op,
            42,
            "2026-12-16",
            3,
            "Revisar \"plan\" — mañana",
            "Work",
            op == ChangeOp::Completed,
            minutes,
            if op == ChangeOp::Created {
                Some(7)
            } else {
                None
            },
            if op == ChangeOp::Created {
                ChangeSource::Clone
            } else {
                ChangeSource::App
            },
        )
        .unwrap()
    }

    #[test]
    fn round_trips_every_op_with_empty_and_unicode_fields() {
        for op in [
            ChangeOp::Created,
            ChangeOp::Updated,
            ChangeOp::Completed,
            ChangeOp::Reopened,
            ChangeOp::Deleted,
            ChangeOp::Baseline,
        ] {
            for minutes in [0, 45] {
                let event = sample_event(op, minutes);
                let fields = event.to_fields();
                let parsed = ChangeEvent::from_fields(&fields).unwrap();
                assert_eq!(parsed, event, "{op:?} {minutes}");
                assert_eq!(parsed.time_minutes, minutes);
            }
        }

        // Empty category and empty cloned_from round-trip losslessly.
        let event = ChangeEvent::new(
            10,
            ChangeOp::Updated,
            9,
            "2026-12-16",
            1,
            "Plain",
            "",
            false,
            0,
            None,
            ChangeSource::Import,
        )
        .unwrap();
        assert_eq!(ChangeEvent::from_fields(&event.to_fields()).unwrap(), event);
    }

    #[test]
    fn serialized_events_never_contain_duplicate_time_fields() {
        let event = sample_event(ChangeOp::Updated, 45);
        let fields = event.to_fields();
        for forbidden in ["hours", "minutes", "duration", "elapsed", "active_time"] {
            assert!(
                !fields.iter().any(|(field, _)| field == forbidden),
                "unexpected field {forbidden}"
            );
        }
        assert!(fields.iter().any(|(field, _)| field == "time_minutes"));
    }

    #[test]
    fn rejects_missing_negative_fractional_text_and_over_cap_minutes() {
        for raw in ["", "-5", "1.5", "abc", "10081", "+5", " 5"] {
            assert!(parse_strict_minutes(raw).is_err(), "{raw:?}");
        }
        assert_eq!(parse_strict_minutes("0").unwrap(), 0);
        assert_eq!(parse_strict_minutes("45").unwrap(), 45);
        assert_eq!(parse_strict_minutes("10080").unwrap(), 10080);

        let base = sample_event(ChangeOp::Updated, 45).to_fields();
        for (label, fields) in [
            (
                "missing",
                base.iter()
                    .filter(|(field, _)| field != "time_minutes")
                    .cloned()
                    .collect::<Vec<_>>(),
            ),
            ("negative", replace_field(&base, "time_minutes", "-5")),
            ("fractional", replace_field(&base, "time_minutes", "1.5")),
            ("text", replace_field(&base, "time_minutes", "abc")),
            ("over-cap", replace_field(&base, "time_minutes", "10081")),
        ] {
            assert!(ChangeEvent::from_fields(&fields).is_err(), "{label}");
        }
    }

    #[test]
    fn rejects_unknown_op_wrong_version_and_bad_typed_fields() {
        let base = sample_event(ChangeOp::Updated, 45).to_fields();
        assert!(ChangeEvent::from_fields(&replace_field(&base, "op", "bogus")).is_err());
        assert!(ChangeEvent::from_fields(&replace_field(&base, "v", "2")).is_err());
        assert!(ChangeEvent::from_fields(&replace_field(&base, "ts", "nope")).is_err());
        assert!(ChangeEvent::from_fields(&replace_field(&base, "todo_id", "nope")).is_err());
        assert!(ChangeEvent::from_fields(&replace_field(&base, "priority", "0")).is_err());
        assert!(ChangeEvent::from_fields(&replace_field(&base, "is_done", "yes")).is_err());
        assert!(ChangeEvent::from_fields(&replace_field(&base, "source", "web")).is_err());
        assert!(ChangeEvent::from_fields(&replace_field(&base, "cloned_from", "x")).is_err());

        let missing_op: Vec<_> = base
            .iter()
            .filter(|(field, _)| field != "op")
            .cloned()
            .collect();
        assert!(ChangeEvent::from_fields(&missing_op).is_err());
    }

    #[test]
    fn constructor_rejects_over_cap_minutes() {
        assert!(
            ChangeEvent::new(
                1,
                ChangeOp::Updated,
                1,
                "2026-12-16",
                1,
                "x",
                "",
                false,
                10081,
                None,
                ChangeSource::App
            )
            .is_err()
        );
    }

    fn replace_field(
        fields: &[(String, String)],
        name: &str,
        value: &str,
    ) -> Vec<(String, String)> {
        fields
            .iter()
            .map(|(field, current)| {
                if field == name {
                    (field.clone(), value.to_string())
                } else {
                    (field.clone(), current.clone())
                }
            })
            .collect()
    }
}
