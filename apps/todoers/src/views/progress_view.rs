use super::html::escape;
use crate::services::todo_service::Progress;

const RING_RADIUS: f64 = 52.0;

fn ring_circumference() -> f64 {
    2.0 * std::f64::consts::PI * RING_RADIUS
}

/// The reusable progress gadget for one day: three figures plus a completion
/// ring. Counts are always supplied by the server, never read from the DOM.
pub fn render(date: &str, progress: &Progress) -> String {
    render_with(date, progress, false)
}

/// The gadget's statistics as an out-of-band swap. The section and its
/// `aria-live` body stay in the DOM so screen readers announce count changes.
pub fn render_oob(date: &str, progress: &Progress) -> String {
    render_with(date, progress, true)
}

fn render_with(date: &str, progress: &Progress, oob: bool) -> String {
    let percent = progress.percent();
    let circumference = ring_circumference();
    let offset = circumference * (1.0 - percent as f64 / 100.0);
    let empty_class = if progress.total == 0 { " is-empty" } else { "" };
    let body = format!(
        r##"
    <div class="progress-ring" role="img" aria-label="{percent} percent complete">
      <svg viewBox="0 0 120 120" aria-hidden="true" focusable="false">
        <circle class="progress-ring-track" cx="60" cy="60" r="52"></circle>
        <circle class="progress-ring-fill" cx="60" cy="60" r="52"
          stroke-dasharray="{circumference:.2}" stroke-dashoffset="{offset:.2}"></circle>
      </svg>
      <span class="progress-percent{empty_class}" aria-hidden="true"><span class="progress-percent-value">{percent}<span class="progress-percent-sign">%</span></span></span>
    </div>
    <dl class="progress-stats">
      <div class="progress-stat">
        <dt>Total</dt>
        <dd>{total}</dd>
      </div>
      <div class="progress-stat progress-stat-done">
        <dt>Completed</dt>
        <dd><span class="progress-check" aria-hidden="true">&#10003;</span>{completed}</dd>
      </div>
      <div class="progress-stat progress-stat-pending">
        <dt>Pending</dt>
        <dd>{pending}</dd>
      </div>
    </dl>
  "##,
        percent = percent,
        circumference = circumference,
        offset = offset,
        empty_class = empty_class,
        total = progress.total,
        completed = progress.completed,
        pending = progress.pending,
    );

    if oob {
        format!(
            r##"<div id="progress-gadget-body" hx-swap-oob="innerHTML">{body}</div>"##,
            body = body,
        )
    } else {
        format!(
            r##"<section id="progress-gadget" class="progress-gadget" aria-labelledby="progress-heading">
  <h2 id="progress-heading" class="sr-only">Progress for <time datetime="{date}">{date}</time></h2>
  <div id="progress-gadget-body" class="progress-gadget-body" aria-live="polite" aria-atomic="true">{body}</div>
</section>"##,
            date = escape(date),
            body = body,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_the_three_figures_and_the_completion_percentage() {
        let progress = Progress {
            total: 4,
            completed: 3,
            pending: 1,
        };
        let markup = render("2026-11-26", &progress);

        assert!(markup.contains("id=\"progress-gadget\""));
        assert!(markup.contains("id=\"progress-gadget-body\""));
        assert!(markup.contains("aria-live=\"polite\""));
        assert!(markup.contains("<dt>Total</dt>"));
        assert!(markup.contains("<dd>4</dd>"));
        assert!(markup.contains("<dt>Completed</dt>"));
        assert!(markup.contains(
            "<dd><span class=\"progress-check\" aria-hidden=\"true\">&#10003;</span>3</dd>"
        ));
        assert!(markup.contains("<dt>Pending</dt>"));
        assert!(markup.contains("<dd>1</dd>"));
        assert!(markup.contains("aria-label=\"75 percent complete\""));
        assert!(markup.contains(">75<span class=\"progress-percent-sign\">%</span>"));
        assert!(markup.contains("stroke-dasharray=\"326.73\""));
        assert!(markup.contains("stroke-dashoffset=\"81.68\""));
        assert!(!markup.contains("hx-swap-oob"));
    }

    #[test]
    fn marks_completed_with_a_non_color_cue() {
        let progress = Progress {
            total: 2,
            completed: 1,
            pending: 1,
        };
        let markup = render("2026-11-26", &progress);

        assert!(
            markup.contains("<span class=\"progress-check\" aria-hidden=\"true\">&#10003;</span>")
        );
    }

    #[test]
    fn renders_an_empty_progress_state_for_a_day_without_todos() {
        let progress = Progress::from_todos(&[]);
        let markup = render("2026-11-26", &progress);

        assert!(markup.contains("progress-percent is-empty"));
        assert!(markup.contains("aria-label=\"0 percent complete\""));
        assert!(markup.contains("<dd>0</dd>"));
        assert!(markup.contains("stroke-dashoffset=\"326.73\""));
    }

    #[test]
    fn renders_a_full_ring_for_a_single_completed_todo() {
        let progress = Progress {
            total: 1,
            completed: 1,
            pending: 0,
        };
        let markup = render("2026-11-26", &progress);

        assert!(markup.contains("aria-label=\"100 percent complete\""));
        assert!(markup.contains(
            "<dd><span class=\"progress-check\" aria-hidden=\"true\">&#10003;</span>1</dd>"
        ));
        assert!(markup.contains("stroke-dashoffset=\"0.00\""));
    }

    #[test]
    fn renders_an_out_of_band_variant_for_live_toggles() {
        let progress = Progress {
            total: 2,
            completed: 1,
            pending: 1,
        };
        let markup = render_oob("2026-11-26", &progress);

        assert!(markup.contains("id=\"progress-gadget-body\""));
        assert!(markup.contains("hx-swap-oob=\"innerHTML\""));
        assert!(markup.contains("aria-label=\"50 percent complete\""));
        assert!(!markup.contains("<section"));
    }
}
