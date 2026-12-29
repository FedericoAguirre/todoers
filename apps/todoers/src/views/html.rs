/// Centralized output encoding for all user-entered values.
pub fn escape(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&#39;"),
            _ => output.push(character),
        }
    }
    output
}

/// Percent-encode a value for use in a URL path segment.
pub fn url_encode(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                output.push(byte as char)
            }
            _ => output.push_str(&format!("%{byte:02X}")),
        }
    }
    output
}

/// Accessible live-region fragment that replaces `#status` out of band.
pub fn oob_status(message: &str) -> String {
    format!(
        "<span id=\"status\" hx-swap-oob=\"true\" role=\"status\" aria-live=\"polite\">{}</span>",
        escape(message)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_html_metacharacters() {
        assert_eq!(
            escape("<a href=\"x\">&'"),
            "&lt;a href=&quot;x&quot;&gt;&amp;&#39;"
        );
    }

    #[test]
    fn encodes_url_path_segments() {
        assert_eq!(url_encode("Home & Garden"), "Home%20%26%20Garden");
        assert_eq!(url_encode("a/b?c=d"), "a%2Fb%3Fc%3Dd");
        assert_eq!(url_encode("Café"), "Caf%C3%A9");
    }

    #[test]
    fn builds_an_out_of_band_status_message() {
        assert!(oob_status("Saved").contains("hx-swap-oob=\"true\""));
        assert!(oob_status("Saved").contains("Saved"));
    }
}
