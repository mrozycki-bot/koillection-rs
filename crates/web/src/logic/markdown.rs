//! Links in Markdown. The text can come from another user, so only known schemes become links.

const SAFE_SCHEMES: [&str; 3] = ["http", "https", "mailto"];

/// The address if a link may open it: a relative one or one with a safe scheme.
pub fn safe_url(url: &str) -> Option<&str> {
    // Browsers skip these characters, also within the scheme, so `java\tscript:` would run
    let url = url.trim_matches(|c: char| c <= ' ');
    if url.is_empty() || url.contains(char::is_control) {
        return None;
    }
    let scheme = match url.find([':', '/', '?', '#']) {
        Some(end) if url[end..].starts_with(':') => &url[..end],
        _ => return Some(url),
    };
    SAFE_SCHEMES
        .iter()
        .any(|safe| scheme.eq_ignore_ascii_case(safe))
        .then_some(url)
}

/// A piece of plain text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextPart<'a> {
    Text(&'a str),
    Url(&'a str),
}

/// Finds the web addresses in a text, as Legacy PHP does.
pub fn split_urls(text: &str) -> Vec<TextPart<'_>> {
    let mut parts = Vec::new();
    // Up to here the text is in `parts`
    let mut done = 0;
    let mut from = 0;
    while let Some(found) = text[from..].find("http") {
        let start = from + found;
        from = start + "http".len();
        let after_word = text[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric);
        let url = url_at_start(&text[start..]);
        if after_word || url.is_empty() {
            continue;
        }
        if start > done {
            parts.push(TextPart::Text(&text[done..start]));
        }
        parts.push(TextPart::Url(url));
        done = start + url.len();
        from = done;
    }
    if done < text.len() {
        parts.push(TextPart::Text(&text[done..]));
    }
    parts
}

/// The web address that the text starts with, without the punctuation of the sentence around it.
/// Empty if there is none.
fn url_at_start(text: &str) -> &str {
    let Some(rest) = ["https://", "http://"]
        .iter()
        .find_map(|scheme| text.strip_prefix(scheme))
    else {
        return "";
    };
    let end = rest
        .find(|c: char| c.is_whitespace() || c.is_control() || c == '<')
        .unwrap_or(rest.len());
    let mut host_and_path = &rest[..end];
    let mut open = host_and_path.matches('(').count();
    let mut closed = host_and_path.matches(')').count();
    while let Some(last) = host_and_path.chars().next_back() {
        match last {
            ')' if closed > open => closed -= 1,
            '(' => open -= 1,
            '?' | '!' | '.' | ',' | ':' | ';' | '*' | '_' | '~' | '\'' | '"' => {}
            _ => break,
        }
        host_and_path = &host_and_path[..host_and_path.len() - last.len_utf8()];
    }
    if !host_and_path.starts_with(char::is_alphanumeric) {
        return "";
    }
    &text[..text.len() - rest.len() + host_and_path.len()]
}

#[cfg(test)]
mod tests {
    use super::TextPart::{Text, Url};
    use super::*;

    #[test]
    fn web_mail_and_relative_addresses_are_safe() {
        for url in [
            "https://example.com/a?b=c:d#e",
            "HTTP://example.com",
            "mailto:paul@example.com",
            "/items/1",
            "page?at=10:30",
            "#top",
        ] {
            assert_eq!(safe_url(url), Some(url));
        }
        assert_eq!(safe_url(" https://a.b\n"), Some("https://a.b"));
    }

    #[test]
    fn all_other_schemes_are_unsafe() {
        for url in [
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            " \u{1}javascript:alert(1)",
            "java\tscript:alert(1)",
            "java\nscript:alert(1)",
            "javascript\u{0}:alert(1)",
            "javascript&colon;:alert(1)",
            "%6aavascript:alert(1)",
            "vbscript:x",
            "data:text/html,<script>alert(1)</script>",
            "file:///etc/passwd",
            "blob:https://example.com/1",
            ":x",
            "",
            "  ",
        ] {
            assert_eq!(safe_url(url), None, "{url:?}");
        }
    }

    #[test]
    fn web_addresses_are_found_in_a_text() {
        assert_eq!(
            split_urls("See https://a.example/x_(y)?z=1, (http://b.example/)."),
            [
                Text("See "),
                Url("https://a.example/x_(y)?z=1"),
                Text(", ("),
                Url("http://b.example/"),
                Text(")."),
            ]
        );
        assert_eq!(split_urls("https://ż.example"), [Url("https://ż.example")]);
    }

    #[test]
    fn texts_without_a_web_address_stay_whole() {
        for text in [
            "http",
            "https://",
            "http://...",
            "https://((",
            "xhttp://a.example",
            "żhttps://a.example",
            "javascript:alert(1)",
        ] {
            assert_eq!(split_urls(text), [Text(text)]);
        }
        assert_eq!(split_urls(""), []);
    }
}
