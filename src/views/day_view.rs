use axum::response::Html;
use chrono::{Datelike, NaiveDate};

use super::html::escape;
use super::nav_view::Active;
use super::todo_row_view::render_row;
use crate::models::todo::Todo;

/// Render the complete page for one selected day.
pub fn render(
    date: &str,
    todos: &[Todo],
    categories: &[String],
    has_recorded: bool,
    message: Option<&str>,
) -> Html<String> {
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

    let body = format!(
        r##"<main class="page">
  <header class="page-header">
    <h1>Daily TODOs</h1>
    <p class="selected-day"><time datetime="{date}">{date}</time> &middot;
      <span>{weekday_name}</span> <span class="weekday-value">(weekday {weekday})</span></p>
  </header>
  <nav class="day-filter" aria-label="Choose which day's TODOs to show">
    <form method="get" action="/day">
      <label for="day-filter-date">Show TODOs for</label>
      <input type="date" id="day-filter-date" name="date" value="{date}"
        hx-get="/day" hx-trigger="change" hx-include="this">
      <button type="submit" class="button">View day</button>
    </form>
    <div class="day-nav">
      <a href="/day/{previous_day}">&larr; Previous day</a>
      <a href="/">Today</a>
      <a href="/day/{next_day}">Next day &rarr;</a>
    </div>
  </nav>
  {notice}
  {message_markup}
  <form id="todo-form" class="todo-form" aria-label="TODOs for {date}">
    <ol id="todo-list" class="todo-list">{rows}</ol>
    <button type="button" id="add-row"
      hx-post="/day/{date}/todos" hx-target="#todo-list" hx-swap="beforeend"
      class="button">Add another TODO</button>
  </form>
  <div id="status" role="status" aria-live="polite" class="sr-only"></div>
</main>"##,
        date = date,
        weekday = weekday,
        weekday_name = weekday_name,
        previous_day = previous_day,
        next_day = next_day,
        notice = notice,
        message_markup = message_markup,
        rows = rows,
    );

    let todos_href = format!("/?date={date}");
    super::layout::page("Todos", body, Active::Todos, &todos_href)
}

/// Fragment for a newly added row.
pub fn new_row(date: &str, priority: u32, categories: &[String]) -> Html<String> {
    Html(render_row(date, priority, None, categories))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_only_todo_controls() {
        let categories = vec!["Shopping".to_string()];
        let body = render("2026-11-26", &[], &categories, true, None).0;
        assert!(body.contains("id=\"todo-form\""));
        assert!(body.contains("name=\"todo-1\""));
        assert!(body.contains("name=\"category-1\""));
        assert!(body.contains("name=\"is_done-1\""));
        assert!(!body.contains("id=\"category-form\""));
        assert!(!body.contains("name=\"name\""));
        assert!(body.contains(">Todos</a>"));
    }
}
