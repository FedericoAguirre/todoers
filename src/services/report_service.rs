//! Pure reporting aggregation: every metric is derived from the TODO history
//! the controller read once from the repository. No I/O, no clock, no HTML.
//!
//! The authoritative rules live in Section 4 of the feature specification; each
//! helper cites the rule it implements.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};

use crate::models::report::{
    Bucket, Comparison, ComparisonKind, DayStats, GroupRow, Notice, Period, Report, Totals,
    WeekdayRow, Window,
};
use crate::models::todo::Todo;
use crate::services::report_period;

/// Build the full report for one period.
///
/// `today` is injected by the controller so every rule is testable with a fixed
/// date. `todos` is the whole recorded history (one repository read); the
/// selected window, both baselines, the trend buckets and the streak are all
/// filtered from it in memory.
pub fn build(period: Period, reference: NaiveDate, today: NaiveDate, todos: &[Todo]) -> Report {
    let resolved = report_period::resolve(period, reference, today);
    let window = resolved.window.clone();

    // §1.7: a blank description is not a recorded TODO. Clearing a row leaves a
    // hash behind; it must never count as planned work or break a streak.
    let recorded = recorded_todos(todos);

    let totals = totals_over(&window, &recorded);
    let rate = if window.elapsed_end.is_none() {
        // US-1 acceptance 9: a future-only period has no rate at all.
        None
    } else {
        // §4.4 / D-11: an elapsed window with nothing planned is 0%, not "no data".
        Some(rate_of(totals.completed, totals.planned).unwrap_or(0))
    };
    let days = day_stats(&window, &recorded);
    let counts = day_counts(&recorded);
    let mut notices = notices_for(&window, &totals, today, &counts);
    let (categories, uncategorized_merged) = categories_over(&window, &recorded);
    if uncategorized_merged {
        notices.push(Notice::UncategorizedMerged);
    }
    let weekdays = weekdays_over(&window, &recorded);
    let trend = trend_over(period, &window, &recorded, today);
    let (comparisons, baseline_notices) = comparisons_over(
        period,
        &resolved.previous_equivalent,
        &resolved.same_period_last_year,
        &window,
        &recorded,
        rate,
    );
    notices.extend(baseline_notices);
    let streak = streak_over(&window, &counts, today);

    Report {
        period,
        reference,
        today,
        window,
        totals,
        rate,
        days,
        streak,
        categories,
        weekdays,
        trend,
        comparisons,
        notices,
    }
}

/// Nearest whole percent with halves rounded up (§4.4). `None` when the window
/// has no planned TODOs; callers decide whether that means "0%" or "no data".
pub(crate) fn rate_of(completed: u32, planned: u32) -> Option<u8> {
    if planned == 0 {
        return None;
    }
    Some(((completed * 100 + planned / 2) / planned) as u8)
}

/// Parse the stored date (authoritative over the Redis key) and drop blank rows.
fn recorded_todos(todos: &[Todo]) -> Vec<(NaiveDate, &Todo)> {
    todos
        .iter()
        .filter(|todo| todo.has_description())
        .filter_map(|todo| {
            NaiveDate::parse_from_str(&todo.date, "%Y-%m-%d")
                .ok()
                .map(|date| (date, todo))
        })
        .collect()
}

/// §4.2 / §4.4: totals over the elapsed window, with future TODOs counted only
/// as planned ahead and never in the rate.
fn totals_over(window: &Window, recorded: &[(NaiveDate, &Todo)]) -> Totals {
    let mut totals = Totals {
        planned: 0,
        completed: 0,
        pending: 0,
        planned_ahead: 0,
    };
    for (date, todo) in recorded {
        if is_elapsed(*date, window) {
            totals.planned += 1;
            if todo.is_done {
                totals.completed += 1;
            }
        } else if is_planned_ahead(*date, window) {
            totals.planned_ahead += 1;
        }
    }
    totals.pending = totals.planned - totals.completed;
    totals
}

/// Inclusive elapsed window `start..=elapsed_end` (§4.2).
fn is_elapsed(date: NaiveDate, window: &Window) -> bool {
    match window.elapsed_end {
        Some(end) => date >= window.start && date <= end,
        None => false,
    }
}

/// Inclusive future window `elapsed_end + 1 day ..= end` (§4.2). A future-only
/// period (no elapsed end) treats the whole window as planned ahead.
fn is_planned_ahead(date: NaiveDate, window: &Window) -> bool {
    if date < window.start || date > window.end {
        return false;
    }
    match window.elapsed_end {
        Some(end) => date > end,
        None => true,
    }
}

/// §4.4: active/perfect days and days without records over the elapsed window.
fn day_stats(window: &Window, recorded: &[(NaiveDate, &Todo)]) -> DayStats {
    let elapsed_days = report_period::elapsed_days(window);
    let mut per_day: BTreeMap<NaiveDate, (u32, u32)> = BTreeMap::new();
    for (date, todo) in recorded {
        if is_elapsed(*date, window) {
            let entry = per_day.entry(*date).or_insert((0, 0));
            entry.0 += 1;
            if todo.is_done {
                entry.1 += 1;
            }
        }
    }
    let active_days = per_day.len() as u32;
    let perfect_days = per_day
        .values()
        .filter(|(planned, completed)| planned == completed)
        .count() as u32;
    DayStats {
        elapsed_days,
        active_days,
        perfect_days,
        without_records: elapsed_days.saturating_sub(active_days),
    }
}

