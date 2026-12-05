//! Reports page: period form, notices, summary card, comparisons, the category /
//! weekday / detail tables, and the trend section with its text equivalent and
//! SVG download.
//!
//! The page is a live view of the data store (§5): every number comes from the
//! already-resolved [`Report`], so this module formats and labels but never
//! recomputes a metric or does date arithmetic. `render_body` returns exactly the
//! `<main id="report-body">` fragment the HTMX period form swaps in.

use axum::response::Html;

use super::html::escape;
use super::nav_view::Active;
use super::report_chart_view;
use crate::models::report::{Bucket, Comparison, ComparisonKind, Notice, Period, Report};

/// Full page, rendered inside the shared layout with the Reports entry active.
pub fn render(report: &Report, todos_href: &str) -> Html<String> {
    let title = format!("Reports — {}", period_label(report.period));
    super::layout::page(&title, render_body(report), Active::Reports, todos_href)
}

/// The `<main id="report-body">` fragment, in the §7.7 order:
/// form → notices → summary (rate, counts, day stats, streak) → comparisons →
/// category table → trend + download → weekday table → detail table.
pub fn render_body(report: &Report) -> String {
    format!(
        r##"<main id="report-body" class="page report-page">
{header}
{form}
<div aria-live="polite">
{notices}
{summary}
</div>
{comparisons}
{categories}
{trend}
{weekdays}
{detail}
</main>"##,
        header = render_header(report),
        form = render_form(report),
        notices = render_notices(report),
        summary = render_summary(report),
        comparisons = render_comparisons(report),
        categories = render_categories(report),
        trend = render_trend(report),
        weekdays = render_weekdays(report),
        detail = render_detail(report),
    )
}

/// The only sanctioned 5xx surface (§7.4): an accessible message and a retry
/// link. It never shows zeros, because a store failure is not an empty report.
pub fn render_unavailable(current_location: &str) -> Html<String> {
    let body = format!(
        r##"<main class="page report-page report-unavailable">
  <header class="page-header">
    <h1>Report unavailable</h1>
  </header>
  <p class="report-note">The data store could not be read, so this report cannot be shown.
    No figures are displayed rather than showing zeros.</p>
  <p><a href="{location}">Try again</a></p>
</main>"##,
        location = escape(current_location),
    );

    super::layout::page("Reports unavailable", body, Active::Reports, "/")
}

/// `Week`, `Month`, `Quarter`, `Year` — used for the page title and headings.
fn period_label(period: Period) -> &'static str {
    match period {
        Period::Week => "Week",
        Period::Month => "Month",
        Period::Quarter => "Quarter",
        Period::Year => "Year",
    }
}

fn render_header(report: &Report) -> String {
    format!(
        r##"<header class="page-header">
  <h1>Reports</h1>
  <p class="report-note">{period} report: {range}</p>
</header>"##,
        period = period_label(report.period),
        range = escape(&window_range(report)),
    )
}

fn window_range(report: &Report) -> String {
    format!(
        "{} to {}",
        report.window.start.format("%-d %b %Y"),
        report.window.end.format("%-d %b %Y")
    )
}

/// Native, JavaScript-free period form. HTMX only upgrades it to a partial swap.
fn render_form(report: &Report) -> String {
    let periods = [
        (Period::Week, "Week"),
        (Period::Month, "Month"),
        (Period::Quarter, "Quarter"),
        (Period::Year, "Year"),
    ];
    let options: String = periods
        .iter()
        .map(|(period, label)| {
            let selected = if *period == report.period {
                " selected"
            } else {
                ""
            };
            format!(
                "\n      <option value=\"{}\"{}>{}</option>",
                period.as_str(),
                selected,
                label
            )
        })
        .collect();

    format!(
        r##"<form class="report-form" method="get" action="/reports" hx-get="/reports" hx-target="#report-body" hx-swap="outerHTML" hx-push-url="true">
  <label for="period">Period</label>
  <select id="period" name="period">{options}
  </select>
  <input type="hidden" name="date" value="{date}">
  <button type="submit">View report</button>
</form>"##,
        options = options,
        date = escape(&report.reference.format("%Y-%m-%d").to_string()),
    )
}

/// Wording lives here, once; `UncategorizedMerged` and `BaselineLengthDiffers`
/// are owned by the blocks they explain, so they are not repeated as notices.
fn notice_text(notice: &Notice) -> Option<&'static str> {
    match notice {
        Notice::TodayInProgress => {
            Some("Today is in progress; it counts as pending and does not break the streak.")
        }
        Notice::InvalidDate => Some("That date is not valid; showing today instead."),
        Notice::NoTodos => Some("No TODOs recorded in this period."),
        Notice::PlannedAheadOnly => Some("Only future TODOs are recorded in this period."),
        Notice::FutureOnly => {
            Some("This period is entirely in the future; performance metrics are unavailable.")
        }
        Notice::UncategorizedMerged | Notice::BaselineLengthDiffers { .. } => None,
    }
}

