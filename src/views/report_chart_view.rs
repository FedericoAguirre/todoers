//! The single server-rendered SVG trend renderer.
//!
//! One code path produces the inline chart and the downloadable file; `Mode`
//! only changes the root size attributes and the summary caption, so geometry,
//! ordering, colors, and text are identical by construction (§7.7, D-31).
//! The chart never draws TODO descriptions or category text (D-35).

use chrono::Datelike;

use super::html::escape;
use crate::models::report::{Period, Report};

/// Where the SVG is going to be used. It differs only in the root size
/// attributes and the presence of the summary caption.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Inline,
    Download,
}

const WIDTH: f64 = 720.0;
const HEIGHT: f64 = 260.0;
const LEFT: f64 = 56.0;
const RIGHT: f64 = 704.0;
const BASELINE: f64 = 210.0;
const PLOT_HEIGHT: f64 = 150.0;
const TOP: f64 = 60.0;

/// Standalone files cannot use CSS variables, so the accent tokens are
/// mirrored here. A test asserts they still match `static/styles.css`.
const ACCENT: &str = "#1d4ed8";
const MUTED: &str = "#475569";
const GRID: &str = "#cbd5e1";

/// Render the completion trend for a report.
pub fn render(report: &Report, mode: Mode) -> String {
    let title = format!("Completion trend, {}", range_label(report));
    let description = describe(report);
    let (size, described_by) = match mode {
        Mode::Inline => (
            " width=\"100%\" preserveAspectRatio=\"xMidYMid meet\"".to_string(),
            " aria-describedby=\"trend-data\"",
        ),
        Mode::Download => (" width=\"720\" height=\"260\"".to_string(), ""),
    };
    let caption = match mode {
        Mode::Inline => String::new(),
        Mode::Download => format!(
            r#"<text x="56" y="26" font-size="14" font-weight="700" fill="{fill}">{text}</text>"#,
            fill = MUTED,
            text = escape(&summary_caption(report)),
        ),
    };
    let bars = bars(report);
    let labels = axis_labels(report);
    let empty = if is_empty(report) {
        format!(
            r#"<text x="380" y="145" text-anchor="middle" font-size="15" fill="{MUTED}">No TODOs recorded in this period</text>"#
        )
    } else {
        String::new()
    };

    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}"{size} role="img" aria-labelledby="trend-title trend-desc"{described_by}>
  <title id="trend-title">{title}</title>
  <desc id="trend-desc">{description}</desc>
  <g font-family="system-ui, -apple-system, 'Segoe UI', sans-serif">
    {caption}
    <line x1="{left}" y1="{baseline}" x2="{right}" y2="{baseline}" stroke="{GRID}" stroke-width="1"></line>
    <line x1="{left}" y1="{mid}" x2="{right}" y2="{mid}" stroke="{GRID}" stroke-width="1"></line>
    <line x1="{left}" y1="{top}" x2="{right}" y2="{top}" stroke="{GRID}" stroke-width="1"></line>
    <text x="48" y="214" text-anchor="end" font-size="11" fill="{MUTED}">0%</text>
    <text x="48" y="139" text-anchor="end" font-size="11" fill="{MUTED}">50%</text>
    <text x="48" y="64" text-anchor="end" font-size="11" fill="{MUTED}">100%</text>
    {bars}
    {labels}
    {empty}
  </g>
</svg>"#,
        width = WIDTH,
        height = HEIGHT,
        size = size,
        described_by = described_by,
        title = escape(&title),
        description = escape(&description),
        caption = caption,
        left = LEFT,
        right = RIGHT,
        top = TOP,
        mid = BASELINE - PLOT_HEIGHT / 2.0,
        baseline = BASELINE,
        GRID = GRID,
        MUTED = MUTED,
        bars = bars,
        labels = labels,
        empty = empty,
    )
}

