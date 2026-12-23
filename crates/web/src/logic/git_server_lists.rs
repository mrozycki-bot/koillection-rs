//! The lists of git servers in the configuration form, with one server on each line.

pub fn lines(servers: &[String]) -> String {
    servers.join("\n")
}

/// Keeps blank lines, so that the text does not change while someone types. The server drops them.
pub fn from_lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        Vec::new()
    } else {
        text.split('\n').map(str::to_string).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_kept_while_typing() {
        for text in ["", "a", "a\n", "a\n\nb ", "\n"] {
            let servers = from_lines(text);
            assert_eq!(lines(&servers), text);
        }
        assert_eq!(from_lines(""), Vec::<String>::new());
        assert_eq!(from_lines("a\nb"), ["a", "b"]);
    }
}