/// Planned/completed per calendar date over the whole history. B-09 reuses this
/// map for the global streak instead of walking the raw TODOs a second time.
fn day_counts(recorded: &[(NaiveDate, &Todo)]) -> BTreeMap<NaiveDate, (u32, u32)> {
    let mut counts: BTreeMap<NaiveDate, (u32, u32)> = BTreeMap::new();
    for (date, todo) in recorded {
        let entry = counts.entry(*date).or_insert((0, 0));
        entry.0 += 1;
        if todo.is_done {
            entry.1 += 1;
        }
    }
    counts
}

/// §4.6 / FR-019 / FR-020: one bucket per day (week/month), per Monday-based
/// week clipped to the quarter, or per calendar month (year). Zero-planned
/// buckets are kept with `rate: None`; future buckets only carry planned-ahead.
fn trend_over(
    period: Period,
    window: &Window,
    recorded: &[(NaiveDate, &Todo)],
    today: NaiveDate,
) -> Vec<Bucket> {
    let mut buckets = Vec::new();
    for (start, end) in report_period::bucket_boundaries(period, window) {
        let mut planned = 0;
        let mut completed = 0;
        let mut planned_ahead = 0;
        for (date, todo) in recorded {
            if *date < start || *date > end {
                continue;
            }
            if is_elapsed(*date, window) {
                planned += 1;
                if todo.is_done {
                    completed += 1;
                }
            } else if is_planned_ahead(*date, window) {
                planned_ahead += 1;
            }
        }
        buckets.push(Bucket {
            start,
            end,
            planned,
            completed,
            planned_ahead,
            // Zero-planned bucket → None ("no TODOs recorded"), never 0%.
            rate: rate_of(completed, planned),
            is_future: start > today,
        });
    }
    buckets
}

/// §4.3 / FR-022–FR-025 / D-16 / D-17: both baselines, already capped to the
/// selected elapsed length by `report_period`. Year mode collapses the two
/// coinciding baselines into one `PreviousYear` comparison.
fn comparisons_over(
    period: Period,
    previous_equivalent: &Option<(NaiveDate, NaiveDate)>,
    same_period_last_year: &Option<(NaiveDate, NaiveDate)>,
    window: &Window,
    recorded: &[(NaiveDate, &Todo)],
    selected_rate: Option<u8>,
) -> (Vec<Comparison>, Vec<Notice>) {
    if window.elapsed_end.is_none() {
        return (Vec::new(), Vec::new());
    }
    let (Some(previous), Some(last_year)) = (previous_equivalent, same_period_last_year) else {
        return (Vec::new(), Vec::new());
    };
    let selected_days = report_period::elapsed_days(window);

    let mut notices = Vec::new();
    let mut make = |kind: ComparisonKind, window: (NaiveDate, NaiveDate)| {
        comparison_for(
            kind,
            window.0,
            window.1,
            recorded,
            selected_days,
            selected_rate,
            &mut notices,
        )
    };

    let comparisons = if period == Period::Year {
        // Previous year and same period last year are the same tuple (D-16).
        vec![make(ComparisonKind::PreviousYear, *previous)]
    } else {
        vec![
            make(ComparisonKind::PreviousEquivalent, *previous),
            make(ComparisonKind::SamePeriodLastYear, *last_year),
        ]
    };

    (comparisons, notices)
}

fn comparison_for(
    kind: ComparisonKind,
    start: NaiveDate,
    end: NaiveDate,
    recorded: &[(NaiveDate, &Todo)],
    selected_days: u32,
    selected_rate: Option<u8>,
    notices: &mut Vec<Notice>,
) -> Comparison {
    let mut planned = 0;
    let mut completed = 0;
    for (date, todo) in recorded {
        if *date >= start && *date <= end {
            planned += 1;
            if todo.is_done {
                completed += 1;
            }
        }
    }
    let rate = rate_of(completed, planned);
    let baseline_days = ((end - start).num_days() + 1) as u32;
    let equal_length = baseline_days == selected_days;
    if !equal_length {
        notices.push(Notice::BaselineLengthDiffers {
            kind,
            selected_days,
            baseline_days,
        });
    }
    let delta_points = match (selected_rate, rate) {
        // A baseline with nothing planned has no rate, so it has no delta (D-18).
        (Some(selected), Some(baseline)) => Some(selected as i16 - baseline as i16),
        _ => None,
    };

    Comparison {
        kind,
        start,
        end,
        planned,
        completed,
        rate,
        delta_points,
        equal_length,
    }
}

