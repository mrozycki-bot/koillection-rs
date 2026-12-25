//! Patterns for the SQL operator `LIKE`, in which the text of a user has no wildcards.

/// Escapes `%`, `_` and `\` with PostgreSQL's default escape character.
fn escape(text: &str) -> String {
    text.replace('\\', r"\\")
        .replace('%', r"\%")
        .replace('_', r"\_")
}

/// Matches texts that contain `text`.
pub fn contains_pattern(text: &str) -> String {
    format!("%{}%", escape(text))
}

/// Matches texts that contain all `words` in this order, with anything between them.
pub fn contains_words_pattern<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let words: Vec<String> = words.map(escape).collect();
    format!("%{}%", words.join("%"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_of_the_user_are_no_wildcards() {
        assert_eq!(contains_pattern("100%"), r"%100\%%");
        assert_eq!(contains_pattern("a_b"), r"%a\_b%");
        assert_eq!(contains_pattern(r"a\b"), r"%a\\b%");
        assert_eq!(contains_pattern(r"\%"), r"%\\\%%");
        assert_eq!(contains_pattern(""), "%%");
        assert_eq!(
            contains_words_pattern(["100%", "a_b"].into_iter()),
            r"%100\%%a\_b%"
        );
    }
}