/// One bar per bucket. Accent bars for measured buckets, a muted stub for a
/// bucket with nothing planned, and a dashed marker for a future bucket.
fn bars(report: &Report) -> String {
    let count = report.trend.len();
    let mut markup = String::new();
    for (index, bucket) in report.trend.iter().enumerate() {
        let (x, width) = slot_geometry(count, index);
        if bucket.is_future {
            markup.push_str(&format!(
                r#"<rect x="{x:.1}" y="{TOP:.1}" width="{width:.1}" height="{PLOT_HEIGHT:.1}" fill="none" stroke="{MUTED}" stroke-width="1.5" stroke-dasharray="4 3"><title>Planned ahead: {ahead}</title></rect>"#,
                x = x,
                width = width,
                ahead = bucket.planned_ahead,
                TOP = TOP,
                PLOT_HEIGHT = PLOT_HEIGHT,
                MUTED = MUTED,
            ));
            continue;
        }
        match bucket.rate {
            Some(rate) => {
                // Defensive clamp: a broken fixture must never invert geometry.
                let rate = rate.min(100) as f64;
                let height = rate / 100.0 * PLOT_HEIGHT;
                let y = BASELINE - height;
                markup.push_str(&format!(
                    r#"<rect x="{x:.1}" y="{y:.1}" width="{width:.1}" height="{height:.1}" fill="{ACCENT}"></rect>"#,
                    x = x,
                    y = y,
                    width = width,
                    height = height,
                    ACCENT = ACCENT,
                ));
            }
            None => {
                // A zero-planned bucket is "no TODOs recorded", never a 0% failure.
                markup.push_str(&format!(
                    r#"<rect x="{x:.1}" y="{y:.1}" width="{width:.1}" height="2" fill="{MUTED}"><title>No TODOs recorded</title></rect>"#,
                    x = x,
                    y = BASELINE - 2.0,
                    width = width,
                    MUTED = MUTED,
                ));
            }
        }
    }
    markup
}

/// X-axis labels; month granularity labels every fifth day plus the ends so the
/// text never overlaps.
fn axis_labels(report: &Report) -> String {
    let count = report.trend.len();
    let mut markup = String::new();
    for (index, bucket) in report.trend.iter().enumerate() {
        if !show_label(report.period, index, count) {
            continue;
        }
        let (x, width) = slot_geometry(count, index);
        let center = x + width / 2.0;
        markup.push_str(&format!(
            r#"<text x="{center:.1}" y="226" text-anchor="middle" font-size="11" fill="{MUTED}">{label}</text>"#,
            center = center,
            label = escape(&bucket_label(report.period, bucket.start)),
            MUTED = MUTED,
        ));
    }
    markup
}

fn show_label(period: Period, index: usize, count: usize) -> bool {
    match period {
        Period::Week | Period::Quarter | Period::Year => true,
        Period::Month => index == 0 || index + 1 == count || index.is_multiple_of(5),
    }
}

fn bucket_label(period: Period, start: chrono::NaiveDate) -> String {
    match period {
        Period::Year => start.format("%b").to_string(),
        _ => format!("{} {}", start.day(), start.format("%b")),
    }
}

/// Geometry: the left gutter holds the gridline labels; bars are evenly spaced
/// with a minimum 4 px gap and never leave the plot area.
fn slot_geometry(count: usize, index: usize) -> (f64, f64) {
    let count = count.max(1) as f64;
    let slot = (RIGHT - LEFT) / count;
    let gap = 4.0_f64.min(slot * 0.2);
    let width = (slot - gap).max(1.0);
    let x = LEFT + index as f64 * slot + gap / 2.0;
    (x, width)
}

fn is_empty(report: &Report) -> bool {
    report
        .trend
        .iter()
        .all(|bucket| bucket.planned == 0 && bucket.planned_ahead == 0)
}

fn period_label(period: Period) -> &'static str {
    match period {
        Period::Week => "Week",
        Period::Month => "Month",
        Period::Quarter => "Quarter",
        Period::Year => "Year",
    }
}

fn date_label(date: chrono::NaiveDate) -> String {
    format!("{} {} {}", date.day(), date.format("%b"), date.year())
}

fn range_label(report: &Report) -> String {
    format!(
        "{} {} – {}",
        period_label(report.period),
        date_label(report.window.start),
        date_label(report.window.end)
    )
}

