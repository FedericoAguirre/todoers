use chrono::{Datelike, NaiveDate};

/// A single TODO for a specific day, stored as one Redis hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Todo {
    pub date: String,
    pub todo: String,
    pub priority: u32,
    pub is_done: bool,
    pub weekday: u32,
    pub category: String,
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
        })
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
        vec![
            ("date".to_string(), self.date.clone()),
            ("todo".to_string(), self.todo.clone()),
            ("priority".to_string(), self.priority.to_string()),
            ("is_done".to_string(), self.is_done.to_string()),
            ("weekday".to_string(), self.weekday.to_string()),
            ("category".to_string(), self.category.clone()),
        ]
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
        })
    }

    pub fn has_description(&self) -> bool {
        !self.todo.trim().is_empty()
    }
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
}
