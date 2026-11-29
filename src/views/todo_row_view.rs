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

/// Render one editable TODO row (or an empty placeholder row).
pub fn render_row(date: &str, priority: u32, todo: Option<&Todo>, categories: &[String]) -> String {
    let description = todo.map(|item| item.todo.as_str()).unwrap_or("");
    let category = todo.map(|item| item.category.as_str()).unwrap_or("");
    let done = todo.map(|item| item.is_done).unwrap_or(false);
    let base = format!("todo-{}-{}", date.replace('-', ""), priority);
    let options = category_options(categories, category);
    let checkbox_markup = checkbox(date, priority, done, false);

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
</li>"##,
        priority = priority,
        checkbox_markup = checkbox_markup,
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
    Html(format!(
        "<span id=\"status\" hx-swap-oob=\"true\" role=\"status\" aria-live=\"polite\">{}</span>",
        escape(message)
    ))
}
