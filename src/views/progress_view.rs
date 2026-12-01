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

/// The same gadget as an out-of-band swap so toggling `is_done` refreshes the
/// counts without a full page reload.
pub fn render_oob(date: &str, progress: &Progress) -> String {
    render_with(date, progress, true)
}

fn render_with(date: &str, progress: &Progress, oob: bool) -> String {
    let percent = progress.percent();
    let circumference = ring_circumference();
    let offset = circumference * (1.0 - percent as f64 / 100.0);
    let oob_attribute = if oob {
        " hx-swap-oob=\"outerHTML\""
    } else {
        ""
    };
    let empty_class = if progress.total == 0 { " is-empty" } else { "" };

    format!(
        r##"<section id="progress-gadget" class="progress-gadget{empty_class}" aria-labelledby="progress-heading"{oob_attribute}>
  <h2 id="progress-heading" class="sr-only">Progress for <time datetime="{date}">{date}</time></h2>
  <div class="progress-ring" role="img" aria-label="{percent} percent complete">
    <svg viewBox="0 0 120 120" aria-hidden="true" focusable="false">
      <circle class="progress-ring-track" cx="60" cy="60" r="52"></circle>
      <circle class="progress-ring-fill" cx="60" cy="60" r="52"
        stroke-dasharray="{circumference:.2}" stroke-dashoffset="{offset:.2}"></circle>
    </svg>
    <span class="progress-percent" aria-hidden="true"><span class="progress-percent-value">{percent}<span class="progress-percent-sign">%</span></span></span>
  </div>
  <dl class="progress-stats">
    <div class="progress-stat">
      <dt>Total</dt>
      <dd>{total}</dd>
    </div>
    <div class="progress-stat progress-stat-done">
      <dt>Completed</dt>
      <dd>{completed}</dd>
    </div>
    <div class="progress-stat progress-stat-pending">
      <dt>Pending</dt>
      <dd>{pending}</dd>
    </div>
  </dl>
</section>"##,
        date = escape(date),
        percent = percent,
        circumference = circumference,
        offset = offset,
        total = progress.total,
        completed = progress.completed,
        pending = progress.pending,
        empty_class = empty_class,
        oob_attribute = oob_attribute,
    )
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
        assert!(markup.contains("<dt>Total</dt>"));
        assert!(markup.contains("<dd>4</dd>"));
        assert!(markup.contains("<dt>Completed</dt>"));
        assert!(markup.contains("<dd>3</dd>"));
        assert!(markup.contains("<dt>Pending</dt>"));
        assert!(markup.contains("<dd>1</dd>"));
        assert!(markup.contains("aria-label=\"75 percent complete\""));
        assert!(markup.contains(">75<span class=\"progress-percent-sign\">%</span>"));
        assert!(markup.contains("stroke-dasharray=\"326.73\""));
        assert!(markup.contains("stroke-dashoffset=\"81.68\""));
        assert!(!markup.contains("hx-swap-oob"));
    }

    #[test]
    fn renders_an_empty_progress_state_for_a_day_without_todos() {
        let progress = Progress::from_todos(&[]);
        let markup = render("2026-11-26", &progress);

        assert!(markup.contains("progress-gadget is-empty"));
        assert!(markup.contains("aria-label=\"0 percent complete\""));
        assert!(markup.contains("<dd>0</dd>"));
        assert!(markup.contains("stroke-dashoffset=\"326.73\""));
    }

    #[test]
    fn renders_an_out_of_band_variant_for_live_toggles() {
        let progress = Progress {
            total: 2,
            completed: 1,
            pending: 1,
        };
        let markup = render_oob("2026-11-26", &progress);

        assert!(markup.contains("id=\"progress-gadget\""));
        assert!(markup.contains("hx-swap-oob=\"outerHTML\""));
        assert!(markup.contains("aria-label=\"50 percent complete\""));
    }
}
