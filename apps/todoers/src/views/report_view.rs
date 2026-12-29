use axum::response::Html;
use chrono::NaiveDate;

use super::html::escape;
use super::layout;
use super::nav_view::Active;
use super::report_chart_view::{self, Mode};
use crate::models::report::{ComparisonKind, Notice, Period, Report};

pub fn render(report: &Report, todos_href: &str) -> Html<String> {
    let title = format!("Reports — {}", report.period.label());
    let body = render_body(report);
    layout::page(&title, body, Active::Reports, todos_href)
}

pub fn render_body(report: &Report) -> String {
    format!(
        r##"<main id="report-body" class="page report-page">
  <header class="page-header">
    <h1>Reports</h1>
    <p class="selected-day">Feedback for your selected period, based on planned-date adherence.</p>
  </header>
  {form}
  <div id="report-notices" aria-live="polite">{notices}</div>
  {summary}
  {comparisons}
  {categories}
  {trend}
  {weekdays}
  {detail}
</main>"##,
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

pub fn render_unavailable(current_location: &str) -> Html<String> {
    let body = format!(
        r##"<main class="page report-page">
  <header class="page-header"><h1>Reports</h1></header>
  <p class="notice" role="status">The report could not be loaded because stored data is unavailable right now.</p>
  <p><a class="button" href="{href}">Try again</a></p>
</main>"##,
        href = escape(current_location)
    );
    layout::page("Reports unavailable", body, Active::Reports, "/")
}

fn render_form(report: &Report) -> String {
    let options = [Period::Week, Period::Month, Period::Quarter, Period::Year]
        .into_iter()
        .map(|p| {
            let selected = if p == report.period { " selected" } else { "" };
            format!(
                "<option value=\"{}\"{}>{}</option>",
                p.as_str(),
                selected,
                p.label()
            )
        })
        .collect::<String>();
    format!(
        r##"<form method="get" action="/reports" class="report-form" hx-get="/reports" hx-target="#report-body" hx-swap="outerHTML" hx-push-url="true" hx-trigger="change delay:500ms, submit" hx-sync="this:replace">
  <label for="period">Period</label>
  <select id="period" name="period">{options}</select>
  <label for="report-date">Date</label>
  <input type="date" id="report-date" name="date" value="{date}" aria-describedby="report-date-help">
  <button type="submit" class="button">View report</button>
  <p id="report-date-help" class="hint">Pick any date inside the week, month, quarter or year you want to review; the report covers the whole period containing that date.</p>
</form>"##,
        options = options,
        date = escape(&report.reference.format("%Y-%m-%d").to_string())
    )
}

fn render_notices(report: &Report) -> String {
    if report.notices.is_empty() {
        return String::new();
    }
    let mut out = String::from("<ul class=\"report-notices\">");
    for notice in &report.notices {
        let text = match notice {
            Notice::TodayInProgress => {
                "Today is in progress; it counts as pending and does not break the streak."
                    .to_string()
            }
            Notice::InvalidDate => "That date is not valid; showing today instead.".to_string(),
            Notice::NoTodos => "No TODOs recorded in this period.".to_string(),
            Notice::PlannedAheadOnly => {
                "Only future TODOs are recorded in this period.".to_string()
            }
            Notice::FutureOnly => {
                "This period is entirely in the future; performance metrics are unavailable."
                    .to_string()
            }
            Notice::UncategorizedMerged => {
                "The Uncategorized bucket includes a real category named \"Uncategorized\"."
                    .to_string()
            }
            Notice::BaselineLengthDiffers {
                kind,
                selected_days,
                baseline_days,
            } => format!(
                "{} comparison uses {} days while the selected period uses {} elapsed days.",
                comparison_label(*kind),
                baseline_days,
                selected_days
            ),
        };
        out.push_str(&format!(
            "<li class=\"notice\" role=\"status\">{}</li>",
            escape(&text)
        ));
    }
    out.push_str("</ul>");
    out
}

fn render_summary(report: &Report) -> String {
    let rate = match report.rate {
        Some(value) => format!("{value}%"),
        None => "Not available".to_string(),
    };
    let streak = match report.streak {
        Some(value) => format!("{value} days"),
        None => "Unavailable".to_string(),
    };
    let today_note = if report
        .notices
        .iter()
        .any(|n| matches!(n, Notice::TodayInProgress))
    {
        " Today is in progress."
    } else {
        ""
    };
    let start = report.window.start.format("%Y-%m-%d").to_string();
    let end = report.window.end.format("%Y-%m-%d").to_string();
    format!(
        r##"<section class="report-summary" aria-labelledby="summary-heading">
  <h2 id="summary-heading">Summary</h2>
  <p class="report-window">
    <span class="report-window-label">Time window</span>:
    <span class="report-window-period">{period}</span>
    <span aria-hidden="true"> · </span>
    <time datetime="{start}">{start}</time>
    <span> to </span>
    <time datetime="{end}">{end}</time>
  </p>
  <dl class="report-summary-grid">
    <div class="report-metric report-metric-primary"><dt>Completion rate</dt><dd>{rate}</dd></div>
    <div class="report-metric"><dt>Planned</dt><dd>{planned}</dd></div>
    <div class="report-metric"><dt>Completed</dt><dd>{completed}</dd></div>
    <div class="report-metric"><dt>Pending</dt><dd>{pending}</dd></div>
    <div class="report-metric"><dt>Planned ahead</dt><dd>{ahead}</dd></div>
    <div class="report-metric"><dt>Active days</dt><dd>{active}</dd></div>
    <div class="report-metric"><dt>Perfect days</dt><dd>{perfect}</dd></div>
    <div class="report-metric"><dt>Days without records</dt><dd>{without}</dd></div>
    <div class="report-metric report-metric-streak"><dt>Streak</dt><dd>{streak}<span class="hint"> An empty or imperfect day breaks it; an in-progress today does not.{today_note}</span></dd></div>
  </dl>
</section>"##,
        period = escape(report.period.label()),
        start = escape(&start),
        end = escape(&end),
        rate = escape(&rate),
        planned = report.totals.planned,
        completed = report.totals.completed,
        pending = report.totals.pending,
        ahead = report.totals.planned_ahead,
        active = report.days.active_days,
        perfect = report.days.perfect_days,
        without = report.days.without_records,
        streak = escape(&streak),
        today_note = escape(today_note),
    )
}

fn render_comparisons(report: &Report) -> String {
    if report.comparisons.is_empty() {
        return "<section class=\"report-section\"><h2>Comparison</h2><p class=\"notice\" role=\"status\">Comparisons are unavailable for this period.</p></section>".to_string();
    }
    let mut rows = String::new();
    for c in &report.comparisons {
        let rate = c
            .rate
            .map(|v| format!("{v}%"))
            .unwrap_or_else(|| "No data".to_string());
        let delta = match c.delta_points {
            Some(v) if v > 0 => format!("+{v} pts"),
            Some(v) => format!("{v} pts"),
            None => "No data".to_string(),
        };
        let length_note = if c.equal_length {
            ""
        } else {
            " (different length)"
        };
        rows.push_str(&format!(
            "<tr><th scope=\"row\">{}</th><td>{} to {}</td><td>{}</td><td>{}</td><td>{}</td><td>{}{}</td></tr>",
            escape(comparison_label(c.kind)),
            c.start.format("%Y-%m-%d"),
            c.end.format("%Y-%m-%d"),
            c.planned,
            c.completed,
            escape(&rate),
            escape(&delta),
            escape(length_note)
        ));
    }
    format!(
        "<section class=\"report-section\"><h2>Comparison</h2><table class=\"report-table\"><caption>Comparison with baseline periods</caption><thead><tr><th scope=\"col\">Baseline</th><th scope=\"col\">Window</th><th scope=\"col\">Planned</th><th scope=\"col\">Completed</th><th scope=\"col\">Rate</th><th scope=\"col\">Delta</th></tr></thead><tbody>{rows}</tbody></table></section>"
    )
}

fn render_categories(report: &Report) -> String {
    let mut rows = String::new();
    if report.categories.is_empty() {
        rows.push_str("<tr><td colspan=\"4\">No category data in this period.</td></tr>");
    } else {
        for row in &report.categories {
            rows.push_str(&format!(
                "<tr><th scope=\"row\">{}</th><td>{}</td><td>{}</td><td>{}%</td></tr>",
                escape(&row.label),
                row.planned,
                row.completed,
                row.rate
            ));
        }
    }
    let footnote = if report
        .notices
        .iter()
        .any(|n| matches!(n, Notice::UncategorizedMerged))
    {
        "<p class=\"hint\">The Uncategorized bucket includes a real category named \"Uncategorized\".</p>"
    } else {
        ""
    };
    format!(
        "<section class=\"report-section\"><h2>Categories</h2><table class=\"report-table\"><caption>Completion by category</caption><thead><tr><th scope=\"col\">Category</th><th scope=\"col\">Planned</th><th scope=\"col\">Completed</th><th scope=\"col\">Rate</th></tr></thead><tbody>{rows}</tbody></table>{footnote}</section>"
    )
}

fn render_trend(report: &Report) -> String {
    let chart = report_chart_view::render(report, Mode::Inline);
    let mut rows = String::new();
    for bucket in &report.trend {
        let rate = bucket
            .rate
            .map(|v| format!("{v}%"))
            .unwrap_or_else(|| "No data".to_string());
        let label = bucket_label(report.period, bucket.start, bucket.end);
        let ahead = if bucket.is_future {
            " (planned ahead)"
        } else {
            ""
        };
        rows.push_str(&format!(
            "<tr><th scope=\"row\">{}</th><td>{}</td><td>{}</td><td>{}{}</td></tr>",
            escape(&label),
            bucket.planned,
            bucket.completed,
            escape(&rate),
            escape(ahead)
        ));
    }
    let download = format!(
        "/reports/trend.svg?period={}&date={}",
        report.period.as_str(),
        report.reference.format("%Y-%m-%d")
    );
    format!(
        "<section class=\"report-section\"><h2>Trend</h2><div class=\"report-chart\">{chart}</div><p><a class=\"download-link\" href=\"{download}\" download>Download trend chart as SVG, {period_label}, {start} to {end}</a></p><details id=\"trend-data\"><summary>Trend data</summary><table class=\"report-table\"><caption>Trend data</caption><thead><tr><th scope=\"col\">Period</th><th scope=\"col\">Planned</th><th scope=\"col\">Completed</th><th scope=\"col\">Rate</th></tr></thead><tbody>{rows}</tbody></table></details></section>",
        chart = chart,
        download = escape(&download),
        period_label = escape(report.period.label()),
        start = report.window.start.format("%Y-%m-%d"),
        end = report.window.end.format("%Y-%m-%d"),
        rows = rows,
    )
}

fn render_weekdays(report: &Report) -> String {
    let mut rows = String::new();
    if report.weekdays.is_empty() {
        rows.push_str("<tr><td colspan=\"4\">No weekday data in this period.</td></tr>");
    } else {
        for row in &report.weekdays {
            rows.push_str(&format!(
                "<tr><th scope=\"row\">{}</th><td>{}</td><td>{}</td><td>{}%</td></tr>",
                escape(&row.label),
                row.planned,
                row.completed,
                row.rate
            ));
        }
    }
    format!(
        "<section class=\"report-section\"><h2>Weekday pattern</h2><table class=\"report-table\"><caption>Completion by weekday</caption><thead><tr><th scope=\"col\">Weekday</th><th scope=\"col\">Planned</th><th scope=\"col\">Completed</th><th scope=\"col\">Rate</th></tr></thead><tbody>{rows}</tbody></table></section>"
    )
}

fn render_detail(report: &Report) -> String {
    let mut rows = String::new();
    for bucket in &report.trend {
        let rate = bucket
            .rate
            .map(|v| format!("{v}%"))
            .unwrap_or_else(|| "No data".to_string());
        let label = bucket_label(report.period, bucket.start, bucket.end);
        rows.push_str(&format!(
            "<tr><th scope=\"row\">{}</th><td data-label=\"Planned\">{}</td><td data-label=\"Completed\">{}</td><td data-label=\"Rate\">{}</td></tr>",
            escape(&label), bucket.planned, bucket.completed, escape(&rate)
        ));
    }
    let caption = match report.period {
        Period::Week | Period::Month => "Detail by day",
        Period::Quarter => "Detail by week",
        Period::Year => "Detail by month",
    };
    format!(
        "<section class=\"report-section\"><h2>Detail</h2><table class=\"report-table\"><caption>{}</caption><thead><tr><th scope=\"col\">Period</th><th scope=\"col\">Planned</th><th scope=\"col\">Completed</th><th scope=\"col\">Rate</th></tr></thead><tbody>{rows}</tbody></table></section>",
        escape(caption)
    )
}

fn comparison_label(kind: ComparisonKind) -> &'static str {
    match kind {
        ComparisonKind::PreviousEquivalent => "Previous equivalent period",
        ComparisonKind::SamePeriodLastYear => "Same period last year",
        ComparisonKind::PreviousYear => "Previous year",
    }
}

fn bucket_label(period: Period, start: NaiveDate, _end: NaiveDate) -> String {
    match period {
        Period::Week | Period::Month => start.format("%a %-d %b").to_string(),
        Period::Quarter => format!("Week of {}", start.format("%-d %b")),
        Period::Year => start.format("%B %Y").to_string(),
    }
    .trim()
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::report::{Bucket, DayStats, Period, Report, Totals, Window};
    use chrono::NaiveDate;

    fn d(v: &str) -> NaiveDate {
        NaiveDate::parse_from_str(v, "%Y-%m-%d").unwrap()
    }

    fn sample_report() -> Report {
        Report {
            period: Period::Week,
            reference: d("2026-12-03"),
            today: d("2026-12-03"),
            window: Window {
                start: d("2026-11-30"),
                end: d("2026-12-06"),
                elapsed_end: Some(d("2026-12-03")),
            },
            totals: Totals {
                planned: 2,
                completed: 1,
                pending: 1,
                planned_ahead: 0,
            },
            rate: Some(50),
            days: DayStats {
                elapsed_days: 4,
                active_days: 2,
                perfect_days: 1,
                without_records: 2,
            },
            streak: Some(1),
            categories: vec![],
            weekdays: vec![],
            trend: vec![Bucket {
                start: d("2026-11-30"),
                end: d("2026-11-30"),
                planned: 1,
                completed: 1,
                planned_ahead: 0,
                rate: Some(100),
                is_future: false,
            }],
            comparisons: vec![],
            notices: vec![],
        }
    }

    #[test]
    fn summary_shows_time_window_before_metrics() {
        let body = render_body(&sample_report());
        let window_pos = body
            .find("class=\"report-window\"")
            .expect("window present");
        let metrics_pos = body
            .find("class=\"report-summary-grid\"")
            .expect("grid present");
        assert!(window_pos < metrics_pos);
        assert!(body.contains("Time window"));
        assert!(body.contains("Week"));
        assert!(body.contains("<time datetime=\"2026-11-30\">2026-11-30</time>"));
        assert!(body.contains("<time datetime=\"2026-12-06\">2026-12-06</time>"));
    }

    #[test]
    fn streak_legend_spans_the_full_summary_width() {
        let body = render_body(&sample_report());
        assert!(body.contains("class=\"report-metric report-metric-streak\""));
        assert!(body.contains("An empty or imperfect day breaks it"));
    }

    #[test]
    fn form_exposes_a_labeled_date_picker_with_the_reference_value() {
        let body = render_body(&sample_report());
        assert!(body.contains("<label for=\"report-date\">Date</label>"));
        assert!(body.contains(
            "<input type=\"date\" id=\"report-date\" name=\"date\" value=\"2026-12-03\""
        ));
        assert!(body.contains("aria-describedby=\"report-date-help\""));
        assert!(body.contains("<p id=\"report-date-help\" class=\"hint\">"));
        assert!(!body.contains("type=\"hidden\" name=\"date\""));
    }

    #[test]
    fn form_defaults_to_week_and_refreshes_on_change_or_submit() {
        let body = render_body(&sample_report());
        assert!(body.contains("<option value=\"week\" selected>Week</option>"));
        assert!(body.contains("hx-trigger=\"change delay:500ms, submit\""));
        assert!(body.contains("hx-sync=\"this:replace\""));
        assert!(body.contains("hx-push-url=\"true\""));
        assert!(body.contains("<button type=\"submit\" class=\"button\">View report</button>"));
    }

    #[test]
    fn trend_download_link_carries_the_selected_period_and_date() {
        let body = render_body(&sample_report());
        assert!(body.contains("/reports/trend.svg?period=week&amp;date=2026-12-03"));
    }
}
