use chrono::{Datelike, Duration, NaiveDate};

use crate::models::report::{Period, Window};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub window: Window,
    pub previous_equivalent: Option<(NaiveDate, NaiveDate)>,
    pub same_period_last_year: Option<(NaiveDate, NaiveDate)>,
}

pub fn resolve(period: Period, reference: NaiveDate, today: NaiveDate) -> Resolved {
    let (start, end) = window_for(period, reference);
    let elapsed_end = if start > today {
        None
    } else {
        Some(std::cmp::min(end, today))
    };
    let window = Window {
        start,
        end,
        elapsed_end,
    };
    let elapsed = elapsed_days(&window);

    let (previous_equivalent, same_period_last_year) = if elapsed == 0 {
        (None, None)
    } else {
        (
            Some(previous_equivalent(period, reference, elapsed)),
            Some(same_period_last_year(period, reference, elapsed)),
        )
    };

    Resolved {
        window,
        previous_equivalent,
        same_period_last_year,
    }
}

pub fn elapsed_days(window: &Window) -> u32 {
    match window.elapsed_end {
        None => 0,
        Some(end) => (end - window.start).num_days() as u32 + 1,
    }
}

pub fn bucket_boundaries(period: Period, window: &Window) -> Vec<(NaiveDate, NaiveDate)> {
    match period {
        Period::Week | Period::Month => {
            let mut out = Vec::new();
            let mut day = window.start;
            while day <= window.end {
                out.push((day, day));
                day = day.succ_opt().expect("valid date");
            }
            out
        }
        Period::Quarter => {
            let mut out = Vec::new();
            let mut day = week_start(window.start);
            while day <= window.end {
                let bucket_start = std::cmp::max(day, window.start);
                let bucket_end = std::cmp::min(day + Duration::days(6), window.end);
                out.push((bucket_start, bucket_end));
                day = day + Duration::days(7);
            }
            out
        }
        Period::Year => {
            let mut out = Vec::new();
            let mut month = window.start.month();
            let year = window.start.year();
            while month <= 12 {
                let start = NaiveDate::from_ymd_opt(year, month, 1).expect("valid month start");
                let end = month_end(start);
                out.push((start, end));
                if month == 12 {
                    break;
                }
                month += 1;
            }
            out
        }
    }
}

fn previous_equivalent(
    period: Period,
    reference: NaiveDate,
    elapsed: u32,
) -> (NaiveDate, NaiveDate) {
    let prev_reference = match period {
        Period::Week => reference - Duration::days(7),
        Period::Month => shift_months(reference, -1),
        Period::Quarter => shift_months(reference, -3),
        Period::Year => shift_year(reference, -1),
    };
    let (start, end) = window_for(period, prev_reference);
    capped(start, end, elapsed)
}

fn same_period_last_year(
    period: Period,
    reference: NaiveDate,
    elapsed: u32,
) -> (NaiveDate, NaiveDate) {
    let shifted = shift_year(reference, -1);
    let (start, end) = window_for(period, shifted);
    capped(start, end, elapsed)
}

fn capped(start: NaiveDate, end: NaiveDate, elapsed: u32) -> (NaiveDate, NaiveDate) {
    let len = (end - start).num_days() as u32 + 1;
    let take = std::cmp::min(elapsed, len);
    let capped_end = start + Duration::days((take.saturating_sub(1)) as i64);
    (start, capped_end)
}

fn window_for(period: Period, reference: NaiveDate) -> (NaiveDate, NaiveDate) {
    match period {
        Period::Week => {
            let start = week_start(reference);
            (start, start + Duration::days(6))
        }
        Period::Month => {
            let start =
                NaiveDate::from_ymd_opt(reference.year(), reference.month(), 1).expect("valid");
            (start, month_end(start))
        }
        Period::Quarter => {
            let quarter = (reference.month() - 1) / 3;
            let start_month = quarter * 3 + 1;
            let start = NaiveDate::from_ymd_opt(reference.year(), start_month, 1).expect("valid");
            let end_month = start_month + 2;
            let end = month_end(NaiveDate::from_ymd_opt(reference.year(), end_month, 1).unwrap());
            (start, end)
        }
        Period::Year => {
            let start = NaiveDate::from_ymd_opt(reference.year(), 1, 1).expect("valid");
            let end = NaiveDate::from_ymd_opt(reference.year(), 12, 31).expect("valid");
            (start, end)
        }
    }
}