/// Download-only caption: period, range, and rate with its counts (§7.7).
fn summary_caption(report: &Report) -> String {
    let head = format!(
        "{} · {}–{}",
        period_label(report.period),
        report.window.start.format("%Y-%m-%d"),
        report.window.end.format("%Y-%m-%d")
    );
    match report.rate {
        Some(rate) => format!(
            "{head} · {rate}% ({completed}/{planned} planned)",
            completed = report.totals.completed,
            planned = report.totals.planned
        ),
        None => format!("{head} · no rate yet"),
    }
}

/// Short screen-reader description; the page's data table carries the detail.
fn describe(report: &Report) -> String {
    let count = report.trend.len();
    match report.rate {
        Some(rate) => format!(
            "{count} buckets. Overall completion rate {rate} percent ({} of {} planned).",
            report.totals.completed, report.totals.planned
        ),
        None => format!(
            "{count} buckets. This period is entirely in the future; no completion rate yet."
        ),
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::models::report::{Bucket, DayStats, Report, Totals, Window};

    fn date(value: &str) -> NaiveDate {
        NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()
    }

    fn bucket(
        start: &str,
        end: &str,
        planned: u32,
        completed: u32,
        rate: Option<u8>,
        future: bool,
        ahead: u32,
    ) -> Bucket {
        Bucket {
            start: date(start),
            end: date(end),
            planned,
            completed,
            planned_ahead: ahead,
            rate,
            is_future: future,
        }
    }

    fn fixture(period: Period, trend: Vec<Bucket>, rate: Option<u8>) -> Report {
        let start = trend
            .first()
            .map(|bucket| bucket.start)
            .unwrap_or(date("2026-11-30"));
        let end = trend
            .last()
            .map(|bucket| bucket.end)
            .unwrap_or(date("2026-12-06"));
        let planned = trend.iter().map(|bucket| bucket.planned).sum();
        let completed = trend.iter().map(|bucket| bucket.completed).sum();
        Report {
            period,
            reference: start,
            today: end,
            window: Window {
                start,
                end,
                elapsed_end: Some(end),
            },
            totals: Totals {
                planned,
                completed,
                pending: planned.saturating_sub(completed),
                planned_ahead: trend.iter().map(|bucket| bucket.planned_ahead).sum(),
            },
            rate,
            days: DayStats {
                elapsed_days: trend.len() as u32,
                active_days: trend.len() as u32,
                perfect_days: 0,
                without_records: 0,
            },
            streak: Some(0),
            categories: Vec::new(),
            weekdays: Vec::new(),
            trend,
            comparisons: Vec::new(),
            notices: Vec::new(),
        }
    }

    fn week_fixture() -> Report {
        fixture(
            Period::Week,
            vec![
                bucket("2026-11-30", "2026-11-30", 1, 1, Some(100), false, 0),
                bucket("2026-12-01", "2026-12-01", 2, 1, Some(50), false, 0),
                bucket("2026-12-02", "2026-12-02", 0, 0, None, false, 0),
                bucket("2026-12-03", "2026-12-03", 1, 0, Some(0), false, 0),
                bucket("2026-12-04", "2026-12-04", 0, 0, None, true, 1),
                bucket("2026-12-05", "2026-12-05", 0, 0, None, true, 0),
                bucket("2026-12-06", "2026-12-06", 0, 0, None, true, 0),
            ],
            Some(40),
        )
    }

    #[test]
    fn renders_title_and_description_with_rate_and_counts() {
        let svg = render(&week_fixture(), Mode::Inline);

        assert!(svg.contains("<title id=\"trend-title\">"));
        assert!(svg.contains("<desc id=\"trend-desc\">"));
        assert!(svg.contains("40 percent (2 of 4 planned)"));
        assert!(svg.contains("7 buckets"));
    }

    #[test]
    fn download_mode_adds_the_caption_and_inline_mode_does_not() {
        let report = week_fixture();
        let inline = render(&report, Mode::Inline);
        let download = render(&report, Mode::Download);

        assert!(!inline.contains("40% (2/4 planned)"));
        assert!(download.contains("40% (2/4 planned)"));
        assert!(download.contains("Week · 2026-11-30–2026-12-06"));
    }

    #[test]
    fn inline_describes_the_data_table_and_download_does_not() {
        let report = week_fixture();
        assert!(render(&report, Mode::Inline).contains("aria-describedby=\"trend-data\""));
        assert!(!render(&report, Mode::Download).contains("aria-describedby"));
    }

    #[test]
    fn modes_only_differ_in_size_and_caption() {
        let report = week_fixture();
        let inline = render(&report, Mode::Inline);
        let download = render(&report, Mode::Download);

        assert!(inline.contains("width=\"100%\""));
        assert!(inline.contains("preserveAspectRatio=\"xMidYMid meet\""));
        assert!(download.contains("width=\"720\" height=\"260\""));
        assert!(download.contains("viewBox=\"0 0 720 260\""));
        // Same number of bars in both modes.
        assert_eq!(
            inline.matches("<rect").count(),
            download.matches("<rect").count()
        );
    }

    #[test]
    fn zero_planned_buckets_render_a_stub_with_an_accessible_title() {
        let svg = render(&week_fixture(), Mode::Inline);
        assert!(svg.contains("<title>No TODOs recorded</title>"));
    }

    #[test]
    fn future_buckets_render_a_dashed_planned_ahead_marker() {
        let svg = render(&week_fixture(), Mode::Inline);
        assert!(svg.contains("stroke-dasharray=\"4 3\""));
        assert!(svg.contains("<title>Planned ahead: 1</title>"));
    }

    #[test]
    fn an_empty_period_still_renders_a_valid_svg_with_a_message() {
        let report = fixture(
            Period::Week,
            vec![
                bucket("2026-11-30", "2026-11-30", 0, 0, None, false, 0),
                bucket("2026-12-01", "2026-12-01", 0, 0, None, false, 0),
            ],
            Some(0),
        );
        let svg = render(&report, Mode::Download);

        assert!(svg.starts_with("<svg"));
        assert!(svg.ends_with("</svg>"));
        assert!(svg.contains("No TODOs recorded in this period"));
        assert!(svg.contains("0% (0/0 planned)"));
    }

    #[test]
    fn a_future_only_period_caption_reads_no_rate_yet() {
        let report = fixture(
            Period::Week,
            vec![bucket("2027-01-11", "2027-01-17", 0, 0, None, true, 3)],
            None,
        );
        let svg = render(&report, Mode::Download);

        assert!(svg.contains("no rate yet"));
        assert!(svg.contains("no completion rate yet"));
    }

    #[test]
    fn chart_is_self_contained_and_never_draws_todo_text() {
        let svg = render(&week_fixture(), Mode::Download);

        assert!(!svg.contains("<script"));
        assert!(!svg.contains("onload"));
        assert!(!svg.contains("<foreignObject"));
        assert!(!svg.contains("style="));
        assert!(!svg.contains("https://"));
        // The SVG namespace is the only external-looking string.
        assert_eq!(svg.matches("http://").count(), 1);
        assert!(svg.contains(ACCENT));
        assert!(svg.contains(MUTED));
        assert!(svg.contains(GRID));
    }

    // ---- helpers ---------------------------------------------------------

    fn rects(svg: &str) -> Vec<(f64, f64, f64, f64)> {
        svg.split("<rect ")
            .skip(1)
            .map(|tag| {
                let grab = |name: &str| -> f64 {
                    let start = tag.find(&format!("{name}=\"")).unwrap() + name.len() + 2;
                    let end = tag[start..].find('"').unwrap() + start;
                    tag[start..end].parse().unwrap()
                };
                (grab("x"), grab("y"), grab("width"), grab("height"))
            })
            .collect()
    }

    fn uniform(period: Period, count: usize, rate: Option<u8>) -> Report {
        let start = match period {
            Period::Year => date("2026-01-01"),
            _ => date("2026-11-30"),
        };
        let mut trend = Vec::new();
        for index in 0..count {
            let bucket_start = start + chrono::Duration::days(index as i64);
            trend.push(bucket(
                &bucket_start.format("%Y-%m-%d").to_string(),
                &bucket_start.format("%Y-%m-%d").to_string(),
                u32::from(rate.is_some()),
                rate.map(|_| 1).unwrap_or(0),
                rate,
                false,
                0,
            ));
        }
        fixture(period, trend, rate)
    }

    // ---- geometry --------------------------------------------------------

    #[test]
    fn geometry_seven_bars_stay_inside_the_plot_and_rest_on_the_baseline() {
        let svg = render(&week_fixture(), Mode::Inline);
        let bars = rects(&svg);
        assert_eq!(bars.len(), 7);
        for (x, y, width, height) in bars {
            assert!(x >= LEFT, "x {x} must stay right of the gutter");
            assert!(x + width <= RIGHT + 0.01, "bar exceeds the plot");
            assert!(width > 0.0);
            assert!((y + height - BASELINE).abs() < 0.01 || height == 2.0);
        }
    }

    #[test]
    fn geometry_thirty_one_bars_all_have_a_visible_width() {
        let svg = render(&uniform(Period::Month, 31, Some(50)), Mode::Inline);
        let bars = rects(&svg);
        assert_eq!(bars.len(), 31);
        assert!(
            bars.iter()
                .all(|(_, _, width, height)| *width >= 4.0 && *height > 0.0)
        );
        // Minimum 4 px gap between neighbours.
        for pair in bars.windows(2) {
            let gap = pair[1].0 - (pair[0].0 + pair[0].2);
            assert!(gap >= 3.99, "gap {gap}");
        }
    }

    #[test]
    fn geometry_handles_one_and_twelve_buckets_without_dividing_by_zero() {
        for count in [1usize, 12] {
            let svg = render(&uniform(Period::Year, count, Some(100)), Mode::Inline);
            let bars = rects(&svg);
            assert_eq!(bars.len(), count);
            assert!(
                bars.iter().all(|(x, _, width, _)| *x >= LEFT
                    && *width > 0.0
                    && x + width <= RIGHT + 0.01)
            );
        }
    }

    #[test]
    fn geometry_zero_and_full_rates_map_to_zero_and_full_height() {
        let zero = render(&uniform(Period::Week, 7, Some(0)), Mode::Inline);
        assert!(rects(&zero).iter().all(|(_, _, _, height)| *height == 0.0));

        let full = render(&uniform(Period::Week, 7, Some(100)), Mode::Inline);
        assert!(
            rects(&full)
                .iter()
                .all(|(_, _, _, height)| (*height - PLOT_HEIGHT).abs() < 0.01)
        );
    }

    #[test]
    fn geometry_clamps_a_broken_rate_above_one_hundred() {
        let svg = render(&uniform(Period::Week, 7, Some(150)), Mode::Inline);
        for (_, y, _, height) in rects(&svg) {
            assert!(y >= TOP - 0.01 && height <= PLOT_HEIGHT + 0.01);
        }
    }

    // ---- content ---------------------------------------------------------

    #[test]
    fn content_title_and_description_carry_rate_and_counts() {
        let svg = render(&week_fixture(), Mode::Download);
        assert!(svg.contains("<title id=\"trend-title\">Completion trend, Week"));
        assert!(svg.contains("7 buckets. Overall completion rate 40 percent (2 of 4 planned)."));
    }

    #[test]
    fn content_inline_has_no_caption_and_download_does() {
        let report = week_fixture();
        assert!(!render(&report, Mode::Inline).contains("<text x=\"56\" y=\"26\""));
        assert!(render(&report, Mode::Download).contains("<text x=\"56\" y=\"26\""));
    }

    #[test]
    fn content_zero_planned_and_future_buckets_are_textually_distinct() {
        let svg = render(&week_fixture(), Mode::Inline);
        assert!(svg.contains("<title>No TODOs recorded</title>"));
        assert!(svg.contains("<title>Planned ahead: 1</title>"));
    }

    #[test]
    fn content_empty_elapsed_and_future_only_captions() {
        let empty = fixture(
            Period::Week,
            (0..7)
                .map(|index| {
                    let day = date("2026-11-30") + chrono::Duration::days(index);
                    bucket(
                        &day.format("%Y-%m-%d").to_string(),
                        &day.format("%Y-%m-%d").to_string(),
                        0,
                        0,
                        None,
                        false,
                        0,
                    )
                })
                .collect(),
            Some(0),
        );
        assert_eq!(empty.rate, Some(0));
        assert!(render(&empty, Mode::Download).contains("0% (0/0 planned)"));

        let future = uniform(Period::Week, 7, None);
        assert_eq!(future.rate, None);
        assert!(render(&future, Mode::Download).contains("no rate yet"));
    }

    #[test]
    fn content_axis_labels_follow_the_period_granularity() {
        assert!(render(&week_fixture(), Mode::Inline).contains(">30 Nov<"));
        let month = render(&uniform(Period::Month, 31, Some(50)), Mode::Inline);
        // Every fifth day plus the first and last.
        assert!(month.contains(">30 Nov<"));
        assert!(month.contains(">5 Dec<"));
        assert!(month.contains(">30 Dec<"));
        assert!(!month.contains(">1 Dec<"));
        let months: Vec<Bucket> = (1..=12)
            .map(|month| {
                let start = NaiveDate::from_ymd_opt(2026, month, 1).unwrap();
                bucket(
                    &start.format("%Y-%m-%d").to_string(),
                    &start.format("%Y-%m-%d").to_string(),
                    1,
                    1,
                    Some(100),
                    false,
                    0,
                )
            })
            .collect();
        let year = render(&fixture(Period::Year, months, Some(100)), Mode::Inline);
        for label in ["Jan", "Feb", "Dec"] {
            assert!(year.contains(&format!(">{label}<")));
        }
        assert!(!year.contains(">Nov 2026<"));
    }

    // ---- safety ----------------------------------------------------------

    #[test]
    fn safety_has_no_scripts_handlers_foreign_content_or_external_references() {
        let svg = render(&week_fixture(), Mode::Download);
        for forbidden in [
            "<script",
            "onload",
            "<foreignObject",
            "https://",
            "javascript:",
            "style=",
        ] {
            assert!(!svg.contains(forbidden), "{forbidden} must not appear");
        }
        assert_eq!(svg.matches("http://").count(), 1);
        assert!(svg.contains("xmlns=\"http://www.w3.org/2000/svg\""));
    }

    #[test]
    fn safety_never_draws_todo_or_category_text() {
        let mut report = week_fixture();
        report.categories.push(crate::models::report::GroupRow {
            label: "Secret category <b>".to_string(),
            planned: 1,
            completed: 1,
            rate: 100,
        });
        let svg = render(&report, Mode::Download);
        assert!(!svg.contains("Secret"));
        assert!(!svg.contains("<b>"));
    }

    #[test]
    fn safety_escapes_every_dynamic_label() {
        // Labels come from dates, so the escaping path is exercised directly.
        assert_eq!(escape("a & b < c"), "a &amp; b &lt; c");
        let svg = render(&week_fixture(), Mode::Download);
        assert!(!svg.contains("&") || svg.contains("&amp;"));
    }

    #[test]
    fn safety_inline_and_download_differ_only_in_size_and_caption() {
        let report = week_fixture();
        let inline = render(&report, Mode::Inline);
        let download = render(&report, Mode::Download);
        assert_eq!(rects(&inline), rects(&download));
        assert!(inline.contains("aria-describedby=\"trend-data\""));
        assert!(!download.contains("aria-describedby"));
    }

    // ---- consistency -----------------------------------------------------

    #[test]
    fn consistency_colors_match_the_stylesheet_tokens() {
        let stylesheet = include_str!("../../static/styles.css");
        assert!(stylesheet.contains(&format!("--color-accent: {ACCENT};")));
        assert!(stylesheet.contains(&format!("--color-muted: {MUTED};")));
        assert!(stylesheet.contains(&format!("--color-border: {GRID};")));
    }

    #[test]
    fn consistency_the_download_is_a_complete_svg_document() {
        let svg = render(&week_fixture(), Mode::Download);
        assert!(svg.starts_with("<svg"));
        assert!(svg.trim_end().ends_with("</svg>"));
        assert_eq!(svg.matches("<svg").count(), 1);
        assert_eq!(svg.matches("</svg>").count(), 1);
    }
}