fn render_notices(report: &Report) -> String {
    let mut items = String::new();
    for notice in &report.notices {
        if let Some(text) = notice_text(notice) {
            items.push_str(&format!(
                "\n  <p class=\"report-notice\" role=\"status\">{}</p>",
                escape(text)
            ));
        }
    }

    if items.is_empty() {
        return String::new();
    }

    format!(
        r##"<div class="report-notices">{items}
</div>"##,
        items = items
    )
}

fn has_notice(report: &Report, matches_notice: impl Fn(&Notice) -> bool) -> bool {
    report.notices.iter().any(matches_notice)
}

fn has_today_in_progress(report: &Report) -> bool {
    has_notice(report, |notice| matches!(notice, Notice::TodayInProgress))
}

fn has_uncategorized_merged(report: &Report) -> bool {
    has_notice(report, |notice| {
        matches!(notice, Notice::UncategorizedMerged)
    })
}

/// One row of a definition list, used by the summary and the comparisons.
fn stat(label: &str, value: &str) -> String {
    format!(
        r##"<div class="report-stat"><dt>{label}</dt><dd>{value}</dd></div>"##,
        label = escape(label),
        value = value,
    )
}

fn percent(value: u8) -> String {
    format!("{value}%")
}

fn rate_text(rate: Option<u8>) -> String {
    match rate {
        Some(value) => percent(value),
        None => "Not available".to_string(),
    }
}

fn day_count(days: u32) -> String {
    if days == 1 {
        "1 day".to_string()
    } else {
        format!("{days} days")
    }
}

/// The summary card. The rate is the focal figure; counts always accompany it,
/// and the streak and its §4.5 rule live here rather than in a separate block.
fn render_summary(report: &Report) -> String {
    let rate = format!(
        r##"<div class="report-stat report-rate"><dt>Completion rate</dt><dd><span class="report-rate-value">{rate}</span></dd></div>"##,
        rate = rate_text(report.rate),
    );
    let streak_value = match report.streak {
        Some(days) => day_count(days),
        None => "Unavailable".to_string(),
    };
    let today_note = if has_today_in_progress(report) {
        " Today is in progress, so it neither extends nor breaks the streak."
    } else {
        ""
    };
    let streak = format!(
        r##"<div class="report-stat report-streak"><dt>Current streak</dt><dd><span class="report-streak-value">{value}</span> <span class="report-note">The streak counts consecutive days that each record at least one TODO and complete every one of them. An empty or imperfect day breaks it; an in-progress today does not.{today}</span></dd></div>"##,
        value = streak_value,
        today = today_note,
    );

    format!(
        r##"<section class="report-summary" aria-labelledby="report-summary-heading">
  <h2 id="report-summary-heading">Summary</h2>
  <dl class="report-stats">
    {rate}
    {planned}
    {completed}
    {pending}
    {planned_ahead}
    {active_days}
    {perfect_days}
    {without_records}
    {streak}
  </dl>
</section>"##,
        rate = rate,
        planned = stat("Planned", &report.totals.planned.to_string()),
        completed = stat("Completed", &report.totals.completed.to_string()),
        pending = stat("Pending", &report.totals.pending.to_string()),
        planned_ahead = stat("Planned ahead", &report.totals.planned_ahead.to_string()),
        active_days = stat("Active days", &report.days.active_days.to_string()),
        perfect_days = stat("Perfect days", &report.days.perfect_days.to_string()),
        without_records = stat(
            "Days without records",
            &report.days.without_records.to_string()
        ),
        streak = streak,
    )
}

fn comparison_label(kind: ComparisonKind) -> &'static str {
    match kind {
        ComparisonKind::PreviousEquivalent => "Previous equivalent period",
        ComparisonKind::SamePeriodLastYear => "Same period last year",
        ComparisonKind::PreviousYear => "Previous year (same period last year)",
    }
}

/// `+12 pts` / `−5 pts` visually, with the full sentence for assistive tech.
fn delta_markup(delta: Option<i16>) -> String {
    match delta {
        None => r##"<span class="report-delta">No data</span>"##.to_string(),
        Some(0) => r##"<span class="report-delta" aria-hidden="true">0 pts</span><span class="sr-only">no change</span>"##.to_string(),
        Some(points) if points > 0 => format!(
            r##"<span class="report-delta" aria-hidden="true">+{points} pts</span><span class="sr-only">{points} percentage points higher</span>"##,
        ),
        Some(points) => {
            let magnitude = i32::from(points).abs();
            format!(
                r##"<span class="report-delta" aria-hidden="true">−{magnitude} pts</span><span class="sr-only">{magnitude} percentage points lower</span>"##,
            )
        }
    }
}