/// §4.5 / D-19 / D-20 / FR-026–FR-028: global perfect-day streak ending today
/// (when the period includes today) or the period's last day for a past period.
/// An in-progress today neither extends nor breaks the streak.
fn streak_over(
    window: &Window,
    counts: &BTreeMap<NaiveDate, (u32, u32)>,
    today: NaiveDate,
) -> Option<u32> {
    // A future-only period has no streak at all.
    window.elapsed_end?;

    let mut end = if window.start <= today && today <= window.end {
        today
    } else {
        window.end
    };

    if end == today && !is_perfect(counts, today) {
        // Today is in progress: walk from yesterday so today is neutral.
        end = end.pred_opt()?;
    }

    let mut streak = 0_u32;
    let mut cursor = end;
    while is_perfect(counts, cursor) {
        streak += 1;
        match cursor.pred_opt() {
            Some(previous) => cursor = previous,
            None => break,
        }
    }
    Some(streak)
}

/// A day is perfect when it has at least one recorded TODO and every one is done.
fn is_perfect(counts: &BTreeMap<NaiveDate, (u32, u32)>, date: NaiveDate) -> bool {
    counts
        .get(&date)
        .map(|(planned, completed)| *planned > 0 && planned == completed)
        .unwrap_or(false)
}

const UNCATEGORIZED: &str = "Uncategorized";

/// §4.6 / FR-018 / FR-046: completion by stored category over the elapsed
/// window. Empty categories and a real category named "Uncategorized" (any
/// case) merge into one synthetic bucket. Order: planned desc, then label asc,
/// with "Uncategorized" last on a tie.
fn categories_over(window: &Window, recorded: &[(NaiveDate, &Todo)]) -> (Vec<GroupRow>, bool) {
    let mut buckets: BTreeMap<String, (u32, u32)> = BTreeMap::new();
    let mut merged = false;
    for (date, todo) in recorded {
        if !is_elapsed(*date, window) {
            continue;
        }
        let trimmed = todo.category.trim();
        let label = if trimmed.is_empty() {
            UNCATEGORIZED.to_string()
        } else if trimmed.eq_ignore_ascii_case(UNCATEGORIZED) {
            merged = true;
            UNCATEGORIZED.to_string()
        } else {
            trimmed.to_string()
        };
        let entry = buckets.entry(label).or_insert((0, 0));
        entry.0 += 1;
        if todo.is_done {
            entry.1 += 1;
        }
    }

    let mut rows: Vec<GroupRow> = buckets
        .into_iter()
        .map(|(label, (planned, completed))| GroupRow {
            label,
            planned,
            completed,
            rate: rate_of(completed, planned).unwrap_or(0),
        })
        .collect();
    rows.sort_by(|left, right| {
        right
            .planned
            .cmp(&left.planned)
            .then_with(|| {
                // Both `false < true`; "Uncategorized" must sort after any tie.
                (left.label == UNCATEGORIZED).cmp(&(right.label == UNCATEGORIZED))
            })
            .then_with(|| left.label.cmp(&right.label))
    });
    (rows, merged)
}

/// §4.4 / §4.6 / FR-021: completion by Monday-based weekday (1–7) over the
/// elapsed window, ordered Monday→Sunday and only for weekdays with data.
fn weekdays_over(window: &Window, recorded: &[(NaiveDate, &Todo)]) -> Vec<WeekdayRow> {
    let mut buckets: BTreeMap<u8, (u32, u32)> = BTreeMap::new();
    for (date, todo) in recorded {
        if !is_elapsed(*date, window) {
            continue;
        }
        // Prefer the stored weekday; fall back to the authoritative date.
        let weekday = if (1..=7).contains(&todo.weekday) {
            todo.weekday as u8
        } else {
            date.weekday().number_from_monday() as u8
        };
        let entry = buckets.entry(weekday).or_insert((0, 0));
        entry.0 += 1;
        if todo.is_done {
            entry.1 += 1;
        }
    }

    buckets
        .into_iter()
        .map(|(weekday, (planned, completed))| WeekdayRow {
            weekday,
            label: weekday_label(weekday).to_string(),
            planned,
            completed,
            rate: rate_of(completed, planned).unwrap_or(0),
        })
        .collect()
}

fn weekday_label(weekday: u8) -> &'static str {
    match weekday {
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        6 => "Saturday",
        _ => "Sunday",
    }
}

