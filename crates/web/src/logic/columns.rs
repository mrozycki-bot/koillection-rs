//! Choosing the columns of a table. The order of the chosen names is the order of the columns.

/// All names that can be chosen: first the chosen ones in their order, then the others. A chosen
/// name stays, even if no entry has such a field anymore.
pub fn selectable_columns(chosen: &[String], available: &[String]) -> Vec<String> {
    let mut names = chosen.to_vec();
    names.extend(available.iter().filter(|a| !chosen.contains(a)).cloned());
    names
}

/// Adds the column at the end or removes it.
pub fn toggle_column(chosen: &[String], name: &str) -> Vec<String> {
    let mut changed: Vec<String> = chosen.iter().filter(|c| *c != name).cloned().collect();
    if changed.len() == chosen.len() {
        changed.push(name.to_string());
    }
    changed
}

/// Moves a column by one place, unless it is already the first or the last one.
pub fn move_column(chosen: &[String], name: &str, up: bool) -> Vec<String> {
    let mut changed = chosen.to_vec();
    if let Some(from) = changed.iter().position(|c| c == name) {
        let to = if up {
            from.saturating_sub(1)
        } else {
            (from + 1).min(changed.len() - 1)
        };
        changed.swap(from, to);
    }
    changed
}

/// The names without repetitions, which would give a table the same column twice.
pub fn unique_columns(names: &[String]) -> Vec<String> {
    let mut unique: Vec<String> = Vec::new();
    for name in names {
        if !unique.contains(name) {
            unique.push(name.clone());
        }
    }
    unique
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str) -> Vec<String> {
        text.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn chosen_columns_come_first_and_stay_without_a_field() {
        assert_eq!(
            selectable_columns(&names("Pages Gone"), &names("Author Pages pages")),
            names("Pages Gone Author pages")
        );
    }

    #[test]
    fn toggling_adds_at_the_end_and_removes() {
        assert_eq!(toggle_column(&names("a b"), "c"), names("a b c"));
        assert_eq!(toggle_column(&names("a b"), "a"), names("b"));
        assert_eq!(toggle_column(&names("a b"), "A"), names("a b A"));
    }

    #[test]
    fn moving_stops_at_the_ends() {
        assert_eq!(move_column(&names("a b c"), "b", true), names("b a c"));
        assert_eq!(move_column(&names("a b c"), "b", false), names("a c b"));
        assert_eq!(move_column(&names("a b c"), "a", true), names("a b c"));
        assert_eq!(move_column(&names("a b c"), "c", false), names("a b c"));
        assert_eq!(move_column(&names("a"), "x", true), names("a"));
        assert!(move_column(&[], "x", false).is_empty());
    }

    #[test]
    fn repeated_columns_are_shown_once() {
        assert_eq!(unique_columns(&names("a b a A")), names("a b A"));
    }
}
