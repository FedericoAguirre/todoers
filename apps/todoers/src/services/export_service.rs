use chrono::NaiveDate;

use crate::models::todo::Todo;

/// Header row of every exported CSV file.
pub const HEADER: &str = "key,date,weekday,priority,description,category,is_done,time_minutes";

/// Why a requested export range cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportError {
    MissingStart,
    InvalidDate,
    InvertedRange,
}

impl ExportError {
    /// Stable machine code returned by the REST API.
    pub fn code(self) -> &'static str {
        match self {
            Self::MissingStart => "missing_start",
            Self::InvalidDate => "invalid_date",
            Self::InvertedRange => "inverted_range",
        }
    }

    /// Human message shown on the Import page.
    pub fn message(self) -> &'static str {
        match self {
            Self::MissingStart => "Choose a start date for the export.",
            Self::InvalidDate => "Enter valid start and end dates (YYYY-MM-DD).",
            Self::InvertedRange => "The start date must be on or before the end date.",
        }
    }
}

/// Resolve the requested export range.
///
/// A missing start date is an error; a blank or missing end date defaults to
/// `today`; an inverted range (start after end) is an error. Dates must be
/// valid `YYYY-MM-DD` calendar dates.
pub fn resolve_range(
    start: Option<&str>,
    end: Option<&str>,
    today: NaiveDate,
) -> Result<(NaiveDate, NaiveDate), ExportError> {
    let start = start
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or(ExportError::MissingStart)?;
    let start =
        NaiveDate::parse_from_str(start, "%Y-%m-%d").map_err(|_| ExportError::InvalidDate)?;

    let end = match end.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => {
            NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| ExportError::InvalidDate)?
        }
        None => today,
    };

    if start > end {
        return Err(ExportError::InvertedRange);
    }
    Ok((start, end))
}

/// Render the CSV for every recorded TODO inside `start..=end`, ordered by date
/// then priority. Returns `None` when the range has no TODOs, so callers can
/// show the empty-range notice instead of a file.
///
/// The read is a single `list_all` owned by the controller; this function is
/// pure and does not touch the store.
pub fn export_csv(todos: &[Todo], start: NaiveDate, end: NaiveDate) -> Option<String> {
    let mut selected: Vec<&Todo> = todos
        .iter()
        .filter(|todo| {
            NaiveDate::parse_from_str(&todo.date, "%Y-%m-%d")
                .map(|date| date >= start && date <= end)
                .unwrap_or(false)
        })
        .collect();
    if selected.is_empty() {
        return None;
    }
    selected.sort_by(|a, b| a.date.cmp(&b.date).then(a.priority.cmp(&b.priority)));

    let mut output = String::from(HEADER);
    output.push('\n');
    for todo in selected {
        output.push_str(&format!(
            "{key},{date},{weekday},{priority},{description},{category},{is_done},{time_minutes}\n",
            key = todo.key(),
            date = todo.date,
            weekday = todo.weekday,
            priority = todo.priority,
            description = escape_field(&todo.todo),
            category = escape_field(&todo.category),
            is_done = todo.is_done,
            time_minutes = todo.time_minutes,
        ));
    }
    Some(output)
}