/// §4.3: the actual window plus, when the baseline is shorter, both lengths.
fn length_note(report: &Report, comparison: &Comparison) -> String {
    if comparison.equal_length {
        return String::new();
    }

    let lengths = report.notices.iter().find_map(|notice| match notice {
        Notice::BaselineLengthDiffers {
            kind,
            selected_days,
            baseline_days,
        } if *kind == comparison.kind => Some((*selected_days, *baseline_days)),
        _ => None,
    });

    let text = match lengths {
        Some((selected_days, baseline_days)) => format!(
            "Not equal-length: this baseline covers {}; the selected period has {} elapsed. The delta is shown for reference only.",
            day_count(baseline_days),
            day_count(selected_days),
        ),
        None => "Not equal-length: this baseline covers a shorter window than the selected period, so the delta is shown for reference only.".to_string(),
    };

    format!(r##"<p class="report-note">{}</p>"##, escape(&text))
}

fn render_comparisons(report: &Report) -> String {
    if report.comparisons.is_empty() {
        return String::new();
    }

    let mut items = String::new();
    for comparison in &report.comparisons {
        items.push_str(&format!(
            r##"<article class="report-comparison">
    <h3 class="report-comparison-label">{label}</h3>
    <p class="report-note">Window: {start} to {end}</p>
    <dl class="report-stats">
      {planned}
      {completed}
      {rate}
      <div class="report-stat"><dt>Change</dt><dd>{delta}</dd></div>
    </dl>
    {length_note}
  </article>"##,
            label = escape(comparison_label(comparison.kind)),
            start = comparison.start.format("%-d %b %Y"),
            end = comparison.end.format("%-d %b %Y"),
            planned = stat("Planned", &comparison.planned.to_string()),
            completed = stat("Completed", &comparison.completed.to_string()),
            rate = stat("Completion rate", &rate_text(comparison.rate)),
            delta = delta_markup(comparison.delta_points),
            length_note = length_note(report, comparison),
        ));
    }

    format!(
        r##"<section class="report-comparisons" aria-labelledby="report-comparisons-heading">
  <h2 id="report-comparisons-heading">Comparisons</h2>
  {items}
</section>"##,
        items = items,
    )
}

fn render_categories(report: &Report) -> String {
    let mut rows = String::new();
    for row in &report.categories {
        rows.push_str(&format!(
            r##"<tr><th scope="row">{label}</th><td data-label="Planned">{planned}</td><td data-label="Completed">{completed}</td><td data-label="Completion rate">{rate}</td></tr>"##,
            label = escape(&row.label),
            planned = row.planned,
            completed = row.completed,
            rate = percent(row.rate),
        ));
    }

    let empty = if report.categories.is_empty() {
        r##"<p class="report-note">No category data in this period.</p>"##
    } else {
        ""
    };
    let footnote = if has_uncategorized_merged(report) {
        r##"<p class="report-note">The Uncategorized bucket also includes a real category with that name.</p>"##
    } else {
        ""
    };

    format!(
        r##"<table class="report-table report-categories">
  <caption>Completion by category</caption>
  <thead>
    <tr><th scope="col">Category</th><th scope="col">Planned</th><th scope="col">Completed</th><th scope="col">Completion rate</th></tr>
  </thead>
  <tbody>
    {rows}
  </tbody>
</table>
{empty}{footnote}"##,
        rows = rows,
        empty = empty,
        footnote = footnote,
    )
}

fn render_weekdays(report: &Report) -> String {
    let mut rows = String::new();
    for row in &report.weekdays {
        rows.push_str(&format!(
            r##"<tr><th scope="row">{label}</th><td data-label="Planned">{planned}</td><td data-label="Completed">{completed}</td><td data-label="Completion rate">{rate}</td></tr>"##,
            label = escape(&row.label),
            planned = row.planned,
            completed = row.completed,
            rate = percent(row.rate),
        ));
    }

    let empty = if report.weekdays.is_empty() {
        r##"<p class="report-note">No weekday data in this period.</p>"##
    } else {
        ""
    };

    format!(
        r##"<table class="report-table report-weekdays">
  <caption>Completion by weekday</caption>
  <thead>
    <tr><th scope="col">Weekday</th><th scope="col">Planned</th><th scope="col">Completed</th><th scope="col">Completion rate</th></tr>
  </thead>
  <tbody>
    {rows}
  </tbody>
</table>
{empty}"##,
        rows = rows,
        empty = empty,
    )
}

/// `Mon 1 Dec` (day buckets), `Week of 30 Nov` (quarter), `December 2026` (year).
fn bucket_label(period: Period, bucket: &Bucket) -> String {
    match period {
        Period::Week | Period::Month => bucket.start.format("%a %-d %b").to_string(),
        Period::Quarter => format!("Week of {}", bucket.start.format("%-d %b")),
        Period::Year => bucket.start.format("%B %Y").to_string(),
    }
}

/// The detail table uses the same granularity with a singular range.
fn detail_label(period: Period, bucket: &Bucket) -> String {
    match period {
        Period::Week | Period::Month => bucket.start.format("%-d %b").to_string(),
        Period::Quarter => format!("Week of {}", bucket.start.format("%-d %b")),
        Period::Year => bucket.start.format("%B %Y").to_string(),
    }
}

fn granularity_noun(period: Period) -> &'static str {
    match period {
        Period::Week | Period::Month => "day",
        Period::Quarter => "week",
        Period::Year => "month",
    }
}

