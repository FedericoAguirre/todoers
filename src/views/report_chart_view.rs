use crate::models::report::{Period, Report};
use crate::views::html::escape;

pub enum Mode {
    Inline,
    Download,
}

const ACCENT: &str = "#1d4ed8";
const MUTED: &str = "#475569";
const GRID: &str = "#cbd5e1";

pub fn render(report: &Report, mode: Mode) -> String {
    let width_attr = match mode {
        Mode::Inline => {
            "width=\"100%\" preserveAspectRatio=\"xMidYMid meet\" aria-describedby=\"trend-data\""
        }
        Mode::Download => "width=\"720\" height=\"260\"",
    };
    let title = format!("Completion trend, {}", period_label(report));
    let desc = format!(
        "{} buckets. Overall completion rate {} percent ({} of {} planned).",
        report.trend.len(),
        report
            .rate
            .map(|r| r.to_string())
            .unwrap_or_else(|| "not available".to_string()),
        report.totals.completed,
        report.totals.planned
    );

    let mut bars = String::new();
    let n = report.trend.len().max(1);
    let left = 56.0;
    let plot_w = 648.0;
    let baseline = 210.0;
    let plot_h = 150.0;
    let gap = 4.0;
    let bar_w = ((plot_w - gap * (n as f64 + 1.0)) / n as f64).max(2.0);

    for (i, bucket) in report.trend.iter().enumerate() {
        let x = left + gap + i as f64 * (bar_w + gap);
        let label = bucket_label(report.period, bucket.start, bucket.end);
        if bucket.is_future {
            let y = baseline - 6.0;
            bars.push_str(&format!(
                "<g><title>{} - Planned ahead: {}</title><rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"6\" fill=\"none\" stroke=\"{}\" stroke-dasharray=\"3 2\"/></g>",
                escape(&label), bucket.planned_ahead, x, y, bar_w, MUTED
            ));
        } else if let Some(rate) = bucket.rate {
            let h = (rate as f64 / 100.0) * plot_h;
            let y = baseline - h;
            bars.push_str(&format!(
                "<g><title>{} - {}% ({} of {} planned)</title><rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"{}\" rx=\"2\"/></g>",
                escape(&label), rate, bucket.completed, bucket.planned, x, y, bar_w, h.max(0.0), ACCENT
            ));
        } else {
            let y = baseline - 2.0;
            bars.push_str(&format!(
                "<g><title>{} - No TODOs recorded</title><rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"2\" fill=\"{}\"/></g>",
                escape(&label), x, y, bar_w, MUTED
            ));
        }

        if should_show_label(report.period, i, n) {
            bars.push_str(&format!(
                "<text x=\"{:.2}\" y=\"226\" font-size=\"10\" fill=\"{}\" text-anchor=\"middle\">{}</text>",
                x + bar_w / 2.0,
                MUTED,
                escape(&short_label(report.period, bucket.start))
            ));
        }
    }

    let mut grid = String::new();
    for pct in [0, 50, 100] {
        let y = baseline - (pct as f64 / 100.0) * plot_h;
        grid.push_str(&format!(
            "<line x1=\"56\" y1=\"{y:.2}\" x2=\"704\" y2=\"{y:.2}\" stroke=\"{GRID}\" stroke-width=\"1\" />\
             <text x=\"10\" y=\"{text_y:.2}\" font-size=\"10\" fill=\"{MUTED}\">{pct}%</text>",
            y = y,
            GRID = GRID,
            text_y = y + 3.0,
            MUTED = MUTED,
            pct = pct
        ));
    }

    let caption = match mode {
        Mode::Download => {
            let rate_text = match report.rate {
                Some(r) => format!(
                    "{}% ({} / {} planned)",
                    r, report.totals.completed, report.totals.planned
                ),
                None => "no rate yet".to_string(),
            };
            format!(
                "<text x=\"56\" y=\"18\" font-size=\"12\" fill=\"#0f172a\">{} · {}–{} · {}</text>",
                period_label(report),
                report.window.start.format("%Y-%m-%d"),
                report.window.end.format("%Y-%m-%d"),
                escape(&rate_text)
            )
        }
        Mode::Inline => String::new(),
    };

    let empty_text = if report.trend.is_empty()
        || (report.totals.planned == 0 && report.totals.planned_ahead == 0 && report.rate.is_some())
    {
        "<text x=\"360\" y=\"120\" font-size=\"14\" fill=\"#475569\" text-anchor=\"middle\">No TODOs recorded in this period</text>".to_string()
    } else {
        String::new()
    };

    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 720 260\" {width_attr} role=\"img\" aria-labelledby=\"trend-title trend-desc\">\
         <title id=\"trend-title\">{title}</title>\
         <desc id=\"trend-desc\">{desc}</desc>\
         {caption}\
         {grid}\
         <line x1=\"56\" y1=\"{baseline}\" x2=\"704\" y2=\"{baseline}\" stroke=\"#0f172a\" stroke-width=\"1\"/>\
         {bars}{empty}\
         </svg>",
        width_attr = width_attr,
        title = escape(&title),
        desc = escape(&desc),
        caption = caption,
        grid = grid,
        baseline = baseline,
        bars = bars,
        empty = empty_text,
    )
}

