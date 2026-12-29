use axum::response::Html;
use chrono::{Datelike, NaiveDate};

use super::html::escape;
use super::nav_view::Active;
use super::progress_view;
use super::todo_row_view::render_row;
use crate::models::todo::Todo;
use crate::services::todo_service::Progress;

/// Render the complete page for one selected day.
pub fn render(
    date: &str,
    todos: &[Todo],
    categories: &[String],
    has_recorded: bool,
    message: Option<&str>,
) -> Html<String> {
    let body = render_main(date, todos, categories, has_recorded, message);
    let todos_href = format!("/?date={date}");
    super::layout::page("Todos", body, Active::Todos, &todos_href)
}

/// Render just the `<main>` region so HTMX can replace it after cloning.
pub fn render_main(
    date: &str,
    todos: &[Todo],
    categories: &[String],
    has_recorded: bool,
    message: Option<&str>,
) -> String {
    let weekday = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(|parsed| parsed.weekday().number_from_monday())
        .unwrap_or(0);
    let weekday_name = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(|parsed| parsed.format("%A").to_string())
        .unwrap_or_else(|_| "unknown".to_string());
    let parsed_date = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .unwrap_or_else(|_| chrono::Local::now().date_naive());
    let previous_day = parsed_date
        .pred_opt()
        .map(|day| day.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| date.to_string());
    let next_day = parsed_date
        .succ_opt()
        .map(|day| day.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| date.to_string());

    let highest = todos.iter().map(|todo| todo.priority).max().unwrap_or(6);
    let row_count = highest.max(6);
    let by_priority = |priority: u32| todos.iter().find(|todo| todo.priority == priority);

    let mut rows = String::new();
    for priority in 1..=row_count {
        rows.push_str(&render_row(
            date,
            priority,
            by_priority(priority),
            categories,
        ));
    }

    let notice = if has_recorded {
        String::new()
    } else {
        "<p class=\"notice\" role=\"status\">Add a description to record at least one TODO for this day.</p>".to_string()
    };
    let message_markup = message
        .map(|text| format!("<p class=\"notice\" role=\"alert\">{}</p>", escape(text)))
        .unwrap_or_default();
    let clone_control = clone_control(date, &next_day, has_recorded);
    let progress = Progress::from_todos(todos);
    let gadget = progress_view::render(date, &progress);

    format!(
        r##"<main id="day-main" class="page">
  <header class="page-header">
    <h1>Daily TODOs</h1>
    <p class="selected-day"><time datetime="{date}">{date}</time> &middot;
      <span>{weekday_name}</span> <span class="weekday-value">(weekday {weekday})</span></p>
  </header>
  <div class="day-toolbar">
    {gadget}
    <nav class="day-filter" aria-label="Choose which day's TODOs to show">
      <form method="get" action="/day">
        <label for="day-filter-date">Show TODOs for</label>
        <input type="date" id="day-filter-date" name="date" value="{date}"
          hx-get="/day" hx-trigger="change delay:500ms" hx-sync="this:replace" hx-include="this">
        <button type="submit" class="button">View day</button>
      </form>
      <div class="day-nav">
        <a href="/day/{previous_day}">&larr; Previous day</a>
        <a href="/">Today</a>
        <a href="/day/{next_day}">Next day &rarr;</a>
      </div>
    </nav>
  </div>
  {notice}
  {message_markup}
  <form id="todo-form" class="todo-form" aria-label="TODOs for {date}">
    <ol id="todo-list" class="todo-list">{rows}</ol>
    <button type="button" id="add-row"
      hx-post="/day/{date}/todos" hx-target="#todo-list" hx-swap="beforeend"
      class="button">Add another TODO</button>
  </form>
  {clone_control}
  <div id="status" role="status" aria-live="polite" class="sr-only"></div>
</main>"##,
        date = date,
        weekday = weekday,
        weekday_name = weekday_name,
        previous_day = previous_day,
        next_day = next_day,
        notice = notice,
        message_markup = message_markup,
        gadget = gadget,
        rows = rows,
        clone_control = clone_control,
    )
}