fn render_trend(report: &Report) -> String {
    let chart = report_chart_view::render(report, report_chart_view::Mode::Inline);
    let download_href = escape(&format!(
        "/reports/trend.svg?period={}&date={}",
        report.period.as_str(),
        report.reference.format("%Y-%m-%d"),
    ));
    let download = format!(
        r##"<a class="report-download" href="{href}" download>Download trend chart as SVG, {period}, {range}</a>"##,
        href = download_href,
        period = report.period.as_str(),
        range = escape(&window_range(report)),
    );

    let mut rows = String::new();
    for bucket in &report.trend {
        let planned_ahead = if bucket.is_future {
            format!(
                r##" <span class="report-note">Planned ahead: {}</span>"##,
                bucket.planned_ahead
            )
        } else {
            String::new()
        };
        rows.push_str(&format!(
            r##"<tr><th scope="row">{label}{ahead}</th><td data-label="Planned">{planned}</td><td data-label="Completed">{completed}</td><td data-label="Completion rate">{rate}</td></tr>"##,
            label = escape(&bucket_label(report.period, bucket)),
            ahead = planned_ahead,
            planned = bucket.planned,
            completed = bucket.completed,
            rate = rate_text(bucket.rate),
        ));
    }

    let empty = if report.trend.is_empty() {
        r##"<p class="report-note">No TODOs recorded in this period, so the chart is empty.</p>"##
    } else {
        ""
    };

    format!(
        r##"<section class="report-trend" aria-labelledby="report-trend-heading">
  <h2 id="report-trend-heading">Trend</h2>
  {empty}
  <div class="report-chart">{chart}</div>
  <p>{download}</p>
  <details id="trend-data">
    <summary>Trend data</summary>
    <table class="report-table">
      <caption>Trend data by {noun}</caption>
      <thead>
        <tr><th scope="col">Period</th><th scope="col">Planned</th><th scope="col">Completed</th><th scope="col">Completion rate</th></tr>
      </thead>
      <tbody>
        {rows}
      </tbody>
    </table>
  </details>
</section>"##,
        empty = empty,
        chart = chart,
        download = download,
        noun = granularity_noun(report.period),
        rows = rows,
    )
}

