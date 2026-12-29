use axum::response::Html;

use super::html::escape;
use crate::models::todo::Todo;

/// Build the options for a category dropdown with the stored value pre-selected.
pub fn category_options(categories: &[String], selected: &str) -> String {
    let mut markup = String::from("<option value=\"\">&mdash; none &mdash;</option>");
    for category in categories {
        let selected_attribute = if category == selected {
            " selected"
        } else {
            ""
        };
        markup.push_str(&format!(
            "<option value=\"{}\"{}>{}</option>",
            escape(category),
            selected_attribute,
            escape(category)
        ));
    }
    markup
}

fn checkbox(date: &str, priority: u32, done: bool, oob: bool) -> String {
    let base = format!("todo-{}-{}", date.replace('-', ""), priority);
    let checked = if done { " checked" } else { "" };
    let oob_attribute = if oob { " hx-swap-oob=\"true\"" } else { "" };
    format!(
        "<input type=\"checkbox\" id=\"done-{base}\" name=\"is_done-{priority}\" \
         hx-patch=\"/todos/{date}/{priority}/done\" hx-trigger=\"change\" \
         hx-target=\"#done-cell-{priority}\" hx-swap=\"innerHTML\" \
         aria-label=\"Mark task at priority {priority} done\"{oob_attribute}{checked}>",
        base = base,
        date = date,
        priority = priority,
        oob_attribute = oob_attribute,
        checked = checked,
    )
}

/// Inner markup of the minutes cell: a compact number input plus its unit.
///
/// The label names the task so screen readers know which row the minutes
/// belong to; an empty description falls back to the row position.
pub fn minutes_input(date: &str, priority: u32, minutes: u32, description: &str) -> String {
    let base = format!("todo-{}-{}", date.replace('-', ""), priority);
    let label = if description.trim().is_empty() {
        format!("Minutes for priority {priority}")
    } else {
        format!("Minutes dedicated to {}", escape(description))
    };
    format!(
        r##"<input class="minutes-input" id="minutes-{base}" name="time_minutes-{priority}"
      type="number" min="0" max="{max}" step="1" inputmode="numeric" value="{minutes}"
      hx-patch="/todos/{date}/{priority}/minutes"
      hx-trigger="change, keydown[key=='Enter']"
      hx-target="#minutes-cell-{priority}" hx-swap="innerHTML"
      aria-label="{label}"><span class="minutes-unit" aria-hidden="true">min</span>"##,
        base = base,
        priority = priority,
        max = crate::models::todo::MAX_TIME_MINUTES,
        minutes = minutes,
        date = date,
        label = label,
    )
}

/// Fragment returned by the minutes endpoint: the cell's inner markup.
pub fn minutes_fragment(date: &str, priority: u32, minutes: u32, description: &str) -> String {
    minutes_input(date, priority, minutes, description)
}

/// Render one editable TODO row (or an empty placeholder row).
pub fn render_row(date: &str, priority: u32, todo: Option<&Todo>, categories: &[String]) -> String {
    let description = todo.map(|item| item.todo.as_str()).unwrap_or("");
    let category = todo.map(|item| item.category.as_str()).unwrap_or("");
    let done = todo.map(|item| item.is_done).unwrap_or(false);
    let minutes = todo.map(|item| item.time_minutes).unwrap_or(0);
    let base = format!("todo-{}-{}", date.replace('-', ""), priority);
    let options = category_options(categories, category);
    let checkbox_markup = checkbox(date, priority, done, false);
    let minutes_markup = minutes_input(date, priority, minutes, description);

    format!(
        r##"<li class="todo-row" id="row-{priority}">
  <span class="priority-badge" aria-label="Priority {priority}">{priority}</span>
  <div class="row-main">
    <label class="sr-only" for="desc-{base}">Description for priority {priority}</label>
    <input id="desc-{base}" name="todo-{priority}" type="text" value="{description}"
      hx-patch="/todos/{date}/{priority}/description"
      hx-trigger="change, keyup changed delay:300ms"
      hx-target="#status" hx-swap="innerHTML" autocomplete="off">
  </div>
  <div class="row-category">
    <label class="sr-only" for="cat-{base}">Category for priority {priority}</label>
    <select id="cat-{base}" name="category-{priority}"
      hx-patch="/todos/{date}/{priority}/category" hx-trigger="change"
      hx-target="#status" hx-swap="innerHTML">{options}</select>
  </div>
  <div class="row-check">
    {checkbox_markup}
    <span id="done-cell-{priority}" class="sr-only"></span>
  </div>
  <div class="row-minutes" id="minutes-cell-{priority}">{minutes_markup}</div>
</li>"##,
        priority = priority,
        checkbox_markup = checkbox_markup,
        minutes_markup = minutes_markup,
        base = base,
        description = escape(description),
        date = date,
        options = options,
    )
}

/// Fragment returned by the done-state endpoint.
pub fn checkbox_fragment(date: &str, priority: u32, done: bool) -> Html<String> {
    Html(checkbox(date, priority, done, true))
}

/// Fragment returned by auto-save endpoints: an accessible live status message.
pub fn status_fragment(message: &str) -> Html<String> {
    Html(super::html::oob_status(message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_priority_description_category_done_and_minutes_in_order() {
        let todo = Todo::new("2026-12-01", "Buy supplies", 1, true, "Work")
            .unwrap()
            .with_minutes(45);
        let markup = render_row("2026-12-01", 1, Some(&todo), &["Work".to_string()]);

        let priority = markup.find("class=\"priority-badge\"").unwrap();
        let description = markup.find("id=\"desc-todo-20261201-1\"").unwrap();
        let category = markup.find("id=\"cat-todo-20261201-1\"").unwrap();
        let checkbox = markup.find("type=\"checkbox\"").unwrap();
        let minutes = markup.find("id=\"minutes-cell-1\"").unwrap();
        assert!(priority < description);
        assert!(description < category);
        assert!(category < checkbox);
        assert!(checkbox < minutes);

        assert!(markup.contains("type=\"number\" min=\"0\" max=\"10080\" step=\"1\""));
        assert!(markup.contains("inputmode=\"numeric\""));
        assert!(markup.contains("value=\"45\""));
        assert!(markup.contains("class=\"minutes-unit\""));
        assert!(markup.contains(">min</span>"));
        assert!(markup.contains("aria-label=\"Minutes dedicated to Buy supplies\""));
        assert!(markup.contains("hx-patch=\"/todos/2026-12-01/1/minutes\""));
        assert!(markup.contains("hx-trigger=\"change, keydown[key=='Enter']\""));
    }

    #[test]
    fn renders_a_stored_zero_as_zero_and_falls_back_to_the_row_position() {
        let todo = Todo::new("2026-12-01", "", 2, false, "").unwrap();
        let markup = render_row("2026-12-01", 2, Some(&todo), &[]);
        assert!(markup.contains("value=\"0\""));
        assert!(!markup.contains("placeholder="));
        assert!(markup.contains("aria-label=\"Minutes for priority 2\""));
    }

    #[test]
    fn a_placeholder_row_also_offers_the_minutes_input() {
        let markup = render_row("2026-12-01", 3, None, &[]);
        assert!(markup.contains("id=\"minutes-cell-3\""));
        assert!(markup.contains("value=\"0\""));
        assert!(!markup.contains("placeholder="));
    }
}