/// The "Clone day" control. It stays visible on empty days but is disabled and
/// explains that there is nothing to clone. The wording names the selected day
/// as the source explicitly, so it is clear that any past, current or planned
/// day on screen can be cloned — not just today.
fn clone_control(date: &str, default_target: &str, has_recorded: bool) -> String {
    let disabled = if has_recorded { "" } else { " disabled" };
    let unavailable = if has_recorded {
        String::new()
    } else {
        "<p class=\"notice\" role=\"status\">There are no TODOs to clone for this day.</p>"
            .to_string()
    };

    format!(
        r##"<section class="clone-section" aria-labelledby="clone-heading">
    <h2 id="clone-heading">Clone day</h2>
    <form id="clone-form" class="clone-form" method="post" action="/todos/clone"
      hx-post="/todos/clone" hx-target="#day-main" hx-swap="outerHTML">
      <input type="hidden" name="source" value="{date}">
      <label for="clone-target">Copy the selected day's TODOs to</label>
      <input type="date" id="clone-target" name="target" value="{default_target}" required
        aria-describedby="clone-help clone-status"{disabled}>
      <button type="submit" class="button"{disabled}>Clone day</button>
      <p id="clone-help" class="hint">The source is the selected day ({date}) &mdash; past, today or planned.
        Copies keep the description, priority and category, always start not done,
        and running the clone twice creates two copies.</p>
      <p id="clone-status" class="field-error" role="alert" aria-live="assertive"></p>
    </form>
    {unavailable}
  </section>"##,
        date = date,
        default_target = default_target,
        disabled = disabled,
        unavailable = unavailable,
    )
}