/// §4.5 / FR-028 / FR-029 / FR-030: typed notices, never preformatted text.
fn notices_for(
    window: &Window,
    totals: &Totals,
    today: NaiveDate,
    counts: &BTreeMap<NaiveDate, (u32, u32)>,
) -> Vec<Notice> {
    let mut notices = Vec::new();

    let today_has_pending = counts
        .get(&today)
        .map(|(planned, completed)| planned > completed)
        .unwrap_or(false);
    if window.start <= today && today <= window.end && today_has_pending {
        notices.push(Notice::TodayInProgress);
    }

    if window.elapsed_end.is_none() {
        notices.push(Notice::FutureOnly);
    } else if totals.planned == 0 {
        notices.push(Notice::NoTodos);
    }

    if totals.planned == 0 && totals.planned_ahead > 0 {
        notices.push(Notice::PlannedAheadOnly);
    }

    notices
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODAY: &str = "2026-12-03";

    fn today() -> NaiveDate {
        NaiveDate::parse_from_str(TODAY, "%Y-%m-%d").unwrap()
    }

    /// Shared fixture builder; weekday and validation follow production rules.
    fn todo(date: &str, done: bool, category: &str) -> Todo {
        Todo::new(date, "Task", 1, done, category).unwrap()
    }

    fn date(value: &str) -> NaiveDate {
        NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()
    }

    /// Realistic week used by the end-to-end assertions: mixed done/pending,
    /// one empty category, one real "Uncategorized", one future day, a perfect
    /// day, and an empty day.
    fn seeded_week() -> Vec<Todo> {
        vec![
            Todo::new("2026-11-30", "Plan sprint", 1, true, "Work").unwrap(),
            Todo::new("2026-11-30", "Inbox zero", 2, true, "Work").unwrap(),
            Todo::new("2026-12-01", "Gym", 1, true, "Personal").unwrap(),
            Todo::new("2026-12-01", "Read", 2, false, "Personal").unwrap(),
            Todo::new("2026-12-02", "Fix bug", 1, true, "").unwrap(),
            Todo::new("2026-12-03", "Review PR", 1, true, "Uncategorized").unwrap(),
            Todo::new("2026-12-03", "Write notes", 2, false, "Work").unwrap(),
            Todo::new("2026-12-04", "Future task", 1, false, "Work").unwrap(),
        ]
    }

    #[test]
    fn seeded_week_end_to_end_matches_every_section_4_rule() {
        let report = build(Period::Week, date("2026-12-02"), today(), &seeded_week());

        // §4.2 / §4.4 totals: the 4 Dec TODO is planned ahead only.
        assert_eq!(report.totals.planned, 7);
        assert_eq!(report.totals.completed, 5);
        assert_eq!(report.totals.pending, 2);
        assert_eq!(report.totals.planned_ahead, 1);
        assert_eq!(report.rate, Some(71));

        // §4.4 day stats and §4.5 streak (today pending → ends yesterday).
        assert_eq!(report.days.elapsed_days, 4);
        assert_eq!(report.days.active_days, 4);
        assert_eq!(report.days.perfect_days, 2);
        assert_eq!(report.days.without_records, 0);
        assert_eq!(report.streak, Some(1));
        assert!(report.notices.contains(&Notice::TodayInProgress));
        assert!(report.notices.contains(&Notice::UncategorizedMerged));

        // §4.6 categories: Work 3, Personal 2, Uncategorized 2 (merged last).
        assert_eq!(
            report
                .categories
                .iter()
                .map(|row| (row.label.as_str(), row.planned, row.completed, row.rate))
                .collect::<Vec<_>>(),
            vec![
                ("Work", 3, 2, 67),
                ("Personal", 2, 1, 50),
                ("Uncategorized", 2, 2, 100),
            ]
        );

        // §4.6 trend: seven day buckets; the future day carries planned ahead.
        assert_eq!(report.trend.len(), 7);
        assert!(report.trend[4].is_future);
        assert_eq!(report.trend[4].planned_ahead, 1);

        // §4.3 both baselines exist and have no data.
        assert_eq!(report.comparisons.len(), 2);
        assert!(report.comparisons.iter().all(|row| row.rate.is_none()));
    }

    #[test]
    fn a_week_crossing_a_month_and_a_year_uses_all_seven_days() {
        let todos = vec![todo("2025-12-31", true, ""), todo("2026-01-01", true, "")];
        let report = build(Period::Week, date("2026-01-01"), date("2026-01-04"), &todos);

        assert_eq!(report.window.start, date("2025-12-29"));
        assert_eq!(report.window.end, date("2026-01-04"));
        assert_eq!(report.trend.len(), 7);
        assert_eq!(report.totals.planned, 2);
    }

    #[test]
    fn a_quarter_whose_first_week_starts_in_the_previous_month_clips_it() {
        // Q1 2026 starts Thursday 1 January; its Monday week starts 29 Dec 2025.
        let todos = vec![todo("2025-12-30", true, ""), todo("2026-01-02", true, "")];
        let report = build(
            Period::Quarter,
            date("2026-02-01"),
            date("2026-03-31"),
            &todos,
        );

        assert_eq!(report.trend.first().unwrap().start, date("2026-01-01"));
        assert_eq!(report.trend.first().unwrap().end, date("2026-01-04"));
        assert_eq!(report.totals.planned, 1);
        assert_eq!(report.trend.first().unwrap().planned, 1);
    }

    #[test]
    fn a_leap_year_counts_its_extra_day() {
        let todos = vec![todo("2028-02-29", true, "")];
        let report = build(Period::Year, date("2028-06-01"), date("2028-12-31"), &todos);

        assert_eq!(report.days.elapsed_days, 366);
        assert_eq!(report.trend[1].start, date("2028-02-01"));
        assert_eq!(report.trend[1].planned, 1);
    }

    #[test]
    fn a_partially_elapsed_month_truncates_both_baselines() {
        let report = build(Period::Month, date("2026-12-15"), date("2026-12-03"), &[]);

        assert_eq!(report.days.elapsed_days, 3);
        assert_eq!(report.comparisons[0].start, date("2026-11-01"));
        assert_eq!(report.comparisons[0].end, date("2026-11-03"));
        assert_eq!(report.comparisons[1].start, date("2025-12-01"));
        assert_eq!(report.comparisons[1].end, date("2025-12-03"));
    }

    #[test]
    fn zero_and_hundred_percent_periods_are_both_explicit() {
        let empty = build(Period::Week, date("2026-11-30"), today(), &[]);
        assert_eq!(empty.rate, Some(0));

        let all_done = build(
            Period::Week,
            date("2026-11-30"),
            today(),
            &[todo("2026-11-30", true, "")],
        );
        assert_eq!(all_done.rate, Some(100));
    }

    #[test]
    fn aggregate_rate_is_completed_over_planned_not_a_daily_average() {
        // 30 Nov: 1 done + 1 pending (50%); 1 Dec: 1 done (100%).
        // Aggregate 2/3 = 67%, not the 75% average of the two daily rates.
        let todos = vec![
            todo("2026-11-30", true, ""),
            todo("2026-11-30", false, ""),
            todo("2026-12-01", true, ""),
        ];
        let report = build(Period::Week, date("2026-12-02"), today(), &todos);

        assert_eq!(report.totals.planned, 3);
        assert_eq!(report.totals.completed, 2);
        assert_eq!(report.totals.pending, 1);
        assert_eq!(report.rate, Some(67));
    }

    #[test]
    fn future_todos_count_only_as_planned_ahead() {
        let todos = vec![todo("2026-11-30", true, ""), todo("2026-12-04", false, "")];
        let report = build(Period::Week, date("2026-12-02"), today(), &todos);

        assert_eq!(report.window.elapsed_end, Some(date("2026-12-03")));
        assert_eq!(report.totals.planned, 1);
        assert_eq!(report.totals.completed, 1);
        assert_eq!(report.totals.planned_ahead, 1);
        assert_eq!(report.rate, Some(100));
    }

    #[test]
    fn today_pending_is_counted_and_flagged_in_progress() {
        let todos = vec![todo("2026-12-03", true, ""), todo("2026-12-03", false, "")];
        let report = build(Period::Week, date("2026-12-03"), today(), &todos);

        assert_eq!(report.totals.pending, 1);
        assert!(report.notices.contains(&Notice::TodayInProgress));
    }

    #[test]
    fn day_stats_count_active_perfect_and_missing_days() {
        // Mon..Thu elapsed (today = Thu); Mon perfect, Tue empty, Wed 1 of 2, Thu perfect.
        let todos = vec![
            todo("2026-11-30", true, ""),
            todo("2026-12-02", true, ""),
            todo("2026-12-02", false, ""),
            todo("2026-12-03", true, ""),
        ];
        let report = build(Period::Week, date("2026-12-01"), today(), &todos);

        assert_eq!(report.days.elapsed_days, 4);
        assert_eq!(report.days.active_days, 3);
        assert_eq!(report.days.perfect_days, 2);
        assert_eq!(report.days.without_records, 1);
    }

    #[test]
    fn an_empty_elapsed_period_shows_zero_percent_not_missing_data() {
        let report = build(Period::Week, date("2026-11-10"), today(), &[]);

        assert_eq!(report.window.elapsed_end, Some(date("2026-11-15")));
        assert_eq!(report.totals.planned, 0);
        assert_eq!(report.rate, Some(0));
        assert!(report.notices.contains(&Notice::NoTodos));
        assert!(!report.notices.contains(&Notice::FutureOnly));
    }

    #[test]
    fn a_future_only_period_has_no_rate() {
        let report = build(Period::Week, date("2027-01-15"), today(), &[]);

        assert_eq!(report.window.elapsed_end, None);
        assert_eq!(report.rate, None);
        assert_eq!(report.days.elapsed_days, 0);
        assert!(report.notices.contains(&Notice::FutureOnly));
        assert!(!report.notices.contains(&Notice::NoTodos));
    }

    #[test]
    fn rounds_to_the_nearest_whole_percent_with_halves_up() {
        assert_eq!(rate_of(0, 1), Some(0));
        assert_eq!(rate_of(1, 2), Some(50));
        assert_eq!(rate_of(1, 3), Some(33));
        assert_eq!(rate_of(2, 3), Some(67));
        assert_eq!(rate_of(1, 8), Some(13));
        assert_eq!(rate_of(7, 7), Some(100));
        assert_eq!(rate_of(0, 0), None);
    }

    #[test]
    fn invalid_stored_dates_are_skipped_without_a_panic() {
        let mut broken = todo("2026-11-30", true, "");
        broken.date = "2026-02-30".to_string();
        let report = build(Period::Week, date("2026-11-30"), today(), &[broken]);

        assert_eq!(report.totals.planned, 0);
        assert_eq!(report.rate, Some(0));
    }

    #[test]
    fn blank_descriptions_are_not_recorded_todos() {
        let mut blank = todo("2026-11-30", false, "");
        blank.todo = "   ".to_string();
        let report = build(Period::Week, date("2026-11-30"), today(), &[blank]);

        assert_eq!(report.totals.planned, 0);
        assert_eq!(report.days.active_days, 0);
        assert_eq!(report.rate, Some(0));
    }

    #[test]
    fn stored_date_is_authoritative_over_the_key() {
        // The repository builds the TODO from the key date; the stored `date`
        // wins, so the report buckets this row under 1 Dec, not 30 Nov.
        let mut moved = todo("2026-11-30", true, "");
        moved.date = "2026-12-01".to_string();
        let report = build(Period::Week, date("2026-11-30"), today(), &[moved]);

        assert_eq!(report.window.start, date("2026-11-30"));
        assert_eq!(report.days.active_days, 1);
    }

    #[test]
    fn categories_merge_empty_and_real_uncategorized_with_a_footnote() {
        let todos = vec![
            todo("2026-11-30", true, "Work"),
            todo("2026-11-30", false, "Work"),
            todo("2026-12-01", true, "Personal"),
            todo("2026-12-01", false, ""),
            todo("2026-12-02", true, "  uncategorized  "),
        ];
        let report = build(Period::Week, date("2026-12-02"), today(), &todos);

        assert_eq!(
            report
                .categories
                .iter()
                .map(|row| (row.label.as_str(), row.planned, row.completed, row.rate))
                .collect::<Vec<_>>(),
            vec![
                ("Work", 2, 1, 50),
                ("Uncategorized", 2, 1, 50),
                ("Personal", 1, 1, 100),
            ]
        );
        assert!(report.notices.contains(&Notice::UncategorizedMerged));
    }

    #[test]
    fn category_ties_sort_by_name_with_uncategorized_last() {
        let todos = vec![
            todo("2026-11-30", true, "Beta"),
            todo("2026-11-30", true, "Alpha"),
            todo("2026-11-30", true, ""),
        ];
        let report = build(Period::Week, date("2026-11-30"), today(), &todos);

        let labels: Vec<&str> = report
            .categories
            .iter()
            .map(|row| row.label.as_str())
            .collect();
        assert_eq!(labels, vec!["Alpha", "Beta", "Uncategorized"]);
        // The synthetic bucket comes from the empty category only, so the
        // merge footnote must stay off.
        assert!(!report.notices.contains(&Notice::UncategorizedMerged));
    }

    #[test]
    fn a_category_removed_from_the_catalog_is_still_reported() {
        let todos = vec![todo("2026-11-30", true, "Retired")];
        let report = build(Period::Week, date("2026-11-30"), today(), &todos);

        assert_eq!(report.categories.len(), 1);
        assert_eq!(report.categories[0].label, "Retired");
    }

    #[test]
    fn unused_categories_and_future_todos_are_omitted_from_the_breakdown() {
        let todos = vec![
            todo("2026-11-30", true, "Work"),
            todo("2026-12-05", true, "Future"),
        ];
        let report = build(Period::Week, date("2026-11-30"), today(), &todos);

        assert_eq!(report.categories.len(), 1);
        assert_eq!(report.categories[0].label, "Work");
    }

    #[test]
    fn weekdays_are_grouped_monday_first_for_the_elapsed_window() {
        // Week of 23 Nov 2026, evaluated through Sunday the 29th.
        let sunday = date("2026-11-29");
        let todos = vec![
            todo("2026-11-23", true, ""),  // Monday
            todo("2026-11-24", true, ""),  // Tuesday
            todo("2026-11-24", false, ""), // Tuesday, pending
            todo("2026-11-28", true, ""),  // Saturday
            todo("2026-11-29", true, ""),  // Sunday
        ];
        let report = build(Period::Week, date("2026-11-25"), sunday, &todos);

        assert_eq!(
            report
                .weekdays
                .iter()
                .map(|row| (row.weekday, row.label.as_str(), row.planned, row.rate))
                .collect::<Vec<_>>(),
            vec![
                (1, "Monday", 1, 100),
                (2, "Tuesday", 2, 50),
                (6, "Saturday", 1, 100),
                (7, "Sunday", 1, 100),
            ]
        );
    }

    #[test]
    fn a_missing_stored_weekday_falls_back_to_the_date() {
        let mut broken = todo("2026-11-30", true, ""); // Monday
        broken.weekday = 0;
        let report = build(Period::Week, date("2026-11-30"), today(), &[broken]);

        assert_eq!(report.weekdays.len(), 1);
        assert_eq!(report.weekdays[0].weekday, 1);
        assert_eq!(report.weekdays[0].label, "Monday");
    }

    #[test]
    fn a_week_trend_has_one_bucket_per_day_with_empty_and_future_days_kept() {
        let todos = vec![
            todo("2026-11-30", true, ""),
            todo("2026-12-01", true, ""),
            todo("2026-12-01", false, ""),
            todo("2026-12-04", false, ""), // future
        ];
        let report = build(Period::Week, date("2026-12-02"), today(), &todos);

        assert_eq!(report.trend.len(), 7);
        assert_eq!(report.trend[0].start, date("2026-11-30"));
        assert_eq!(report.trend[6].end, date("2026-12-06"));

        // 30 Nov: 1/1.
        assert_eq!(report.trend[0].rate, Some(100));
        assert_eq!(report.trend[0].planned, 1);
        // 1 Dec: 1/2.
        assert_eq!(report.trend[1].rate, Some(50));
        assert_eq!(report.trend[1].planned, 2);
        // 2 Dec: no records → None, not 0%.
        assert_eq!(report.trend[2].rate, None);
        assert_eq!(report.trend[2].planned, 0);
        // 4 Dec: future, only planned ahead.
        assert!(report.trend[4].is_future);
        assert_eq!(report.trend[4].planned_ahead, 1);
        assert_eq!(report.trend[4].planned, 0);
        assert_eq!(report.trend[4].rate, None);
        // 3 Dec (today) is elapsed, not future.
        assert!(!report.trend[3].is_future);
    }

    #[test]
    fn a_month_trend_keeps_every_calendar_day_including_empty_ones() {
        let todos = vec![todo("2026-11-15", true, ""), todo("2026-11-30", false, "")];
        let report = build(
            Period::Month,
            date("2026-11-15"),
            date("2026-11-30"),
            &todos,
        );

        assert_eq!(report.trend.len(), 30);
        assert_eq!(report.trend[0].start, date("2026-11-01"));
        assert_eq!(report.trend[29].end, date("2026-11-30"));
        assert_eq!(
            report
                .trend
                .iter()
                .filter(|bucket| bucket.planned == 0)
                .count(),
            28
        );
    }

    #[test]
    fn a_quarter_trend_is_clipped_to_the_quarter_and_excludes_outside_todos() {
        let todos = vec![
            todo("2026-09-30", true, ""),  // just outside Q4
            todo("2026-10-01", true, ""),  // first clipped day
            todo("2026-12-31", false, ""), // last clipped day
        ];
        let report = build(
            Period::Quarter,
            date("2026-11-15"),
            date("2026-12-31"),
            &todos,
        );

        assert_eq!(report.trend.first().unwrap().start, date("2026-10-01"));
        assert_eq!(report.trend.first().unwrap().end, date("2026-10-04"));
        assert_eq!(report.trend.last().unwrap().start, date("2026-12-28"));
        assert_eq!(report.trend.last().unwrap().end, date("2026-12-31"));

        let total_planned: u32 = report.trend.iter().map(|bucket| bucket.planned).sum();
        assert_eq!(total_planned, 2);
        assert_eq!(report.totals.planned, 2);
        for bucket in &report.trend {
            assert!(bucket.start >= date("2026-10-01"));
            assert!(bucket.end <= date("2026-12-31"));
        }
    }

    #[test]
    fn a_year_trend_has_twelve_month_buckets_including_empty_months() {
        let todos = vec![todo("2026-08-01", true, ""), todo("2026-12-31", true, "")];
        let report = build(Period::Year, date("2026-08-01"), date("2026-12-31"), &todos);

        assert_eq!(report.trend.len(), 12);
        assert_eq!(report.trend[0].start, date("2026-01-01"));
        assert_eq!(report.trend[0].end, date("2026-01-31"));
        assert_eq!(report.trend[7].rate, Some(100));
        assert_eq!(report.trend[11].rate, Some(100));
        assert_eq!(report.trend[1].rate, None);
    }

    #[test]
    fn a_future_only_period_marks_every_bucket_as_future_with_planned_ahead() {
        let todos = vec![todo("2027-01-13", false, "")];
        let report = build(Period::Week, date("2027-01-13"), today(), &todos);

        assert_eq!(report.trend.len(), 7);
        for bucket in &report.trend {
            assert!(bucket.is_future);
            assert_eq!(bucket.planned, 0);
            assert_eq!(bucket.completed, 0);
            assert_eq!(bucket.rate, None);
        }
        assert_eq!(report.trend[2].planned_ahead, 1);
        assert_eq!(report.totals.planned_ahead, 1);
    }

    #[test]
    fn a_mid_week_report_truncates_both_baselines_to_the_elapsed_length() {
        let report = build(Period::Week, date("2026-11-25"), date("2026-11-25"), &[]);

        assert_eq!(report.days.elapsed_days, 3);
        assert_eq!(report.comparisons.len(), 2);

        let previous = &report.comparisons[0];
        assert_eq!(previous.kind, ComparisonKind::PreviousEquivalent);
        assert_eq!(previous.start, date("2026-11-16"));
        assert_eq!(previous.end, date("2026-11-18"));
        assert!(previous.equal_length);

        let last_year = &report.comparisons[1];
        assert_eq!(last_year.kind, ComparisonKind::SamePeriodLastYear);
        assert_eq!(last_year.start, date("2025-11-24"));
        assert_eq!(last_year.end, date("2025-11-26"));
        assert!(last_year.equal_length);
    }

    #[test]
    fn march_against_february_discloses_the_shorter_baseline() {
        let report = build(Period::Month, date("2026-03-15"), date("2026-03-31"), &[]);

        assert_eq!(report.comparisons.len(), 2);
        let previous = &report.comparisons[0];
        assert_eq!(previous.start, date("2026-02-01"));
        assert_eq!(previous.end, date("2026-02-28"));
        assert!(!previous.equal_length);
        assert!(report.notices.contains(&Notice::BaselineLengthDiffers {
            kind: ComparisonKind::PreviousEquivalent,
            selected_days: 31,
            baseline_days: 28,
        }));

        // March 2025 also has 31 days, so that baseline is equal-length.
        let last_year = &report.comparisons[1];
        assert_eq!(last_year.start, date("2025-03-01"));
        assert_eq!(last_year.end, date("2025-03-31"));
        assert!(last_year.equal_length);
    }

    #[test]
    fn year_mode_renders_a_single_previous_year_comparison() {
        let report = build(Period::Year, date("2026-06-01"), date("2026-12-31"), &[]);

        assert_eq!(report.comparisons.len(), 1);
        let comparison = &report.comparisons[0];
        assert_eq!(comparison.kind, ComparisonKind::PreviousYear);
        assert_eq!(comparison.start, date("2025-01-01"));
        assert_eq!(comparison.end, date("2025-12-31"));
    }

    #[test]
    fn an_empty_baseline_reports_no_data_and_no_delta() {
        let todos = vec![todo("2026-11-30", true, "")];
        let report = build(Period::Week, date("2026-11-30"), today(), &todos);

        for comparison in &report.comparisons {
            assert_eq!(comparison.planned, 0);
            assert_eq!(comparison.rate, None);
            assert_eq!(comparison.delta_points, None);
        }
    }

    #[test]
    fn delta_is_selected_rate_minus_baseline_rate_in_percentage_points() {
        let todos = vec![
            // Selected week, elapsed Mon–Thu: 2 of 4 done = 50%.
            todo("2026-11-30", true, ""),
            todo("2026-11-30", false, ""),
            todo("2026-12-01", true, ""),
            todo("2026-12-01", false, ""),
            // Previous week, capped to Mon–Thu: 1 of 4 done = 25%.
            todo("2026-11-23", true, ""),
            todo("2026-11-23", false, ""),
            todo("2026-11-24", false, ""),
            todo("2026-11-25", false, ""),
        ];
        let report = build(Period::Week, date("2026-11-30"), today(), &todos);

        assert_eq!(report.rate, Some(50));
        let previous = &report.comparisons[0];
        assert_eq!(previous.planned, 4);
        assert_eq!(previous.completed, 1);
        assert_eq!(previous.rate, Some(25));
        assert_eq!(previous.delta_points, Some(25));
    }

    #[test]
    fn a_future_only_period_has_no_comparisons() {
        let report = build(Period::Month, date("2027-01-15"), today(), &[]);

        assert!(report.comparisons.is_empty());
        assert!(
            !report
                .notices
                .iter()
                .any(|notice| matches!(notice, Notice::BaselineLengthDiffers { .. }))
        );
    }

    #[test]
    fn a_perfect_today_extends_the_streak() {
        let todos = vec![
            todo("2026-12-01", true, ""),
            todo("2026-12-02", true, ""),
            todo("2026-12-03", true, ""),
        ];
        let report = build(Period::Week, date("2026-12-03"), today(), &todos);

        assert_eq!(report.streak, Some(3));
    }

    #[test]
    fn an_in_progress_today_does_not_break_the_streak() {
        let todos = vec![
            todo("2026-12-01", true, ""),
            todo("2026-12-02", true, ""),
            todo("2026-12-03", false, ""),
        ];
        let report = build(Period::Week, date("2026-12-03"), today(), &todos);

        assert_eq!(report.streak, Some(2));
        assert!(report.notices.contains(&Notice::TodayInProgress));
    }

    #[test]
    fn an_empty_yesterday_ends_the_streak_at_zero() {
        let todos = vec![todo("2026-12-03", false, "")];
        let report = build(Period::Week, date("2026-12-03"), today(), &todos);

        assert_eq!(report.streak, Some(0));
    }

    #[test]
    fn a_past_period_counts_from_its_last_day_without_a_today_exemption() {
        // Week 16–22 Nov, evaluated today (3 Dec). Only the last day is perfect;
        // the 21st has a pending TODO and breaks the run.
        let todos = vec![
            todo("2026-11-20", true, ""),
            todo("2026-11-21", false, ""),
            todo("2026-11-22", true, ""),
        ];
        let report = build(Period::Week, date("2026-11-18"), today(), &todos);

        assert_eq!(report.streak, Some(1));
    }

    #[test]
    fn the_streak_walks_before_the_selected_window() {
        // Perfect 28–30 Nov (before the selected week) plus 1–2 Dec; today empty.
        let todos = vec![
            todo("2026-11-28", true, ""),
            todo("2026-11-29", true, ""),
            todo("2026-11-30", true, ""),
            todo("2026-12-01", true, ""),
            todo("2026-12-02", true, ""),
        ];
        let report = build(Period::Week, date("2026-12-02"), today(), &todos);

        assert_eq!(report.streak, Some(5));
    }

    #[test]
    fn one_empty_day_breaks_a_long_monthly_run() {
        let mut todos = Vec::new();
        for day in 20..=24 {
            todos.push(todo(&format!("2026-11-{day:02}"), true, ""));
        }
        // 25 Nov stays empty.
        for day in 26..=30 {
            todos.push(todo(&format!("2026-11-{day:02}"), true, ""));
        }
        let report = build(
            Period::Month,
            date("2026-11-15"),
            date("2026-11-30"),
            &todos,
        );

        assert_eq!(report.streak, Some(5));
    }

    #[test]
    fn a_future_only_period_has_no_streak() {
        let report = build(Period::Month, date("2027-01-15"), today(), &[]);

        assert_eq!(report.streak, None);
    }
}
