//! Filtering of entries that are loaded completely.

use koillection_shared::SearchNormalizer;

/// The entries whose name contains `text`, without regard to case and accents like on the server.
pub fn filter_by_name<T: Clone>(entries: &[T], name: impl Fn(&T) -> &str, text: &str) -> Vec<T> {
    let text = SearchNormalizer::normalize(text.trim());
    entries
        .iter()
        .filter(|entry| SearchNormalizer::normalize(name(entry)).contains(&text))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_and_accents_do_not_matter_in_both_directions() {
        let names = ["Éclair", "eclair 2", "100% _wool_", r"a\b"];
        let filter = |text: &str| filter_by_name(&names, |name| name, text);
        assert_eq!(filter("ECL"), ["Éclair", "eclair 2"]);
        assert_eq!(filter(" écl "), ["Éclair", "eclair 2"]);
        assert_eq!(filter("%"), ["100% _wool_"]);
        assert_eq!(filter("_"), ["100% _wool_"]);
        assert_eq!(filter(r"\"), [r"a\b"]);
        assert_eq!(filter("  "), names);
        assert!(filter("zebra").is_empty());
    }
}
