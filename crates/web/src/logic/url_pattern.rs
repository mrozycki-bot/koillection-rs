//! Matching of scraper URL patterns against a URL typed by the user.

/// Case-insensitive match. `*` stands for any text; a pattern without `*` matches as a substring.
/// A blank pattern matches nothing.
pub fn url_matches_pattern(url: &str, pattern: &str) -> bool {
    let pat = pattern.trim();
    if pat.is_empty() {
        return false;
    }
    let url_lower = url.to_ascii_lowercase();
    let pat_lower = pat.to_ascii_lowercase();
    if !pat_lower.contains('*') {
        return url_lower.contains(&pat_lower);
    }
    let parts: Vec<&str> = pat_lower.split('*').filter(|p| !p.is_empty()).collect();
    let mut remainder = url_lower.as_str();
    for part in parts {
        if let Some(idx) = remainder.find(part) {
            remainder = &remainder[idx + part.len()..];
        } else {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_pattern_matches_nothing() {
        assert!(!url_matches_pattern("https://example.com", ""));
        assert!(!url_matches_pattern("https://example.com", "  "));
    }

    #[test]
    fn pattern_without_wildcard_is_a_case_insensitive_substring() {
        assert!(url_matches_pattern(
            "https://www.Example.com/book/1",
            " example.COM/book "
        ));
        assert!(!url_matches_pattern("https://example.org", "example.com"));
    }

    #[test]
    fn wildcard_parts_must_appear_in_order() {
        let pattern = "https://*.example.com/*/details";
        assert!(url_matches_pattern(
            "https://shop.example.com/books/42/details",
            pattern
        ));
        assert!(!url_matches_pattern(
            "https://shop.example.com/details",
            pattern
        ));
        assert!(!url_matches_pattern("b-then-a", "a*b"));
    }

    #[test]
    fn wildcard_parts_do_not_share_characters() {
        assert!(!url_matches_pattern("aba", "ab*ba"));
        assert!(url_matches_pattern("abba", "ab*ba"));
    }
}
