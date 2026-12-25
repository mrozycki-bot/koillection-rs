use regex::Regex;

/// Sequential item name auto-guesser matching Legacy PHP `App\Service\ItemNameGuesser`.
pub struct ItemNameGuesser;

impl ItemNameGuesser {
    /// Given existing item names in a collection, guesses the next sequential name if all items
    /// follow a consistent `<prefix><digits><optional-suffix>` pattern (at most one numeric group).
    /// Unlike Legacy PHP, the number keeps its leading zeros: `Issue 010` follows `Issue 009`.
    pub fn guess(existing_names: &[String]) -> Option<String> {
        let first = existing_names.first()?;
        let digits_re = Regex::new(r"\d+").ok()?;
        let pattern_parts: Vec<&str> = digits_re.split(first).collect();

        // Must have exactly 2 parts (meaning exactly 1 numeric run in the first item's name)
        if pattern_parts.len() != 2 {
            return None;
        }

        let prefix = pattern_parts[0];
        let suffix = pattern_parts[1];

        // The highest number and how many digits it is written with
        let mut highest: (i64, usize) = (0, 0);
        for name in existing_names {
            let rest = name.strip_prefix(prefix)?;
            let numeric_str = rest.strip_suffix(suffix)?;
            if numeric_str.is_empty() || !numeric_str.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let value = numeric_str.parse::<i64>().ok()?;
            highest = highest.max((value, numeric_str.len()));
        }

        let (value, width) = highest;
        let next = value.checked_add(1)?;
        Some(format!("{prefix}{next:0width$}{suffix}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_next_sequential_name() {
        let names = vec![
            "Frieren #1".to_string(),
            "Frieren #2".to_string(),
            "Frieren #3".to_string(),
        ];
        assert_eq!(
            ItemNameGuesser::guess(&names),
            Some("Frieren #4".to_string())
        );
    }

    #[test]
    fn handles_prefix_and_suffix() {
        let names = vec!["Vol 10 (JP)".to_string(), "Vol 2 (JP)".to_string()];
        assert_eq!(
            ItemNameGuesser::guess(&names),
            Some("Vol 11 (JP)".to_string())
        );
    }

    #[test]
    fn keeps_leading_zeros() {
        for (names, next) in [
            (&["Issue 009"][..], "Issue 010"),
            (&["Issue 099"], "Issue 100"),
            (&["Issue 999"], "Issue 1000"),
            (&["Issue 9"], "Issue 10"),
            (&["Issue 000"], "Issue 001"),
            (&["Issue 08 (JP)", "Issue 09 (JP)"], "Issue 10 (JP)"),
            // The highest number decides
            (&["Issue 001", "Issue 2"], "Issue 3"),
            (&["Issue 1", "Issue 002"], "Issue 003"),
        ] {
            let names: Vec<String> = names.iter().map(ToString::to_string).collect();
            assert_eq!(ItemNameGuesser::guess(&names).as_deref(), Some(next));
        }
    }

    #[test]
    fn returns_none_for_empty_or_non_sequential_names() {
        assert_eq!(ItemNameGuesser::guess(&[]), None);
        assert_eq!(ItemNameGuesser::guess(&["Dune".to_string()]), None);
        assert_eq!(
            ItemNameGuesser::guess(&["Book 1".to_string(), "Other".to_string()]),
            None
        );
        assert_eq!(ItemNameGuesser::guess(&["Vol 1 Ch 2".to_string()]), None);
    }
}
