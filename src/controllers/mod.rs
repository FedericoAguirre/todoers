pub mod category_controller;
pub mod day_controller;
pub mod todo_controller;

use std::collections::HashMap;

/// Minimal URL-encoded form parser; avoids an extra serde dependency.
pub fn parse_form(bytes: &[u8]) -> HashMap<String, String> {
    let body = String::from_utf8_lossy(bytes);
    let mut fields = HashMap::new();
    for pair in body.split('&') {
        if pair.is_empty() {
            continue;
        }
        let mut parts = pair.splitn(2, '=');
        let key = decode(parts.next().unwrap_or(""));
        let value = decode(parts.next().unwrap_or(""));
        fields.insert(key, value);
    }
    fields
}

/// Pick the value belonging to one row when HTMX submits the whole form.
pub fn field_for<'a>(
    form: &'a HashMap<String, String>,
    prefix: &str,
    priority: u32,
    legacy: &str,
) -> Option<&'a str> {
    form.get(&format!("{prefix}-{priority}"))
        .or_else(|| form.get(legacy))
        .map(String::as_str)
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = &value[index + 1..index + 3];
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        decoded.push(byte);
                        index += 3;
                    }
                    Err(_) => {
                        decoded.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_url_encoded_forms() {
        let fields = parse_form(b"todo=Buy+supplies&category=Shopping");
        assert_eq!(fields.get("todo").unwrap(), "Buy supplies");
        assert_eq!(fields.get("category").unwrap(), "Shopping");
    }

    #[test]
    fn selects_the_edited_row_from_a_full_form_submission() {
        // HTMX serializes every row in the form; only the target row's value matters.
        let fields = parse_form(
            b"todo-1=Buy+supplies&todo-2=&todo-3=&category-1=Shopping&category-2=&is_done-1=on",
        );
        assert_eq!(field_for(&fields, "todo", 1, "todo"), Some("Buy supplies"));
        assert_eq!(field_for(&fields, "todo", 2, "todo"), Some(""));
        assert_eq!(
            field_for(&fields, "category", 1, "category"),
            Some("Shopping")
        );
        assert_eq!(field_for(&fields, "is_done", 1, "is_done"), Some("on"));
        assert_eq!(field_for(&fields, "is_done", 2, "is_done"), None);
    }
}
