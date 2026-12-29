use chrono::{Datelike, NaiveDate};

/// Sanity cap for self-reported minutes: one week. Not a product limit.
pub const MAX_TIME_MINUTES: u32 = 10080;

/// A single TODO for a specific day, stored as one Redis hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Todo {
    pub date: String,
    pub todo: String,
    pub priority: u32,
    pub is_done: bool,
    pub weekday: u32,
    pub category: String,
    /// Minutes dedicated to the task, self-reported by the user (0 by default).
    pub time_minutes: u32,
    /// Stable identity (018-01): allocated once from `todo:id:seq` when the
    /// TODO first enters the store and never changed afterwards, including
    /// across priority changes and date moves. `None` marks a legacy hash
    /// written before identity existed; the CDC baseline (018-04) backfills it.
    pub id: Option<u64>,
    /// Hash schema version (018-01): always written as `1`; a legacy hash
    /// without the field parses as `0`.
    pub version: u32,
}

impl Todo {
    /// Build a TODO and derive its Monday-based weekday from the date.
    pub fn new(
        date: &str,
        todo: &str,
        priority: u32,
        is_done: bool,
        category: &str,
    ) -> Result<Self, String> {
        let parsed = NaiveDate::parse_from_str(date, "%Y-%m-%d")
            .map_err(|_| "date must be a valid YYYY-MM-DD calendar date".to_string())?;
        if priority == 0 {
            return Err("priority must be a positive integer".to_string());
        }
        Ok(Self {
            date: date.to_string(),
            todo: todo.to_string(),
            priority,
            is_done,
            weekday: parsed.weekday().number_from_monday(),
            category: category.to_string(),
            time_minutes: 0,
            id: None,
            version: 1,
        })
    }

    /// Override the minutes on a freshly built TODO (clamped to the sanity cap).
    pub fn with_minutes(mut self, minutes: u32) -> Self {
        self.time_minutes = minutes.min(MAX_TIME_MINUTES);
        self
    }

    /// Redis key: todo:YYYYMMDD:priority:N
    pub fn key(&self) -> String {
        format!(
            "todo:{}:priority:{}",
            self.date.replace('-', ""),
            self.priority
        )
    }

    pub fn key_for(date: &str, priority: u32) -> String {
        format!("todo:{}:priority:{}", date.replace('-', ""), priority)
    }

    pub fn to_fields(&self) -> Vec<(String, String)> {
        let mut fields = vec![
            ("date".to_string(), self.date.clone()),
            ("todo".to_string(), self.todo.clone()),
            ("priority".to_string(), self.priority.to_string()),
            ("is_done".to_string(), self.is_done.to_string()),
            ("weekday".to_string(), self.weekday.to_string()),
            ("category".to_string(), self.category.clone()),
            // `time_minutes` is the canonical, only time-tracking field
            // (017/018): always written explicitly, including `0`. No
            // `hours`/`minutes`/`duration`/`elapsed` duplicate may be added.
            ("time_minutes".to_string(), self.time_minutes.to_string()),
            // Schema version is always written as 1 from 018-01 onward, even
            // when editing a legacy TODO before the baseline backfill.
            ("version".to_string(), "1".to_string()),
        ];
        if let Some(id) = self.id {
            fields.push(("id".to_string(), id.to_string()));
        }
        fields
    }

    pub fn from_fields(date: &str, priority: u32, fields: &[(String, String)]) -> Option<Self> {
        let get = |name: &str| -> String {
            fields
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
                .unwrap_or_default()
        };
        let stored_date = if get("date").is_empty() {
            date.to_string()
        } else {
            get("date")
        };
        let parsed = NaiveDate::parse_from_str(&stored_date, "%Y-%m-%d").ok()?;
        Some(Self {
            date: stored_date,
            todo: get("todo"),
            priority: get("priority").parse().unwrap_or(priority),
            is_done: get("is_done").parse().unwrap_or(false),
            weekday: get("weekday")
                .parse()
                .unwrap_or_else(|_| parsed.weekday().number_from_monday()),
            category: get("category"),
            time_minutes: parse_minutes(&get("time_minutes")),
            // Tolerant legacy parsing (018-01): missing/malformed id -> None,
            // missing/malformed version -> 0.
            id: get("id").trim().parse::<u64>().ok().filter(|id| *id > 0),
            version: get("version").trim().parse().unwrap_or(0),
        })
    }

    pub fn has_description(&self) -> bool {
        !self.todo.trim().is_empty()
    }
}

