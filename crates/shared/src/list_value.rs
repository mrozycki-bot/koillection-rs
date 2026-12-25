//! Values of `list` and `choice-list` data: a JSON array of texts, stored as a string.

/// Entries of a stored list. `None` for JSON that cannot be edited as a list of texts without
/// changing it, such as an array of numbers or an object.
///
/// A text that is not JSON, or only a single JSON number or word, is one entry.
pub fn list_entries(value: &str) -> Option<Vec<String>> {
    if value.is_empty() {
        return Some(Vec::new());
    }
    if let Ok(entries) = serde_json::from_str::<Vec<String>>(value) {
        return Some(entries);
    }
    match serde_json::from_str::<serde_json::Value>(value) {
        Ok(json) if json.is_array() || json.is_object() => None,
        _ => Some(vec![value.to_string()]),
    }
}

/// The stored form of the entries.
pub fn entries_to_value<S: AsRef<str>>(entries: &[S]) -> String {
    serde_json::Value::from_iter(entries.iter().map(AsRef::as_ref)).to_string()
}

/// The value to store for an edited list, `None` if it has no entries. Blank entries are dropped.
///
/// If the entries are still those of `saved`, this is `saved` itself, byte for byte.
pub fn list_value_to_save(saved: Option<&str>, edited: &str) -> Option<String> {
    let Some(entries) = filled_entries(edited) else {
        return Some(edited.to_string());
    };
    if let Some(saved) = saved.filter(|s| filled_entries(s).as_ref() == Some(&entries)) {
        return Some(saved.to_string());
    }
    (!entries.is_empty()).then(|| entries_to_value(&entries))
}

/// The value to store for a list written as plain text, such as a CSV cell. `None` if it has no
/// entries.
///
/// The text is a JSON array, whose entries can contain commas, or the entries separated by commas.
/// Spaces around separated entries are removed. Blank entries are dropped in both forms.
pub fn list_value_from_text(text: &str) -> Option<String> {
    if serde_json::from_str::<Vec<serde_json::Value>>(text).is_ok() {
        return list_value_to_save(None, text);
    }
    let entries: Vec<&str> = text.split(',').map(str::trim).collect();
    list_value_to_save(None, &entries_to_value(&entries))
}

fn filled_entries(value: &str) -> Option<Vec<String>> {
    let mut entries = list_entries(value)?;
    entries.retain(|entry| !entry.trim().is_empty());
    Some(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untouched_lists_stay_identical() {
        for value in [
            "",
            "[]",
            r#"["A, B","C"]"#,
            "[ \"x\" ,  \" y \", \"x\" ]",
            r#"["", "caf\u00e9"]"#,
            "[1, 2.50, 1e3]",
            r#"["a", 1, null]"#,
            r#"{"b": 1, "a": 2, "b": 3}"#,
            "42",
            r#""Red""#,
            "Red; Blue",
            r#"["unfinished"#,
        ] {
            assert_eq!(
                list_value_to_save(Some(value), value).as_deref(),
                Some(value)
            );
        }
    }

    #[test]
    fn entries_are_read_without_splitting_or_trimming() {
        assert_eq!(
            list_entries(r#"["A, B"," C ","C"]"#).unwrap(),
            ["A, B", " C ", "C"]
        );
        assert!(list_entries("").unwrap().is_empty());
    }

    #[test]
    fn text_that_is_not_a_json_list_is_one_entry() {
        for value in ["Red; Blue", r#"["unfinished"#, "2001", "true"] {
            assert_eq!(list_entries(value).unwrap(), [value]);
        }
    }

    #[test]
    fn json_with_other_contents_cannot_be_edited() {
        for value in ["[1,2]", r#"["a",null]"#, r#"{"a":"b"}"#, r#"[["a"]]"#] {
            assert_eq!(list_entries(value), None, "{value}");
        }
    }

    #[test]
    fn changed_lists_are_stored_as_json_without_blank_entries() {
        let edited = entries_to_value(&["A, B", "", " ", "\"D\" é"]);
        assert_eq!(
            list_value_to_save(Some(r#"["A, B"]"#), &edited).as_deref(),
            Some(r#"["A, B","\"D\" é"]"#)
        );
        assert_eq!(list_value_to_save(Some(r#"["A"]"#), "[]"), None);
        assert_eq!(list_value_to_save(None, r#"[""]"#), None);
    }

    #[test]
    fn plain_text_becomes_a_list() {
        for (text, value) in [
            ("Ann, Bob ,,Ann", Some(r#"["Ann","Bob","Ann"]"#)),
            ("1965", Some(r#"["1965"]"#)),
            (
                r#"["Herbert, F."," Ann ",""]"#,
                Some(r#"["Herbert, F."," Ann "]"#),
            ),
            ("[1, 2.50]", Some("[1, 2.50]")),
            (r#"["A", "B"#, Some(r#"["[\"A\"","\"B"]"#)),
            (r#"{"a":1}"#, Some(r#"["{\"a\":1}"]"#)),
            ("", None),
            (" , ", None),
            ("[]", None),
            (r#"[" "]"#, None),
        ] {
            assert_eq!(list_value_from_text(text).as_deref(), value, "{text}");
        }
    }

    #[test]
    fn a_blank_entry_or_an_undone_edit_is_no_change() {
        let saved = r#"[ "A" ]"#;
        for edited in [r#"["A"]"#, r#"["A",""]"#] {
            assert_eq!(
                list_value_to_save(Some(saved), edited).as_deref(),
                Some(saved)
            );
        }
    }
}
