use axum::response::Html;

use super::html::{escape, url_encode};
use super::nav_view::Active;

/// Render the `<li>` items for the category catalog, including the empty state.
pub fn list(categories: &[String]) -> String {
    if categories.is_empty() {
        return "<li class=\"category-empty\">No categories yet. Add one above.</li>".to_string();
    }

    let mut markup = String::new();
    for name in categories {
        let encoded = url_encode(name);
        let label = escape(name);
        markup.push_str(&format!(
            r##"<li>
      <span class="category-name">{label}</span>
      <button type="button" class="button button-danger button-small category-delete"
        hx-delete="/categories/{encoded}" hx-target="#category-list" hx-swap="innerHTML"
        aria-label="Delete category {label}">Delete</button>
    </li>"##,
            label = label,
            encoded = encoded,
        ));
    }
    markup
}

/// Render the dedicated Categories page: create, list and delete categories.
pub fn render(categories: &[String], todos_href: &str) -> Html<String> {
    let items = list(categories);
    let body = format!(
        r##"<main class="page">
  <header class="page-header">
    <h1>Categories</h1>
    <p class="selected-day">Manage the shared catalog used by every TODO dropdown.</p>
  </header>
  <section class="category-section" aria-labelledby="category-add-heading">
    <h2 id="category-add-heading">Add a category</h2>
    <form id="category-form" hx-post="/categories" hx-target="#category-list" hx-swap="innerHTML">
      <label for="category-name">New category</label>
      <input id="category-name" name="name" type="text" required maxlength="60"
        placeholder="e.g. Errands" aria-describedby="category-help category-error">
      <button type="submit" class="button">Add category</button>
      <p id="category-help" class="hint">Names are unique and available on the Todos page immediately.</p>
      <p id="category-error" class="field-error" role="alert" aria-live="assertive"></p>
    </form>
  </section>
  <section class="category-list-section" aria-labelledby="category-list-heading">
    <h2 id="category-list-heading">Your categories</h2>
    <ul id="category-list" class="category-list">{items}</ul>
  </section>
  <div id="status" role="status" aria-live="polite" class="sr-only"></div>
</main>"##,
        items = items,
    );

    super::layout::page("Categories", body, Active::Categories, todos_href)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_only_category_controls() {
        let categories = vec!["Errands".to_string(), "Home & Garden".to_string()];
        let body = render(&categories, "/").0;
        assert!(body.contains("id=\"category-form\""));
        assert!(body.contains("id=\"category-list\""));
        assert!(body.contains("hx-delete=\"/categories/Home%20%26%20Garden\""));
        assert!(!body.contains("id=\"todo-form\""));
        assert!(!body.contains("name=\"todo-1\""));
        assert!(body.contains("aria-current=\"page\""));
    }

    #[test]
    fn renders_the_empty_state() {
        assert!(list(&[]).contains("No categories yet"));
    }
}
