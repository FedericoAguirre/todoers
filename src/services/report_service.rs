use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};

use super::report_period;
use crate::models::report::{
    Bucket, Comparison, ComparisonKind, DayStats, GroupRow, Notice, Period, Report, Totals,
    WeekdayRow, Window,
};
use crate::models::todo::Todo;

pub fn build(period: Period, reference: NaiveDate, today: NaiveDate, todos: &[Todo]) -> Report {
    let resolved = report_period::resolve(period, reference, today);
    let window = resolved.window;

    let mut totals = Totals {
        planned: 0,
        completed: 0,
        pending: 0,
        planned_ahead: 0,
    };
    let mut elapsed_dates: BTreeMap<NaiveDate, (u32, u32)> = BTreeMap::new();
    let mut all_day_counts: BTreeMap<NaiveDate, (u32, u32)> = BTreeMap::new();
    let mut categories_map: BTreeMap<String, (String, u32, u32, bool)> = BTreeMap::new();
    let mut weekdays_map: BTreeMap<u8, (u32, u32)> = BTreeMap::new();

    for todo in todos {
        let Ok(date) = NaiveDate::parse_from_str(&todo.date, "%Y-%m-%d") else {
            continue;
        };
        let done = todo.is_done;
        let entry = all_day_counts.entry(date).or_insert((0, 0));
        entry.0 += 1;
        if done {
            entry.1 += 1;
        }

        let in_elapsed = is_in_elapsed(date, &window);
        let in_future = is_in_future(date, &window);

        if in_elapsed {
            totals.planned += 1;
            if done {
                totals.completed += 1;
            } else {
                totals.pending += 1;
            }
            let d = elapsed_dates.entry(date).or_insert((0, 0));
            d.0 += 1;
            if done {
                d.1 += 1;
            }

            let raw_cat = if todo.category.trim().is_empty() {
                "Uncategorized".to_string()
            } else {
                todo.category.trim().to_string()
            };
            let key = raw_cat.to_lowercase();
            let is_uncategorized = key == "uncategorized";
            let cat_entry = categories_map.entry(key.clone()).or_insert((
                raw_cat.clone(),
                0,
                0,
                is_uncategorized,
            ));
            cat_entry.1 += 1;
            if done {
                cat_entry.2 += 1;
            }
            if is_uncategorized {
                cat_entry.3 = true;
                cat_entry.0 = "Uncategorized".to_string();
            }

            let wd = date.weekday().number_from_monday() as u8;
            let wd_entry = weekdays_map.entry(wd).or_insert((0, 0));
            wd_entry.0 += 1;
            if done {
                wd_entry.1 += 1;
            }
        } else if in_future {
            totals.planned_ahead += 1;
        }
    }

    let elapsed = report_period::elapsed_days(&window);
    let active_days = elapsed_dates.len() as u32;
    let perfect_days = elapsed_dates
        .values()
        .filter(|(p, c)| *p > 0 && *p == *c)
        .count() as u32;
    let days = DayStats {
        elapsed_days: elapsed,
        active_days,
        perfect_days,
        without_records: elapsed.saturating_sub(active_days),
    };

    let rate = if window.elapsed_end.is_none() {
        None
    } else {
        Some(rate_of(totals.completed, totals.planned).unwrap_or(0))
    };

    let mut notices = Vec::new();
    if window.elapsed_end.is_none() {
        notices.push(Notice::FutureOnly);
    }
    if window.elapsed_end.is_some() && totals.planned == 0 {
        notices.push(Notice::NoTodos);
    }
    if totals.planned == 0 && totals.planned_ahead > 0 {
        notices.push(Notice::PlannedAheadOnly);
    }
    if window.start <= today && today <= window.end {
        let today_counts = all_day_counts.get(&today).copied().unwrap_or((0, 0));
        if today_counts.0 == 0 || today_counts.1 < today_counts.0 {
            notices.push(Notice::TodayInProgress);
        }
    }
    let uncategorized_merged = categories_map
        .get("uncategorized")
        .map(|(label, _, _, _)| label == "Uncategorized")
        .unwrap_or(false)
        && todos.iter().any(|t| {
            t.category.trim().eq_ignore_ascii_case("uncategorized") && !t.category.trim().is_empty()
        })
        && todos.iter().any(|t| t.category.trim().is_empty());
    if uncategorized_merged {
        notices.push(Notice::UncategorizedMerged);
    }

    let categories = build_categories(categories_map);
    let weekdays = build_weekdays(weekdays_map);
    let trend = build_trend(period, &window, todos);
    let (comparisons, mut comparison_notices) =
        build_comparisons(period, &window, today, &resolved, todos, rate);
    notices.append(&mut comparison_notices);
    let streak = build_streak(&window, today, &all_day_counts);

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

fn is_in_elapsed(date: NaiveDate, window: &Window) -> bool {
    match window.elapsed_end {
        None => false,
        Some(end) => date >= window.start && date <= end,
    }
}

fn is_in_future(date: NaiveDate, window: &Window) -> bool {
    match window.elapsed_end {
        None => date >= window.start && date <= window.end,
        Some(elapsed_end) => date > elapsed_end && date <= window.end,
    }
}

fn rate_of(completed: u32, planned: u32) -> Option<u8> {
    if planned == 0 {
        return None;
    }
    Some(((completed * 100 + planned / 2) / planned) as u8)
}

fn build_categories(map: BTreeMap<String, (String, u32, u32, bool)>) -> Vec<GroupRow> {
    let mut rows: Vec<GroupRow> = map
        .into_values()
        .filter(|(_, planned, _, _)| *planned > 0)
        .map(|(label, planned, completed, _)| GroupRow {
            rate: rate_of(completed, planned).unwrap_or(0),
            label,
            planned,
            completed,
        })
        .collect();
    rows.sort_by(|a, b| {
        b.planned
            .cmp(&a.planned)
            .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
            .then_with(|| {
                let a_uncat = a.label.eq_ignore_ascii_case("uncategorized");
                let b_uncat = b.label.eq_ignore_ascii_case("uncategorized");
                a_uncat.cmp(&b_uncat)
            })
    });
    rows
}

fn build_weekdays(map: BTreeMap<u8, (u32, u32)>) -> Vec<WeekdayRow> {
    let names = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    map.into_iter()
        .map(|(weekday, (planned, completed))| WeekdayRow {
            weekday,
            label: names[(weekday.saturating_sub(1)) as usize].to_string(),
            planned,
            completed,
            rate: rate_of(completed, planned).unwrap_or(0),
        })
        .collect()
}

fn build_trend(period: Period, window: &Window, todos: &[Todo]) -> Vec<Bucket> {
    let boundaries = report_period::bucket_boundaries(period, window);
    boundaries
        .into_iter()
        .map(|(start, end)| {
            let mut planned = 0;
            let mut completed = 0;
            let mut planned_ahead = 0;
            for todo in todos {
                let Ok(date) = NaiveDate::parse_from_str(&todo.date, "%Y-%m-%d") else {
                    continue;
                };
                if date < start || date > end {
                    continue;
                }
                let in_elapsed = is_in_elapsed(date, window);
                let in_future = is_in_future(date, window);
                if in_elapsed {
                    planned += 1;
                    if todo.is_done {
                        completed += 1;
                    }
                } else if in_future {
                    planned_ahead += 1;
                }
            }
            let is_future = start > window.elapsed_end.unwrap_or(NaiveDate::MIN);
            Bucket {
                start,
                end,
                planned,
                completed,
                planned_ahead,
                rate: rate_of(completed, planned),
                is_future,
            }
        })
        .collect()
}

fn build_comparisons(
    period: Period,
    window: &Window,
    _today: NaiveDate,
    resolved: &report_period::Resolved,
    todos: &[Todo],
    selected_rate: Option<u8>,
) -> (Vec<Comparison>, Vec<Notice>) {
    if window.elapsed_end.is_none() {
        return (vec![], vec![]);
    }
    let selected_elapsed = report_period::elapsed_days(window);
    let mut out = Vec::new();
    let mut notices = Vec::new();

    let mut kinds: Vec<(ComparisonKind, Option<(NaiveDate, NaiveDate)>)> = vec![
        (
            ComparisonKind::PreviousEquivalent,
            resolved.previous_equivalent,
        ),
        (
            ComparisonKind::SamePeriodLastYear,
            resolved.same_period_last_year,
        ),
    ];
    if period == Period::Year {
        kinds = vec![(ComparisonKind::PreviousYear, resolved.previous_equivalent)];
    }

    for (kind, maybe_window) in kinds {
        let Some((start, end)) = maybe_window else {
            continue;
        };
        let mut planned = 0;
        let mut completed = 0;
        for todo in todos {
            let Ok(date) = NaiveDate::parse_from_str(&todo.date, "%Y-%m-%d") else {
                continue;
            };
            if date >= start && date <= end {
                planned += 1;
                if todo.is_done {
                    completed += 1;
                }
            }
        }
        let rate = rate_of(completed, planned);
        let delta_points = match (selected_rate, rate) {
            (Some(s), Some(b)) => Some(s as i16 - b as i16),
            _ => None,
        };
        let baseline_days = (end - start).num_days() as u32 + 1;
        let equal_length = baseline_days == selected_elapsed;
        if !equal_length {
            notices.push(Notice::BaselineLengthDiffers {
                kind,
                selected_days: selected_elapsed,
                baseline_days,
            });
        }
        out.push(Comparison {
            kind,
            start,
            end,
            planned,
            completed,
            rate,
            delta_points,
            equal_length,
        });
    }
    (out, notices)
}

fn build_streak(
    window: &Window,
    today: NaiveDate,
    day_counts: &BTreeMap<NaiveDate, (u32, u32)>,
) -> Option<u32> {
    let elapsed_end = window.elapsed_end?;
    let mut end = if window.start <= today && today <= window.end {
        today
    } else {
        elapsed_end
    };

    if window.start <= today && today <= window.end {
        let today_counts = day_counts.get(&today).copied().unwrap_or((0, 0));
        let today_perfect = today_counts.0 > 0 && today_counts.0 == today_counts.1;
        if !today_perfect {
            end = today.pred_opt()?;
        }
    }

    let mut count = 0_u32;
    let mut cursor = end;
    loop {
        let Some((planned, completed)) = day_counts.get(&cursor).copied() else {
            break;
        };
        if planned == 0 || planned != completed {
            break;
        }
        count += 1;
        let Some(prev) = cursor.pred_opt() else {
            break;
        };
        cursor = prev;
    }
    Some(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::report::Period;
    use chrono::NaiveDate;

    fn d(v: &str) -> NaiveDate {
        NaiveDate::parse_from_str(v, "%Y-%m-%d").unwrap()
    }

    fn todo(date: &str, done: bool, category: &str) -> Todo {
        Todo::new(date, "task", 1, done, category).unwrap()
    }

    #[test]
    fn computes_aggregate_rate_and_pending() {
        let todos = vec![
            todo("2026-12-01", true, "Work"),
            todo("2026-12-01", false, "Work"),
            todo("2026-12-02", true, "Work"),
        ];
        let report = build(Period::Week, d("2026-12-03"), d("2026-12-03"), &todos);
        assert_eq!(report.totals.planned, 3);
        assert_eq!(report.totals.completed, 2);
        assert_eq!(report.totals.pending, 1);
        assert_eq!(report.rate, Some(67));
    }

    #[test]
    fn future_only_period_has_no_rate() {
        let todos = vec![todo("2027-01-10", false, "Work")];
        let report = build(Period::Month, d("2027-01-15"), d("2026-12-03"), &todos);
        assert_eq!(report.rate, None);
        assert_eq!(report.totals.planned_ahead, 1);
        assert!(report.comparisons.is_empty());
        assert_eq!(report.streak, None);
    }

    #[test]
    fn streak_exempts_in_progress_today() {
        let todos = vec![
            todo("2026-12-01", true, "Work"),
            todo("2026-12-02", true, "Work"),
            todo("2026-12-03", false, "Work"), // today pending
        ];
        let report = build(Period::Week, d("2026-12-03"), d("2026-12-03"), &todos);
        assert_eq!(report.streak, Some(2));
    }
}
