use chrono::NaiveDate;

/// The four report time lapses. There is no day mode and no custom range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Week,
    Month,
    Quarter,
    Year,
}

/// Which baseline a comparison describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComparisonKind {
    PreviousEquivalent,
    SamePeriodLastYear,
    PreviousYear,
}

/// Typed report notices; wording lives in the view layer.
#[derive(Clone, Debug, PartialEq, Eq)]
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

/// A resolved calendar window. `elapsed_end` is `None` for a future-only period;
/// otherwise the elapsed window is the inclusive `start..=elapsed_end`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub elapsed_end: Option<NaiveDate>,
}

/// Aggregate totals for the selected period.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Totals {
    pub planned: u32,
    pub completed: u32,
    pub pending: u32,
    pub planned_ahead: u32,
}

/// Consistency counts for the elapsed window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayStats {
    pub elapsed_days: u32,
    pub active_days: u32,
    pub perfect_days: u32,
    pub without_records: u32,
}

/// One category row of the breakdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupRow {
    pub label: String,
    pub planned: u32,
    pub completed: u32,
    pub rate: u8,
}

/// One weekday row of the pattern, Monday-based (`weekday` 1–7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeekdayRow {
    pub weekday: u8,
    pub label: String,
    pub planned: u32,
    pub completed: u32,
    pub rate: u8,
}

/// One trend bucket. `rate` is `None` when the bucket has no planned TODOs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bucket {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub planned: u32,
    pub completed: u32,
    pub planned_ahead: u32,
    pub rate: Option<u8>,
    pub is_future: bool,
}

/// One baseline comparison. `rate` is `None` when the baseline has no planned TODOs.
#[derive(Clone, Debug, PartialEq, Eq)]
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

/// The fully resolved report data shared by the service, views, and SVG renderer.
#[derive(Clone, Debug, PartialEq, Eq)]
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
    use chrono::Duration;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn minimal_report_shape_accepts_a_zero_rate() {
        let start = date(2026, 11, 30);
        let report = Report {
            period: Period::Week,
            reference: start,
            today: start,
            window: Window {
                start,
                end: start + Duration::days(6),
                elapsed_end: Some(start),
            },
            totals: Totals {
                planned: 0,
                completed: 0,
                pending: 0,
                planned_ahead: 0,
            },
            rate: Some(0),
            days: DayStats {
                elapsed_days: 1,
                active_days: 0,
                perfect_days: 0,
                without_records: 1,
            },
            streak: Some(0),
            categories: Vec::new(),
            weekdays: Vec::new(),
            trend: Vec::new(),
            comparisons: Vec::new(),
            notices: vec![Notice::NoTodos],
        };

        assert_eq!(report.rate, Some(0));
        assert_eq!(report.window.elapsed_end, Some(start));
        assert_eq!(report.notices, vec![Notice::NoTodos]);
    }

    #[test]
    fn future_only_window_pairs_with_no_rate() {
        let report = Report {
            period: Period::Week,
            reference: date(2027, 1, 15),
            today: date(2026, 12, 3),
            window: Window {
                start: date(2027, 1, 11),
                end: date(2027, 1, 17),
                elapsed_end: None,
            },
            totals: Totals {
                planned: 0,
                completed: 0,
                pending: 0,
                planned_ahead: 0,
            },
            rate: None,
            days: DayStats {
                elapsed_days: 0,
                active_days: 0,
                perfect_days: 0,
                without_records: 0,
            },
            streak: None,
            categories: Vec::new(),
            weekdays: Vec::new(),
            trend: Vec::new(),
            comparisons: Vec::new(),
            notices: vec![Notice::FutureOnly],
        };

        assert!(report.window.elapsed_end.is_none());
        assert_eq!(report.rate, None);
        assert_eq!(report.streak, None);
    }
}
