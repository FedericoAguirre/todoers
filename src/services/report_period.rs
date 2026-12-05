use chrono::{Datelike, Duration, NaiveDate};

use crate::models::report::{Period, Window};

/// A resolved selected window plus the two comparison baselines (inclusive).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub window: Window,
    pub previous_equivalent: Option<(NaiveDate, NaiveDate)>,
    pub same_period_last_year: Option<(NaiveDate, NaiveDate)>,
}

impl Period {
    /// `week|month|quarter|year`, anything else (or missing) is `Week`.
    pub fn parse(value: Option<&str>) -> Period {
        match value {
            Some("month") => Period::Month,
            Some("quarter") => Period::Quarter,
            Some("year") => Period::Year,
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
}

/// Resolve the selected calendar window and both baseline windows.
///
/// Baselines are only returned when the selected window has an elapsed part;
/// a future-only period has no comparisons.
pub fn resolve(period: Period, reference: NaiveDate, today: NaiveDate) -> Resolved {
    let (start, end) = window_for(period, reference);
    let elapsed_end = if start <= today {
        Some(end.min(today))
    } else {
        None
    };
    let window = Window {
        start,
        end,
        elapsed_end,
    };

    let elapsed = elapsed_days(&window);
    let (previous_equivalent, same_period_last_year) = if elapsed > 0 {
        (
            Some(previous_equivalent(period, reference, elapsed)),
            Some(same_period_last_year(period, reference, elapsed)),
        )
    } else {
        (None, None)
    };

    Resolved {
        window,
        previous_equivalent,
        same_period_last_year,
    }
}

/// Inclusive elapsed-day count; 0 when the period has no elapsed part.
pub fn elapsed_days(window: &Window) -> u32 {
    window
        .elapsed_end
        .map_or(0, |end| inclusive_len(window.start, end))
}

/// Trend buckets: days for week/month, clipped Monday weeks for quarter,
/// calendar months for year.
pub fn bucket_boundaries(period: Period, window: &Window) -> Vec<(NaiveDate, NaiveDate)> {
    match period {
        Period::Week | Period::Month => {
            let mut buckets = Vec::new();
            let mut current = window.start;
            loop {
                buckets.push((current, current));
                if current >= window.end {
                    break;
                }
                match current.succ_opt() {
                    Some(next) => current = next,
                    None => break,
                }
            }
            buckets
        }
        Period::Quarter => {
            let mut buckets = Vec::new();
            let mut week_start = sub_days(
                window.start,
                window.start.weekday().num_days_from_monday() as i64,
            );
            while week_start <= window.end {
                let start = week_start.max(window.start);
                let end = add_days(week_start, 6).min(window.end);
                if start <= end {
                    buckets.push((start, end));
                }
                let next = add_days(week_start, 7);
                if next <= week_start {
                    break;
                }
                week_start = next;
            }
            buckets
        }
        Period::Year => {
            let year = window.start.year();
            let mut buckets = Vec::new();
            for month in 1..=12 {
                let start = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(window.start);
                buckets.push((start, last_of_month(start)));
            }
            buckets
        }
    }
}

fn window_for(period: Period, reference: NaiveDate) -> (NaiveDate, NaiveDate) {
    match period {
        Period::Week => {
            let monday = sub_days(reference, reference.weekday().num_days_from_monday() as i64);
            (monday, add_days(monday, 6))
        }
        Period::Month => (first_of_month(reference), last_of_month(reference)),
        Period::Quarter => quarter_of(reference),
        Period::Year => year_window(reference),
    }
}

fn previous_equivalent(
    period: Period,
    reference: NaiveDate,
    elapsed: u32,
) -> (NaiveDate, NaiveDate) {
    let (start, end) = match period {
        Period::Week => {
            let (selected_start, _) = window_for(Period::Week, reference);
            let start = sub_days(selected_start, 7);
            (start, add_days(start, 6))
        }
        Period::Month => {
            let selected_start = first_of_month(reference);
            let previous_end = sub_days(selected_start, 1);
            (first_of_month(previous_end), previous_end)
        }
        Period::Quarter => {
            let (selected_start, _) = quarter_of(reference);
            let previous_end = sub_days(selected_start, 1);
            quarter_of(previous_end)
        }
        Period::Year => year_window(shift_back_one_year(reference)),
    };
    cap_window(start, end, elapsed)
}

fn same_period_last_year(
    period: Period,
    reference: NaiveDate,
    elapsed: u32,
) -> (NaiveDate, NaiveDate) {
    let (start, end) = window_for(period, shift_back_one_year(reference));
    cap_window(start, end, elapsed)
}

/// Shift one calendar year back, clamping Feb 29 to Feb 28.
fn shift_back_one_year(date: NaiveDate) -> NaiveDate {
    let year = date.year().saturating_sub(1);
    NaiveDate::from_ymd_opt(year, date.month(), date.day())
        .or_else(|| NaiveDate::from_ymd_opt(year, date.month(), 28))
        .unwrap_or(date)
}

/// Take `elapsed` days from `start`, never past `end`.
fn cap_window(start: NaiveDate, end: NaiveDate, elapsed: u32) -> (NaiveDate, NaiveDate) {
    let length = inclusive_len(start, end);
    let take = elapsed.min(length).max(1);
    (start, add_days(start, take as i64 - 1))
}

fn first_of_month(date: NaiveDate) -> NaiveDate {
    date.with_day(1).unwrap_or(date)
}

fn last_of_month(date: NaiveDate) -> NaiveDate {
    let first = first_of_month(date);
    let next_first = if first.month() == 12 {
        first
            .with_year(first.year().saturating_add(1))
            .and_then(|next| next.with_month(1))
    } else {
        first.with_month(first.month() + 1)
    };
    next_first.and_then(|next| next.pred_opt()).unwrap_or(date)
}

fn quarter_of(date: NaiveDate) -> (NaiveDate, NaiveDate) {
    let start_month = ((date.month() - 1) / 3) * 3 + 1;
    let start = first_of_month(date.with_month(start_month).unwrap_or(date));
    let end_anchor = start.with_month(start_month + 2).unwrap_or(start);
    (start, last_of_month(end_anchor))
}

fn year_window(date: NaiveDate) -> (NaiveDate, NaiveDate) {
    let year = date.year();
    let start = NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or(date);
    let end = NaiveDate::from_ymd_opt(year, 12, 31).unwrap_or(date);
    (start, end)
}

fn inclusive_len(start: NaiveDate, end: NaiveDate) -> u32 {
    let days = end.signed_duration_since(start).num_days();
    if days < 0 { 0 } else { (days + 1) as u32 }
}

fn add_days(date: NaiveDate, days: i64) -> NaiveDate {
    date.checked_add_signed(Duration::days(days))
        .unwrap_or(date)
}

fn sub_days(date: NaiveDate, days: i64) -> NaiveDate {
    date.checked_sub_signed(Duration::days(days))
        .unwrap_or(date)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn parses_and_renders_period_names() {
        assert_eq!(Period::parse(None), Period::Week);
        assert_eq!(Period::parse(Some("week")), Period::Week);
        assert_eq!(Period::parse(Some("month")), Period::Month);
        assert_eq!(Period::parse(Some("quarter")), Period::Quarter);
        assert_eq!(Period::parse(Some("year")), Period::Year);
        assert_eq!(Period::parse(Some("day")), Period::Week);
        assert_eq!(Period::parse(Some("unknown")), Period::Week);

        assert_eq!(Period::Week.as_str(), "week");
        assert_eq!(Period::Month.as_str(), "month");
        assert_eq!(Period::Quarter.as_str(), "quarter");
        assert_eq!(Period::Year.as_str(), "year");
    }

    #[test]
    fn week_runs_monday_through_sunday() {
        let resolved = resolve(Period::Week, date(2026, 12, 3), date(2026, 12, 3));
        assert_eq!(resolved.window.start, date(2026, 11, 30));
        assert_eq!(resolved.window.end, date(2026, 12, 6));
        assert_eq!(resolved.window.elapsed_end, Some(date(2026, 12, 3)));
        assert_eq!(elapsed_days(&resolved.window), 4);
    }

    #[test]
    fn week_may_cross_a_month_boundary() {
        let resolved = resolve(Period::Week, date(2026, 12, 1), date(2026, 12, 1));
        assert_eq!(resolved.window.start, date(2026, 11, 30));
        assert_eq!(resolved.window.end, date(2026, 12, 6));
    }

    #[test]
    fn week_may_cross_a_year_boundary() {
        let resolved = resolve(Period::Week, date(2027, 1, 1), date(2027, 1, 1));
        assert_eq!(resolved.window.start, date(2026, 12, 28));
        assert_eq!(resolved.window.end, date(2027, 1, 3));
    }

    #[test]
    fn sunday_and_monday_references_resolve_to_the_same_week() {
        let sunday = resolve(Period::Week, date(2026, 12, 6), date(2026, 12, 6));
        let monday = resolve(Period::Week, date(2026, 11, 30), date(2026, 11, 30));

        assert_eq!(sunday.window.start, date(2026, 11, 30));
        assert_eq!(sunday.window.end, date(2026, 12, 6));
        assert_eq!(monday.window.start, date(2026, 11, 30));
        assert_eq!(monday.window.end, date(2026, 12, 6));
    }

    #[test]
    fn month_is_the_full_calendar_month() {
        let november = resolve(Period::Month, date(2026, 11, 15), date(2026, 11, 15));
        assert_eq!(november.window.start, date(2026, 11, 1));
        assert_eq!(november.window.end, date(2026, 11, 30));

        let february_2028 = resolve(Period::Month, date(2028, 2, 10), date(2028, 2, 10));
        assert_eq!(february_2028.window.start, date(2028, 2, 1));
        assert_eq!(february_2028.window.end, date(2028, 2, 29));

        let february_2027 = resolve(Period::Month, date(2027, 2, 10), date(2027, 2, 10));
        assert_eq!(february_2027.window.start, date(2027, 2, 1));
        assert_eq!(february_2027.window.end, date(2027, 2, 28));
    }

    #[test]
    fn quarters_are_fixed_calendar_quarters() {
        let cases = [
            (date(2026, 1, 1), date(2026, 1, 1), date(2026, 3, 31)),
            (date(2026, 3, 31), date(2026, 1, 1), date(2026, 3, 31)),
            (date(2026, 4, 1), date(2026, 4, 1), date(2026, 6, 30)),
            (date(2026, 6, 30), date(2026, 4, 1), date(2026, 6, 30)),
            (date(2026, 7, 1), date(2026, 7, 1), date(2026, 9, 30)),
            (date(2026, 9, 30), date(2026, 7, 1), date(2026, 9, 30)),
            (date(2026, 10, 1), date(2026, 10, 1), date(2026, 12, 31)),
            (date(2026, 12, 31), date(2026, 10, 1), date(2026, 12, 31)),
        ];

        for (reference, expected_start, expected_end) in cases {
            let resolved = resolve(Period::Quarter, reference, reference);
            assert_eq!(resolved.window.start, expected_start);
            assert_eq!(resolved.window.end, expected_end);
        }
    }

    #[test]
    fn year_is_january_through_december() {
        let year_2026 = resolve(Period::Year, date(2026, 6, 15), date(2026, 6, 15));
        assert_eq!(year_2026.window.start, date(2026, 1, 1));
        assert_eq!(year_2026.window.end, date(2026, 12, 31));

        let year_2028 = resolve(Period::Year, date(2028, 6, 15), date(2028, 6, 15));
        assert_eq!(year_2028.window.start, date(2028, 1, 1));
        assert_eq!(year_2028.window.end, date(2028, 12, 31));
    }

    #[test]
    fn leap_day_baseline_clamps_to_february_28_without_panic() {
        let month = resolve(Period::Month, date(2028, 2, 29), date(2028, 2, 29));
        assert_eq!(elapsed_days(&month.window), 29);
        assert_eq!(
            month.same_period_last_year,
            Some((date(2027, 2, 1), date(2027, 2, 28)))
        );

        // Week mode proves the shifted anchor is 2027-02-28 (Sunday), not Mar 1.
        let week = resolve(Period::Week, date(2028, 2, 29), date(2028, 2, 29));
        assert_eq!(
            week.same_period_last_year,
            Some((date(2027, 2, 22), date(2027, 2, 23)))
        );
    }

    #[test]
    fn previous_equivalent_uses_the_full_prior_week() {
        let resolved = resolve(Period::Week, date(2026, 12, 6), date(2026, 12, 6));
        assert_eq!(
            resolved.previous_equivalent,
            Some((date(2026, 11, 23), date(2026, 11, 29)))
        );
        assert_eq!(
            resolved.same_period_last_year,
            Some((date(2025, 12, 1), date(2025, 12, 7)))
        );
    }

    #[test]
    fn a_shorter_baseline_is_used_in_full_and_capped_at_its_own_end() {
        let resolved = resolve(Period::Month, date(2026, 3, 31), date(2026, 3, 31));
        assert_eq!(elapsed_days(&resolved.window), 31);
        assert_eq!(
            resolved.previous_equivalent,
            Some((date(2026, 2, 1), date(2026, 2, 28)))
        );
        assert_eq!(
            resolved.same_period_last_year,
            Some((date(2025, 3, 1), date(2025, 3, 31)))
        );
    }

    #[test]
    fn baselines_are_truncated_to_the_elapsed_length() {
        let resolved = resolve(Period::Month, date(2026, 3, 15), date(2026, 3, 15));
        assert_eq!(elapsed_days(&resolved.window), 15);
        assert_eq!(
            resolved.previous_equivalent,
            Some((date(2026, 2, 1), date(2026, 2, 15)))
        );
    }

    #[test]
    fn year_mode_baselines_coincide() {
        let resolved = resolve(Period::Year, date(2026, 6, 15), date(2026, 6, 15));
        assert_eq!(resolved.previous_equivalent, resolved.same_period_last_year);
        assert_eq!(
            resolved.previous_equivalent,
            Some((date(2025, 1, 1), date(2025, 6, 15)))
        );
    }

    #[test]
    fn future_only_period_has_no_elapsed_window_or_baselines() {
        let resolved = resolve(Period::Week, date(2027, 1, 15), date(2026, 12, 3));
        assert_eq!(resolved.window.start, date(2027, 1, 11));
        assert_eq!(resolved.window.end, date(2027, 1, 17));
        assert_eq!(resolved.window.elapsed_end, None);
        assert_eq!(elapsed_days(&resolved.window), 0);
        assert_eq!(resolved.previous_equivalent, None);
        assert_eq!(resolved.same_period_last_year, None);
    }

    #[test]
    fn fully_elapsed_window_clamps_elapsed_end_at_the_window_end() {
        let resolved = resolve(Period::Week, date(2026, 11, 30), date(2026, 12, 20));
        assert_eq!(resolved.window.elapsed_end, Some(date(2026, 12, 6)));
        assert_eq!(elapsed_days(&resolved.window), 7);
    }

    #[test]
    fn week_and_month_windows_yield_one_bucket_per_day() {
        let week = resolve(Period::Week, date(2026, 12, 3), date(2026, 12, 3));
        let week_buckets = bucket_boundaries(Period::Week, &week.window);
        assert_eq!(week_buckets.len(), 7);
        assert_eq!(
            week_buckets.first(),
            Some(&(date(2026, 11, 30), date(2026, 11, 30)))
        );
        assert_eq!(
            week_buckets.last(),
            Some(&(date(2026, 12, 6), date(2026, 12, 6)))
        );

        let month = resolve(Period::Month, date(2026, 12, 3), date(2026, 12, 3));
        let month_buckets = bucket_boundaries(Period::Month, &month.window);
        assert_eq!(month_buckets.len(), 31);
        assert_eq!(
            month_buckets.first(),
            Some(&(date(2026, 12, 1), date(2026, 12, 1)))
        );
        assert_eq!(
            month_buckets.last(),
            Some(&(date(2026, 12, 31), date(2026, 12, 31)))
        );
    }

    #[test]
    fn quarter_buckets_are_monday_weeks_clipped_at_both_ends() {
        let quarter = resolve(Period::Quarter, date(2026, 11, 15), date(2026, 11, 15));
        let buckets = bucket_boundaries(Period::Quarter, &quarter.window);

        assert!(!buckets.is_empty());
        assert_eq!(
            buckets.first(),
            Some(&(date(2026, 10, 1), date(2026, 10, 4)))
        );
        assert_eq!(
            buckets.last(),
            Some(&(date(2026, 12, 28), date(2026, 12, 31)))
        );

        for (start, end) in &buckets {
            assert!(*start >= quarter.window.start);
            assert!(*end <= quarter.window.end);
            assert!(start <= end);
            let bucket_window = Window {
                start: *start,
                end: *end,
                elapsed_end: Some(*end),
            };
            assert!(elapsed_days(&bucket_window) <= 7);
        }
    }

    #[test]
    fn year_window_yields_twelve_month_buckets() {
        let year = resolve(Period::Year, date(2026, 6, 15), date(2026, 6, 15));
        let buckets = bucket_boundaries(Period::Year, &year.window);

        assert_eq!(buckets.len(), 12);
        assert_eq!(buckets[0], (date(2026, 1, 1), date(2026, 1, 31)));
        assert_eq!(buckets[1], (date(2026, 2, 1), date(2026, 2, 28)));
        assert_eq!(buckets[11], (date(2026, 12, 1), date(2026, 12, 31)));
    }
}