fn render_detail(report: &Report) -> String {
    let mut rows = String::new();
    for bucket in &report.trend {
        rows.push_str(&format!(
            r##"<tr><th scope="row" data-label="Period">{label}</th><td data-label="Planned">{planned}</td><td data-label="Completed">{completed}</td><td data-label="Completion rate">{rate}</td></tr>"##,
            label = escape(&detail_label(report.period, bucket)),
            planned = bucket.planned,
            completed = bucket.completed,
            rate = rate_text(bucket.rate),
        ));
    }

    let empty = if report.trend.is_empty() {
        r##"<p class="report-note">No detail rows in this period.</p>"##
    } else {
        ""
    };

    format!(
        r##"<table class="report-table report-detail">
  <caption>Detail by {noun}</caption>
  <thead>
    <tr><th scope="col">Period</th><th scope="col">Planned</th><th scope="col">Completed</th><th scope="col">Completion rate</th></tr>
  </thead>
  <tbody>
    {rows}
  </tbody>
</table>
{empty}"##,
        noun = granularity_noun(report.period),
        rows = rows,
        empty = empty,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::report::{DayStats, GroupRow, Totals, WeekdayRow, Window};
    use chrono::NaiveDate;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn bucket(
        start: NaiveDate,
        end: NaiveDate,
        planned: u32,
        completed: u32,
        planned_ahead: u32,
        rate: Option<u8>,
        is_future: bool,
    ) -> Bucket {
        Bucket {
            start,
            end,
            planned,
            completed,
            planned_ahead,
            rate,
            is_future,
        }
    }

    /// Thursday 3 Dec 2026, week window 30 Nov – 6 Dec, two baselines (one with
    /// no data and an unequal length), a merged Uncategorized bucket.
    fn report_fixture() -> Report {
        Report {
            period: Period::Week,
            reference: date(2026, 12, 3),
            today: date(2026, 12, 3),
            window: Window {
                start: date(2026, 11, 30),
                end: date(2026, 12, 6),
                elapsed_end: Some(date(2026, 12, 3)),
            },
            totals: Totals {
                planned: 8,
                completed: 5,
                pending: 3,
                planned_ahead: 2,
            },
            rate: Some(63),
            days: DayStats {
                elapsed_days: 4,
                active_days: 3,
                perfect_days: 1,
                without_records: 1,
            },
            streak: Some(2),
            categories: vec![
                GroupRow {
                    label: "Work".to_string(),
                    planned: 4,
                    completed: 3,
                    rate: 75,
                },
                GroupRow {
                    label: "Uncategorized".to_string(),
                    planned: 2,
                    completed: 1,
                    rate: 50,
                },
            ],
            weekdays: vec![
                WeekdayRow {
                    weekday: 1,
                    label: "Monday".to_string(),
                    planned: 2,
                    completed: 2,
                    rate: 100,
                },
                WeekdayRow {
                    weekday: 2,
                    label: "Tuesday".to_string(),
                    planned: 1,
                    completed: 0,
                    rate: 0,
                },
                WeekdayRow {
                    weekday: 4,
                    label: "Thursday".to_string(),
                    planned: 1,
                    completed: 1,
                    rate: 100,
                },
            ],
            trend: vec![
                bucket(
                    date(2026, 11, 30),
                    date(2026, 11, 30),
                    2,
                    2,
                    0,
                    Some(100),
                    false,
                ),
                bucket(
                    date(2026, 12, 1),
                    date(2026, 12, 1),
                    1,
                    0,
                    0,
                    Some(0),
                    false,
                ),
                bucket(
                    date(2026, 12, 2),
                    date(2026, 12, 2),
                    1,
                    1,
                    0,
                    Some(100),
                    false,
                ),
                bucket(
                    date(2026, 12, 3),
                    date(2026, 12, 3),
                    1,
                    1,
                    0,
                    Some(100),
                    false,
                ),
                bucket(date(2026, 12, 4), date(2026, 12, 4), 0, 0, 1, None, true),
                bucket(date(2026, 12, 5), date(2026, 12, 5), 0, 0, 1, None, true),
                bucket(date(2026, 12, 6), date(2026, 12, 6), 0, 0, 0, None, true),
            ],
            comparisons: vec![
                Comparison {
                    kind: ComparisonKind::PreviousEquivalent,
                    start: date(2026, 11, 23),
                    end: date(2026, 11, 29),
                    planned: 6,
                    completed: 3,
                    rate: Some(50),
                    delta_points: Some(13),
                    equal_length: true,
                },
                Comparison {
                    kind: ComparisonKind::SamePeriodLastYear,
                    start: date(2025, 12, 1),
                    end: date(2025, 12, 3),
                    planned: 0,
                    completed: 0,
                    rate: None,
                    delta_points: None,
                    equal_length: false,
                },
            ],
            notices: vec![
                Notice::TodayInProgress,
                Notice::UncategorizedMerged,
                Notice::BaselineLengthDiffers {
                    kind: ComparisonKind::SamePeriodLastYear,
                    selected_days: 4,
                    baseline_days: 3,
                },
            ],
        }
    }

    fn count(haystack: &str, needle: &str) -> usize {
        haystack.matches(needle).count()
    }

    #[test]
    fn period_form_offers_four_options_and_selects_the_current_period() {
        let body = render_body(&report_fixture());
        for value in ["week", "month", "quarter", "year"] {
            assert!(
                body.contains(&format!("value=\"{value}\"")),
                "missing {value}"
            );
        }
        assert!(body.contains("<option value=\"week\" selected>Week</option>"));
        assert!(!body.contains("<option value=\"month\" selected>"));
        assert!(!body.contains("<option value=\"quarter\" selected>"));
        assert!(!body.contains("<option value=\"year\" selected>"));
    }

    #[test]
    fn period_form_is_native_and_targets_the_report_body() {
        let report = report_fixture();
        let body = render_body(&report);
        assert!(body.contains("class=\"report-form\""));
        assert!(body.contains("method=\"get\""));
        assert!(body.contains("action=\"/reports\""));
        assert!(body.contains("hx-get=\"/reports\""));
        assert!(body.contains("hx-target=\"#report-body\""));
        assert!(body.contains("hx-swap=\"outerHTML\""));
        assert!(body.contains("hx-push-url=\"true\""));
        assert!(body.contains("<label for=\"period\">Period</label>"));
        assert!(
            body.contains("<button type=\"submit\">View report</button>"),
            "the form needs a submit button for the no-JS path"
        );
        assert!(body.contains(&format!(
            "<input type=\"hidden\" name=\"date\" value=\"{}\">",
            report.reference.format("%Y-%m-%d")
        )));
    }

    #[test]
    fn summary_shows_the_completion_rate_with_counts() {
        let body = render_body(&report_fixture());
        assert!(body.contains(r#"<span class="report-rate-value">63%</span>"#));
        assert!(body.contains("<dt>Planned</dt><dd>8</dd>"));
        assert!(body.contains("<dt>Completed</dt><dd>5</dd>"));
        assert!(body.contains("<dt>Pending</dt><dd>3</dd>"));
        assert!(body.contains("<dt>Planned ahead</dt><dd>2</dd>"));
        assert!(body.contains("<dt>Active days</dt><dd>3</dd>"));
        assert!(body.contains("<dt>Perfect days</dt><dd>1</dd>"));
        assert!(body.contains("<dt>Days without records</dt><dd>1</dd>"));
    }

    #[test]
    fn summary_shows_not_available_for_a_future_only_rate() {
        let mut report = report_fixture();
        report.rate = None;
        report.streak = None;
        let body = render_body(&report);
        assert!(body.contains("Not available"));
        assert!(body.contains("Unavailable"));
        assert!(!body.contains(r#"<span class="report-rate-value">0%</span>"#));
    }

    #[test]
    fn empty_elapsed_period_shows_zero_percent_with_counts() {
        let mut report = report_fixture();
        report.rate = Some(0);
        report.streak = Some(0);
        report.totals = Totals {
            planned: 0,
            completed: 0,
            pending: 0,
            planned_ahead: 0,
        };
        report.days = DayStats {
            elapsed_days: 4,
            active_days: 0,
            perfect_days: 0,
            without_records: 4,
        };
        report.categories = Vec::new();
        report.weekdays = Vec::new();
        report.trend = Vec::new();
        report.comparisons = Vec::new();
        report.notices = vec![Notice::NoTodos];

        let body = render_body(&report);
        assert!(body.contains(r#"<span class="report-rate-value">0%</span>"#));
        assert!(body.contains("<dt>Planned</dt><dd>0</dd>"));
        assert!(body.contains("<dt>Days without records</dt><dd>4</dd>"));
        assert!(body.contains("No TODOs recorded in this period."));
        assert!(!body.contains("Not available"));
    }

    #[test]
    fn streak_entry_shows_the_day_count_and_the_rule() {
        let body = render_body(&report_fixture());
        assert!(body.contains("<dt>Current streak</dt>"));
        assert!(body.contains(r#"<span class="report-streak-value">2 days</span>"#));
        assert!(body.contains("An empty or imperfect day breaks it"));
        assert!(body.contains("an in-progress today does not"));
        assert!(
            body.contains("Today is in progress, so it neither extends nor breaks the streak.")
        );
    }

    #[test]
    fn each_notice_renders_its_wording() {
        let mut report = report_fixture();
        report.notices = vec![
            Notice::TodayInProgress,
            Notice::InvalidDate,
            Notice::NoTodos,
            Notice::PlannedAheadOnly,
            Notice::FutureOnly,
            Notice::UncategorizedMerged,
            Notice::BaselineLengthDiffers {
                kind: ComparisonKind::SamePeriodLastYear,
                selected_days: 4,
                baseline_days: 3,
            },
        ];
        let body = render_body(&report);

        assert!(
            body.contains(
                "Today is in progress; it counts as pending and does not break the streak."
            )
        );
        assert!(body.contains("That date is not valid; showing today instead."));
        assert!(body.contains("No TODOs recorded in this period."));
        assert!(body.contains("Only future TODOs are recorded in this period."));
        assert!(body.contains(
            "This period is entirely in the future; performance metrics are unavailable."
        ));
        // Owned by their blocks, not repeated as notices.
        assert_eq!(
            count(
                &body,
                "The Uncategorized bucket also includes a real category with that name."
            ),
            1
        );
        assert_eq!(count(&body, "Not equal-length"), 1);
    }

    #[test]
    fn empty_and_future_only_states_render_without_an_error_page() {
        let mut empty = report_fixture();
        empty.notices = vec![Notice::NoTodos];
        empty.rate = Some(0);
        empty.streak = Some(0);
        empty.totals = Totals {
            planned: 0,
            completed: 0,
            pending: 0,
            planned_ahead: 0,
        };
        let empty_body = render_body(&empty);
        assert!(empty_body.contains("No TODOs recorded in this period."));
        assert!(!empty_body.contains("report-unavailable"));

        let mut future = report_fixture();
        future.notices = vec![Notice::FutureOnly];
        future.rate = None;
        future.streak = None;
        future.window.elapsed_end = None;
        future.totals = Totals {
            planned: 0,
            completed: 0,
            pending: 0,
            planned_ahead: 4,
        };
        future.days = DayStats {
            elapsed_days: 0,
            active_days: 0,
            perfect_days: 0,
            without_records: 0,
        };
        future.trend = Vec::new();
        future.comparisons = Vec::new();
        future.categories = Vec::new();
        future.weekdays = Vec::new();
        let future_body = render_body(&future);
        assert!(future_body.contains(
            "This period is entirely in the future; performance metrics are unavailable."
        ));
        assert!(future_body.contains("Not available"));
        assert!(!future_body.contains("report-unavailable"));
    }

    #[test]
    fn body_fragment_starts_with_the_report_main() {
        let body = render_body(&report_fixture());
        assert!(body.starts_with("<main id=\"report-body\" class=\"page report-page\">"));
        assert!(body.trim_end().ends_with("</main>"));
        assert_eq!(count(&body, "<main"), 1);
    }

    #[test]
    fn full_page_is_wrapped_in_the_shared_layout() {
        let page = render(&report_fixture(), "/?date=2026-12-03").0;
        assert!(page.contains("<html lang=\"en\">"));
        assert!(page.contains("<title>Reports — Week</title>"));
        assert!(page.contains("id=\"main-nav\""));
        assert!(page.contains("aria-current=\"page\""));
        assert!(page.contains("href=\"/?date=2026-12-03\""));
    }

    #[test]
    fn unavailable_page_has_a_retry_link_and_no_zeros() {
        let page = render_unavailable("/reports?period=week&date=2026-12-03").0;
        assert!(page.contains("<html lang=\"en\">"));
        assert!(page.contains("class=\"page report-page report-unavailable\""));
        assert!(page.contains("The data store could not be read"));
        assert!(page.contains("Try again"));
        assert!(page.contains("href=\"/reports?period=week&amp;date=2026-12-03\""));
        assert!(!page.contains("report-rate-value"));
        assert!(!page.contains("0%"));
    }

    #[test]
    fn comparisons_show_windows_rates_and_deltas() {
        let body = render_body(&report_fixture());
        assert_eq!(count(&body, "class=\"report-comparison\""), 2);
        assert!(body.contains("Previous equivalent period"));
        assert!(body.contains("Same period last year"));
        assert!(body.contains("Window: 23 Nov 2026 to 29 Nov 2026"));
        assert!(body.contains("Window: 1 Dec 2025 to 3 Dec 2025"));
        // A real delta, both readable and in full text.
        assert!(body.contains("+13 pts"));
        assert!(body.contains("13 percentage points higher"));
        // A baseline with no records has no delta.
        assert!(body.contains("No data"));
        assert!(!body.contains("percentage points lower"));
        // The unequal baseline states both lengths.
        assert!(body.contains("Not equal-length"));
        assert!(body.contains("3 days"));
        assert!(body.contains("4 days"));
    }

    #[test]
    fn year_mode_renders_a_single_baseline() {
        let mut report = report_fixture();
        report.period = Period::Year;
        report.comparisons = vec![Comparison {
            kind: ComparisonKind::PreviousYear,
            start: date(2025, 1, 1),
            end: date(2025, 12, 3),
            planned: 12,
            completed: 9,
            rate: Some(75),
            delta_points: Some(-12),
            equal_length: false,
        }];
        report.notices = vec![Notice::BaselineLengthDiffers {
            kind: ComparisonKind::PreviousYear,
            selected_days: 338,
            baseline_days: 338,
        }];
        let body = render_body(&report);
        assert_eq!(count(&body, "class=\"report-comparison\""), 1);
        assert!(body.contains("Previous year"));
        assert!(body.contains("−12 pts"));
        assert!(body.contains("12 percentage points lower"));
    }

    #[test]
    fn category_footnote_appears_only_with_the_merge_notice() {
        let with_notice = render_body(&report_fixture());
        assert!(
            with_notice
                .contains("The Uncategorized bucket also includes a real category with that name.")
        );

        let mut report = report_fixture();
        report.notices.retain(|notice| {
            !matches!(
                notice,
                Notice::UncategorizedMerged | Notice::BaselineLengthDiffers { .. }
            )
        });
        let without_notice = render_body(&report);
        assert!(!without_notice.contains("also includes a real category with that name"));
    }

    #[test]
    fn category_table_has_a_caption_and_row_headers() {
        let body = render_body(&report_fixture());
        assert!(body.contains("<table class=\"report-table report-categories\">"));
        assert!(body.contains("<caption>Completion by category</caption>"));
        assert!(body.contains("<th scope=\"col\">Category</th>"));
        assert!(body.contains("<th scope=\"row\">Work</th>"));
        assert!(body.contains("<td data-label=\"Completion rate\">75%</td>"));
    }

    #[test]
    fn weekday_rows_run_monday_to_sunday() {
        let body = render_body(&report_fixture());
        assert!(body.contains("<caption>Completion by weekday</caption>"));
        let monday = body.find("<th scope=\"row\">Monday</th>").unwrap();
        let tuesday = body.find("<th scope=\"row\">Tuesday</th>").unwrap();
        let thursday = body.find("<th scope=\"row\">Thursday</th>").unwrap();
        assert!(monday < tuesday && tuesday < thursday);
        assert!(!body.contains("<th scope=\"row\">Wednesday</th>"));
    }

    #[test]
    fn detail_rows_match_the_trend_buckets() {
        let report = report_fixture();
        let body = render_body(&report);
        // Only the detail table is checked; the other tables carry their own labels.
        let body = body[body.find("report-detail").unwrap()..].to_string();
        let body = body.as_str();
        assert_eq!(
            count(body, "<th scope=\"row\" data-label=\"Period\">"),
            report.trend.len()
        );
        assert_eq!(
            count(body, "<td data-label=\"Planned\">"),
            report.trend.len()
        );
        assert_eq!(
            count(body, "<td data-label=\"Completion rate\">"),
            report.trend.len()
        );
        assert!(body.contains("<caption>Detail by day</caption>"));
        // Singular range label for a day bucket.
        assert!(body.contains(">1 Dec</th>"));

        let mut year = report_fixture();
        year.period = Period::Year;
        let year_body = render_body(&year);
        assert!(year_body.contains("<caption>Detail by month</caption>"));
        assert!(year_body.contains(">December 2026</th>"));
    }

    #[test]
    fn category_names_are_escaped() {
        let mut report = report_fixture();
        report.categories[0].label = "Home < Garden".to_string();
        let body = render_body(&report);
        assert!(body.contains("Home &lt; Garden"));
        assert!(!body.contains("Home < Garden"));
    }

    #[test]
    fn trend_details_table_has_one_row_per_bucket() {
        let report = report_fixture();
        let body = render_body(&report);
        let details = &body[body.find("<details id=\"trend-data\">").unwrap()..];
        let table = &details[..details.find("</details>").unwrap()];
        assert!(table.contains("<caption>Trend data by day</caption>"));
        assert!(table.contains("<th scope=\"col\">Period</th>"));
        assert_eq!(count(table, "<th scope=\"row\">"), report.trend.len());
        // Weekday-prefixed labels for day buckets.
        assert!(table.contains("Mon 30 Nov"));
        // Future buckets are labelled as planned ahead in text.
        assert!(table.contains("Planned ahead: 1"));
    }

    #[test]
    fn trend_section_renders_even_when_empty() {
        let mut report = report_fixture();
        report.trend = Vec::new();
        let body = render_body(&report);
        assert!(body.contains("<h2 id=\"report-trend-heading\">Trend</h2>"));
        assert!(body.contains("No TODOs recorded in this period, so the chart is empty."));
        assert!(body.contains("class=\"report-download\""));
    }

    #[test]
    fn quarter_buckets_use_week_labels() {
        let mut report = report_fixture();
        report.period = Period::Quarter;
        report.trend = vec![bucket(
            date(2026, 11, 30),
            date(2026, 12, 6),
            3,
            2,
            0,
            Some(67),
            false,
        )];
        let body = render_body(&report);
        assert!(body.contains("Week of 30 Nov"));
        assert!(body.contains("<caption>Detail by week</caption>"));
    }

    #[test]
    fn download_link_names_the_period_and_range() {
        for (period, expected) in [
            (
                Period::Week,
                "/reports/trend.svg?period=week&amp;date=2026-12-03",
            ),
            (
                Period::Quarter,
                "/reports/trend.svg?period=quarter&amp;date=2026-12-03",
            ),
            (
                Period::Year,
                "/reports/trend.svg?period=year&amp;date=2026-12-03",
            ),
        ] {
            let mut report = report_fixture();
            report.period = period;
            let body = render_body(&report);
            assert!(
                body.contains(&format!(
                    "class=\"report-download\" href=\"{expected}\" download"
                )),
                "href for {expected}"
            );
            assert!(body.contains(&format!(
                "Download trend chart as SVG, {}, 30 Nov 2026 to 6 Dec 2026</a>",
                period.as_str()
            )));
        }
    }

    #[test]
    fn streak_is_rendered_only_inside_the_summary() {
        let body = render_body(&report_fixture());
        assert_eq!(count(&body, "An empty or imperfect day breaks it"), 1);
        assert_eq!(count(&body, "<section class=\"report-summary\""), 1);
        assert_eq!(count(&body, "<dt>Current streak</dt>"), 1);
    }

    #[test]
    fn markup_has_no_inline_styles_or_scripts() {
        let body = render_body(&report_fixture());
        assert!(!body.contains("style="));
        assert!(!body.contains("<style"));
        assert!(!body.contains("<script"));
        assert!(!body.contains("onclick"));
    }
}