/// Tolerant parse for the stored `time_minutes` field: missing or malformed
/// values become `0`, and values above the sanity cap are clamped.
fn parse_minutes(raw: &str) -> u32 {
    raw.trim()
        .parse::<u32>()
        .map(|minutes| minutes.min(MAX_TIME_MINUTES))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekday_is_monday_based() {
        let todo = Todo::new("2026-11-26", "Buy supplies", 1, false, "Shopping").unwrap();
        assert_eq!(todo.weekday, 4);
        assert_eq!(todo.key(), "todo:20261126:priority:1");
    }

    #[test]
    fn rejects_invalid_date_and_zero_priority() {
        assert!(Todo::new("not-a-date", "x", 1, false, "").is_err());
        assert!(Todo::new("2026-11-26", "x", 0, false, "").is_err());
    }

    #[test]
    fn a_new_todo_starts_at_zero_minutes() {
        let todo = Todo::new("2026-11-26", "Buy supplies", 1, false, "").unwrap();
        assert_eq!(todo.time_minutes, 0);
        assert!(
            todo.to_fields()
                .iter()
                .any(|(field, value)| field == "time_minutes" && value == "0")
        );
    }

    #[test]
    fn minutes_round_trip_and_clamp() {
        let todo = Todo::new("2026-11-26", "Buy supplies", 1, false, "")
            .unwrap()
            .with_minutes(45);
        assert_eq!(todo.time_minutes, 45);
        let fields = todo.to_fields();
        assert_eq!(
            Todo::from_fields("2026-11-26", 1, &fields)
                .unwrap()
                .time_minutes,
            45
        );

        let capped = Todo::new("2026-11-26", "Buy supplies", 1, false, "")
            .unwrap()
            .with_minutes(MAX_TIME_MINUTES + 10);
        assert_eq!(capped.time_minutes, MAX_TIME_MINUTES);
    }

    #[test]
    fn missing_or_malformed_minutes_parse_as_zero() {
        let without_field: Vec<(String, String)> = Todo::new("2026-11-26", "x", 1, false, "")
            .unwrap()
            .to_fields()
            .into_iter()
            .filter(|(field, _)| field != "time_minutes")
            .collect();
        assert_eq!(
            Todo::from_fields("2026-11-26", 1, &without_field)
                .unwrap()
                .time_minutes,
            0
        );

        for raw in ["", "abc", "-5", "1.5"] {
            let fields = vec![("time_minutes".to_string(), raw.to_string())];
            assert_eq!(
                Todo::from_fields("2026-11-26", 1, &fields)
                    .unwrap()
                    .time_minutes,
                0,
                "{raw}"
            );
        }
    }

    #[test]
    fn id_and_version_round_trip_with_minutes() {
        let mut todo = Todo::new("2026-11-26", "Buy supplies", 1, false, "")
            .unwrap()
            .with_minutes(45);
        todo.id = Some(42);
        let fields = todo.to_fields();
        assert!(fields.iter().any(|(f, v)| f == "id" && v == "42"));
        assert!(fields.iter().any(|(f, v)| f == "version" && v == "1"));
        let parsed = Todo::from_fields("2026-11-26", 1, &fields).unwrap();
        assert_eq!(parsed.id, Some(42));
        assert_eq!(parsed.version, 1);
        assert_eq!(parsed.time_minutes, 45);
    }

    #[test]
    fn legacy_fields_parse_without_id_or_version() {
        let fields = vec![
            ("date".to_string(), "2026-11-26".to_string()),
            ("todo".to_string(), "Legacy".to_string()),
            ("priority".to_string(), "1".to_string()),
            ("is_done".to_string(), "false".to_string()),
            ("weekday".to_string(), "4".to_string()),
            ("category".to_string(), "".to_string()),
        ];
        let parsed = Todo::from_fields("2026-11-26", 1, &fields).unwrap();
        assert_eq!(parsed.id, None);
        assert_eq!(parsed.version, 0);
        assert_eq!(parsed.time_minutes, 0);
        // Writing it back stamps version=1 but does not invent an id.
        let written = parsed.to_fields();
        assert!(written.iter().any(|(f, v)| f == "version" && v == "1"));
        assert!(!written.iter().any(|(f, _)| f == "id"));
    }

    #[test]
    fn malformed_id_parses_as_none() {
        for raw in ["", "abc", "-1", "0", "1.5"] {
            let fields = vec![("id".to_string(), raw.to_string())];
            assert_eq!(
                Todo::from_fields("2026-11-26", 1, &fields).unwrap().id,
                None,
                "{raw}"
            );
        }
    }

    #[test]
    fn no_duplicate_time_field_is_ever_emitted() {
        let mut todo = Todo::new("2026-11-26", "x", 1, false, "").unwrap();
        todo.id = Some(1);
        for (field, _) in todo.to_fields() {
            assert!(
                !matches!(
                    field.as_str(),
                    "hours" | "minutes" | "duration" | "elapsed" | "active_time"
                ),
                "duplicate time field {field}"
            );
        }
    }
}