/// Escape one CSV field per RFC 4180: double embedded quotes and wrap the field
/// in quotes when it contains a quote, comma, newline or carriage return.
fn escape_field(value: &str) -> String {
    if value.contains(['"', ',', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(value: &str) -> NaiveDate {
        NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()
    }

    fn todo(date: &str, description: &str, priority: u32, done: bool, category: &str) -> Todo {
        Todo::new(date, description, priority, done, category).unwrap()
    }

    #[test]
    fn range_defaults_the_end_to_today() {
        let today = d("2026-12-05");
        assert_eq!(
            resolve_range(Some("2026-12-01"), None, today),
            Ok((d("2026-12-01"), today))
        );
        assert_eq!(
            resolve_range(Some("2026-12-01"), Some("  "), today),
            Ok((d("2026-12-01"), today))
        );
    }

    #[test]
    fn range_rejects_missing_invalid_and_inverted_dates() {
        let today = d("2026-12-05");
        assert_eq!(
            resolve_range(None, None, today),
            Err(ExportError::MissingStart)
        );
        assert_eq!(
            resolve_range(Some(""), Some("2026-12-05"), today),
            Err(ExportError::MissingStart)
        );
        assert_eq!(
            resolve_range(Some("2026-02-30"), None, today),
            Err(ExportError::InvalidDate)
        );
        assert_eq!(
            resolve_range(Some("2026-12-01"), Some("nope"), today),
            Err(ExportError::InvalidDate)
        );
        assert_eq!(
            resolve_range(Some("2026-12-05"), Some("2026-12-01"), today),
            Err(ExportError::InvertedRange)
        );
    }

    #[test]
    fn csv_has_the_header_and_one_row_per_todo_ordered_by_date_then_priority() {
        let todos = vec![
            todo("2026-12-02", "Second day", 1, false, "Work"),
            todo("2026-12-01", "Priority two", 2, true, "Home"),
            todo("2026-12-01", "Priority one", 1, false, ""),
            todo("2026-11-30", "Outside range", 1, false, "Work"),
        ];
        let csv = export_csv(&todos, d("2026-12-01"), d("2026-12-02")).unwrap();
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], HEADER);
        assert_eq!(
            lines[1],
            "todo:20261201:priority:1,2026-12-01,2,1,Priority one,,false,0"
        );
        assert_eq!(
            lines[2],
            "todo:20261201:priority:2,2026-12-01,2,2,Priority two,Home,true,0"
        );
        assert_eq!(
            lines[3],
            "todo:20261202:priority:1,2026-12-02,3,1,Second day,Work,false,0"
        );
        assert_eq!(lines.len(), 4);
    }

    #[test]
    fn csv_exports_the_minutes_as_the_last_column() {
        let todos = vec![
            todo("2026-12-01", "Zero", 1, false, "Work"),
            todo("2026-12-01", "Forty five", 2, false, "Work").with_minutes(45),
            todo("2026-12-01", "Six hundred", 3, true, "Work").with_minutes(600),
        ];
        let csv = export_csv(&todos, d("2026-12-01"), d("2026-12-01")).unwrap();
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], HEADER);
        assert!(lines[0].ends_with(",time_minutes"));
        assert!(lines[1].ends_with(",0"));
        assert!(lines[2].ends_with(",45"));
        assert!(lines[3].ends_with(",600"));
    }

    #[test]
    fn csv_escapes_commas_quotes_and_newlines_per_rfc_4180() {
        let todos = vec![todo(
            "2026-12-01",
            "Say \"hi\", then\nleave",
            1,
            true,
            "Home, \"Garden\"",
        )];
        let csv = export_csv(&todos, d("2026-12-01"), d("2026-12-01")).unwrap();
        assert!(csv.contains("\"Say \"\"hi\"\", then\nleave\",\"Home, \"\"Garden\"\"\",true"));
    }

    #[test]
    fn csv_keeps_empty_descriptions_as_empty_fields() {
        let todos = vec![todo("2026-12-01", "", 1, false, "")];
        let csv = export_csv(&todos, d("2026-12-01"), d("2026-12-01")).unwrap();
        assert!(csv.contains("todo:20261201:priority:1,2026-12-01,2,1,,,false"));
    }

    #[test]
    fn an_empty_range_returns_no_file() {
        let todos = vec![todo("2026-11-01", "Out", 1, false, "")];
        assert_eq!(export_csv(&todos, d("2026-12-01"), d("2026-12-31")), None);
        assert_eq!(export_csv(&[], d("2026-12-01"), d("2026-12-31")), None);
    }

    #[test]
    fn range_is_inclusive_on_both_ends() {
        let todos = vec![
            todo("2026-12-01", "Start", 1, false, ""),
            todo("2026-12-05", "End", 1, false, ""),
        ];
        let csv = export_csv(&todos, d("2026-12-01"), d("2026-12-05")).unwrap();
        assert!(csv.contains("Start"));
        assert!(csv.contains("End"));
    }
}