/// Fragment for a newly added row.
pub fn new_row(date: &str, priority: u32, categories: &[String]) -> Html<String> {
    Html(render_row(date, priority, None, categories))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::todo::Todo;

    #[test]
    fn renders_only_todo_controls() {
        let categories = vec!["Shopping".to_string()];
        let body = render_main("2026-11-26", &[], &categories, true, None);
        assert!(body.contains("id=\"todo-form\""));
        assert!(body.contains("name=\"todo-1\""));
        assert!(body.contains("name=\"category-1\""));
        assert!(body.contains("name=\"is_done-1\""));
        assert!(!body.contains("id=\"category-form\""));
        assert!(!body.contains("name=\"name\""));
        assert!(body.contains("id=\"clone-form\""));
    }

    #[test]
    fn day_filter_debounces_date_change_to_keep_keyboard_year_editing_intact() {
        let body = render_main("2026-11-26", &[], &[], true, None);
        // Scope to the day-filter input tag: the row checkbox/category triggers
        // legitimately use a bare `change` (they fire once per toggle/selection).
        let start = body.find("id=\"day-filter-date\"").unwrap();
        let end = start + body[start..].find('>').unwrap();
        let day_filter = &body[start..end];
        // A bare `change` trigger fires on every year digit of a date input and
        // navigates away mid-edit, destroying focus. The trigger must be
        // debounced and replace any in-flight request so typing a year works.
        assert!(day_filter.contains("hx-trigger=\"change delay:500ms\""));
        assert!(day_filter.contains("hx-sync=\"this:replace\""));
        assert!(!day_filter.contains("hx-trigger=\"change\""));
    }

    #[test]
    fn enables_clone_only_when_the_day_has_recorded_todos() {
        let categories = vec!["Shopping".to_string()];
        let empty = render_main("2026-11-26", &[], &categories, false, None);
        assert!(empty.contains("There are no TODOs to clone for this day."));
        assert!(
            empty.contains("id=\"clone-target\" name=\"target\" value=\"2026-11-27\" required")
        );
        assert!(
            empty.contains(
                "required\n        aria-describedby=\"clone-help clone-status\" disabled"
            )
        );

        let todo = Todo::new("2026-11-26", "Buy supplies", 1, false, "Shopping").unwrap();
        let filled = render_main("2026-11-26", &[todo], &categories, true, None);
        assert!(!filled.contains("There are no TODOs to clone"));
        assert!(!filled.contains("disabled"));
        assert!(filled.contains("hx-post=\"/todos/clone\""));
        assert!(filled.contains("hx-target=\"#day-main\""));
    }

    #[test]
    fn renders_the_progress_gadget_left_of_the_day_navigation() {
        let categories = vec!["Shopping".to_string()];
        let todos = vec![
            Todo::new("2026-11-26", "Buy supplies", 1, true, "Shopping").unwrap(),
            Todo::new("2026-11-26", "Clean desk", 2, false, "").unwrap(),
        ];
        let body = render_main("2026-11-26", &todos, &categories, true, None);

        // The gadget shares one toolbar row with the day navigation and comes
        // first (left), so the TODO list starts higher up and fits without
        // scrolling. It must still precede the list itself.
        let toolbar = body.find("class=\"day-toolbar\"").unwrap();
        let gadget = body.find("id=\"progress-gadget\"").unwrap();
        let nav = body.find("class=\"day-filter\"").unwrap();
        let list = body.find("id=\"todo-list\"").unwrap();
        assert!(toolbar < gadget);
        assert!(gadget < nav);
        assert!(nav < list);
        assert!(body.contains("aria-label=\"50 percent complete\""));
        assert!(body.contains("<dt>Total</dt>"));
        assert!(body.contains("<dd>2</dd>"));
    }

    #[test]
    fn shows_zero_progress_on_a_day_without_todos() {
        let categories = vec!["Shopping".to_string()];
        let body = render_main("2026-11-26", &[], &categories, false, None);
        assert!(body.contains("progress-percent is-empty"));
        assert!(body.contains("aria-label=\"0 percent complete\""));
        assert!(body.contains("aria-live=\"polite\""));
    }

    #[test]
    fn shows_the_clone_confirmation_message() {
        let categories = vec!["Shopping".to_string()];
        let body = render_main(
            "2026-12-01",
            &[],
            &categories,
            false,
            Some("Cloned 2 TODOs from 2026-11-26 to 2026-12-01 (Tuesday)."),
        );
        assert!(body.contains("Cloned 2 TODOs from 2026-11-26 to 2026-12-01 (Tuesday)."));
        assert!(body.contains("<time datetime=\"2026-12-01\">2026-12-01</time>"));
        assert!(body.contains("Tuesday"));
    }

    #[test]
    fn clone_form_sources_the_selected_day_not_today() {
        // Regression for 014: the clone source must be the day on screen, so a
        // past day or a planned future day can be cloned after navigating to it.
        let categories = vec!["Shopping".to_string()];
        let past = Todo::new("2026-11-26", "Past routine", 1, true, "Shopping").unwrap();
        let past_body = render_main("2026-11-26", &[past], &categories, true, None);
        assert!(past_body.contains("name=\"source\" value=\"2026-11-26\""));

        let planned = Todo::new("2027-01-15", "Planned routine", 1, false, "Shopping").unwrap();
        let planned_body = render_main("2027-01-15", &[planned], &categories, true, None);
        assert!(planned_body.contains("name=\"source\" value=\"2027-01-15\""));
    }

    #[test]
    fn clone_wording_names_the_selected_day_as_the_source() {
        let categories = vec!["Shopping".to_string()];
        let todo = Todo::new("2026-11-26", "Past routine", 1, false, "Shopping").unwrap();
        let body = render_main("2026-11-26", &[todo], &categories, true, None);
        assert!(body.contains("Copy the selected day's TODOs to"));
        assert!(body.contains("The source is the selected day (2026-11-26)"));
        assert!(body.contains("past, today or planned"));
    }
}