fn period_label(report: &Report) -> String {
    format!(
        "{} {}–{}",
        report.period.label(),
        report.window.start.format("%Y-%m-%d"),
        report.window.end.format("%Y-%m-%d")
    )
}

fn bucket_label(period: Period, start: chrono::NaiveDate, end: chrono::NaiveDate) -> String {
    match period {
        Period::Week | Period::Month => start.format("%Y-%m-%d").to_string(),
        Period::Quarter => format!("{} to {}", start.format("%Y-%m-%d"), end.format("%Y-%m-%d")),
        Period::Year => start.format("%Y-%m").to_string(),
    }
}

fn short_label(period: Period, start: chrono::NaiveDate) -> String {
    match period {
        Period::Week => start.format("%-d %b").to_string(),
        Period::Month => start.format("%-d").to_string(),
        Period::Quarter => start.format("%-d %b").to_string(),
        Period::Year => start.format("%b").to_string(),
    }
}

fn should_show_label(period: Period, index: usize, total: usize) -> bool {
    match period {
        Period::Month => index == 0 || index == total - 1 || index.is_multiple_of(5),
        _ => true,
    }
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
            trend: vec![
                Bucket {
                    start: d("2026-11-30"),
                    end: d("2026-11-30"),
                    planned: 1,
                    completed: 1,
                    planned_ahead: 0,
                    rate: Some(100),
                    is_future: false,
                },
                Bucket {
                    start: d("2026-12-01"),
                    end: d("2026-12-01"),
                    planned: 1,
                    completed: 0,
                    planned_ahead: 0,
                    rate: Some(0),
                    is_future: false,
                },
            ],
            comparisons: vec![],
            notices: vec![],
        }
    }

    #[test]
    fn renders_inline_and_download_modes() {
        let report = sample_report();
        let inline = render(&report, Mode::Inline);
        let download = render(&report, Mode::Download);
        assert!(inline.contains("aria-describedby=\"trend-data\""));
        assert!(!download.contains("aria-describedby=\"trend-data\""));
        assert!(download.contains("50%"));
        assert!(inline.contains("<title id=\"trend-title\">"));
        assert!(!inline.contains("<script"));
        assert_eq!(inline.matches("<rect").count(), 2);
        assert!(download.contains("Week 2026-11-30–2026-12-06"));
    }

    #[test]
    fn renders_empty_future_only_caption() {
        let mut report = sample_report();
        report.rate = None;
        report.totals.planned = 0;
        report.totals.completed = 0;
        report.trend = vec![Bucket {
            start: d("2026-12-04"),
            end: d("2026-12-04"),
            planned: 0,
            completed: 0,
            planned_ahead: 2,
            rate: None,
            is_future: true,
        }];
        let download = render(&report, Mode::Download);
        assert!(download.contains("no rate yet"));
        assert!(download.contains("Planned ahead: 2"));
        assert!(!download.contains("<script"));
    }
}