fn week_start(date: NaiveDate) -> NaiveDate {
    let offset = date.weekday().num_days_from_monday() as i64;
    date - Duration::days(offset)
}

fn month_end(start: NaiveDate) -> NaiveDate {
    let (year, month) = if start.month() == 12 {
        (start.year() + 1, 1)
    } else {
        (start.year(), start.month() + 1)
    };
    NaiveDate::from_ymd_opt(year, month, 1)
        .expect("valid next month")
        .pred_opt()
        .expect("valid month end")
}

fn shift_months(date: NaiveDate, delta: i32) -> NaiveDate {
    let total = date.year() * 12 + (date.month() as i32 - 1) + delta;
    let year = total.div_euclid(12);
    let month = (total.rem_euclid(12) + 1) as u32;
    let last = month_end(NaiveDate::from_ymd_opt(year, month, 1).expect("valid"));
    let day = std::cmp::min(date.day(), last.day());
    NaiveDate::from_ymd_opt(year, month, day).expect("valid shifted date")
}

fn shift_year(date: NaiveDate, delta: i32) -> NaiveDate {
    let year = date.year() + delta;
    if date.month() == 2 && date.day() == 29 {
        if let Some(d) = NaiveDate::from_ymd_opt(year, 2, 29) {
            return d;
        }
        return NaiveDate::from_ymd_opt(year, 2, 28).expect("valid feb 28");
    }
    NaiveDate::from_ymd_opt(year, date.month(), date.day()).expect("valid shifted year")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::report::Period;
    use chrono::NaiveDate;

    fn d(v: &str) -> NaiveDate {
        NaiveDate::parse_from_str(v, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn resolves_week_monday_to_sunday() {
        let r = resolve(Period::Week, d("2026-12-03"), d("2026-12-03"));
        assert_eq!(r.window.start, d("2026-11-30"));
        assert_eq!(r.window.end, d("2026-12-06"));
        assert_eq!(r.window.elapsed_end, Some(d("2026-12-03")));
        assert_eq!(elapsed_days(&r.window), 4);
    }

    #[test]
    fn resolves_month_and_quarter() {
        let m = resolve(Period::Month, d("2026-11-15"), d("2026-12-05"));
        assert_eq!(m.window.start, d("2026-11-01"));
        assert_eq!(m.window.end, d("2026-11-30"));
        let q = resolve(Period::Quarter, d("2026-11-15"), d("2026-12-05"));
        assert_eq!(q.window.start, d("2026-10-01"));
        assert_eq!(q.window.end, d("2026-12-31"));
    }

    #[test]
    fn leap_day_baseline_clamps() {
        let r = resolve(Period::Month, d("2028-02-29"), d("2028-02-29"));
        let same = r.same_period_last_year.unwrap();
        assert_eq!(same.0, d("2027-02-01"));
        assert_eq!(same.1, d("2027-02-28"));
    }

    #[test]
    fn future_only_has_no_elapsed_and_no_baselines() {
        let r = resolve(Period::Month, d("2027-01-15"), d("2026-12-03"));
        assert_eq!(r.window.elapsed_end, None);
        assert_eq!(elapsed_days(&r.window), 0);
        assert_eq!(r.previous_equivalent, None);
        assert_eq!(r.same_period_last_year, None);
    }

    #[test]
    fn bucket_boundaries_quarter_are_clipped() {
        let r = resolve(Period::Quarter, d("2026-11-15"), d("2026-12-05"));
        let buckets = bucket_boundaries(Period::Quarter, &r.window);
        assert_eq!(buckets.first().unwrap().0, d("2026-10-01"));
        assert_eq!(buckets.last().unwrap().1, d("2026-12-31"));
    }
}
