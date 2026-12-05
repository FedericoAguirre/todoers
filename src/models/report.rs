use chrono::NaiveDate;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    Week,
    Month,
    Quarter,
    Year,
}

impl Period {
    pub fn parse(value: Option<&str>) -> Period {
        match value.unwrap_or("week").trim().to_lowercase().as_str() {
            "month" => Period::Month,
            "quarter" => Period::Quarter,
            "year" => Period::Year,
            _ => Period::Week,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Period::Week => "week",
            Period::Month => "month",
            Period::Quarter => "quarter",
            Period::Year => "year",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Period::Week => "Week",
            Period::Month => "Month",
            Period::Quarter => "Quarter",
            Period::Year => "Year",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComparisonKind {
    PreviousEquivalent,
    SamePeriodLastYear,
    PreviousYear,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    TodayInProgress,
    InvalidDate,
    NoTodos,
    PlannedAheadOnly,
    FutureOnly,
    UncategorizedMerged,
    BaselineLengthDiffers {
        kind: ComparisonKind,
        selected_days: u32,
        baseline_days: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub elapsed_end: Option<NaiveDate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Totals {
    pub planned: u32,
    pub completed: u32,
    pub pending: u32,
    pub planned_ahead: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayStats {
    pub elapsed_days: u32,
    pub active_days: u32,
    pub perfect_days: u32,
    pub without_records: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupRow {
    pub label: String,
    pub planned: u32,
    pub completed: u32,
    pub rate: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeekdayRow {
    pub weekday: u8,
    pub label: String,
    pub planned: u32,
    pub completed: u32,
    pub rate: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bucket {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub planned: u32,
    pub completed: u32,
    pub planned_ahead: u32,
    pub rate: Option<u8>,
    pub is_future: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Comparison {
    pub kind: ComparisonKind,
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub planned: u32,
    pub completed: u32,
    pub rate: Option<u8>,
    pub delta_points: Option<i16>,
    pub equal_length: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub period: Period,
    pub reference: NaiveDate,
    pub today: NaiveDate,
    pub window: Window,
    pub totals: Totals,
    pub rate: Option<u8>,
    pub days: DayStats,
    pub streak: Option<u32>,
    pub categories: Vec<GroupRow>,
    pub weekdays: Vec<WeekdayRow>,
    pub trend: Vec<Bucket>,
    pub comparisons: Vec<Comparison>,
    pub notices: Vec<Notice>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn d(value: &str) -> NaiveDate {
        NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn builds_a_minimal_report_shape() {
        let report = Report {
            period: Period::Week,
            reference: d("2026-12-03"),
            today: d("2026-12-03"),
            window: Window {
                start: d("2026-11-30"),
                end: d("2026-12-06"),
                elapsed_end: Some(d("2026-12-03")),
            },
            totals: Totals {
                planned: 0,
                completed: 0,
                pending: 0,
                planned_ahead: 0,
            },
            rate: Some(0),
            days: DayStats {
                elapsed_days: 4,
                active_days: 0,
                perfect_days: 0,
                without_records: 4,
            },
            streak: Some(0),
            categories: vec![],
            weekdays: vec![],
            trend: vec![],
            comparisons: vec![],
            notices: vec![Notice::NoTodos],
        };
        assert_eq!(report.rate, Some(0));
        assert_eq!(report.window.elapsed_end, Some(d("2026-12-03")));
    }

    #[test]
    fn future_only_window_pairs_with_no_rate() {
        let window = Window {
            start: d("2027-01-01"),
            end: d("2027-01-31"),
            elapsed_end: None,
        };
        let report = Report {
            period: Period::Month,
            reference: d("2027-01-15"),
            today: d("2026-12-03"),
            window,
            totals: Totals {
                planned: 0,
                completed: 0,
                pending: 0,
                planned_ahead: 2,
            },
            rate: None,
            days: DayStats {
                elapsed_days: 0,
                active_days: 0,
                perfect_days: 0,
                without_records: 0,
            },
            streak: None,
            categories: vec![],
            weekdays: vec![],
            trend: vec![],
            comparisons: vec![],
            notices: vec![Notice::FutureOnly],
        };
        assert_eq!(report.window.elapsed_end, None);
        assert_eq!(report.rate, None);
    }
}
