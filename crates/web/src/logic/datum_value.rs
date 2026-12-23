//! Conversion of datum values between the API, the form and scrapers. A form keeps values in the
//! form in which they are stored, so an untouched value cannot change.

use koillection_shared::{entries_to_value, list_entries, list_value_to_save};

/// Types whose content is uploaded separately.
fn is_media(datum_type: &str) -> bool {
    matches!(datum_type, "image" | "sign" | "file" | "video")
}

/// Value to store for the edited one. `None` for an empty value and for media types.
pub fn value_to_save(datum_type: &str, saved: Option<&str>, edited: &str) -> Option<String> {
    match datum_type {
        _ if is_media(datum_type) => None,
        "list" => list_value_to_save(saved, edited),
        _ => (!edited.is_empty()).then(|| edited.to_string()),
    }
}

/// Value of a scraped field for a form field that may have another type. `None` if the scraped
/// value is empty or the form field takes no text.
pub fn scraped_value(scraped_type: &str, field_type: &str, value: Option<&str>) -> Option<String> {
    let value = value.filter(|v| !v.trim().is_empty())?;
    if is_media(field_type) || matches!(field_type, "section" | "blank-line") {
        return None;
    }
    let is_list = |datum_type| matches!(datum_type, "list" | "choice-list");
    match (is_list(scraped_type), is_list(field_type)) {
        (true, _) => {
            let entries: Vec<String> = list_entries(value)
                .unwrap_or_else(|| vec![value.to_string()])
                .into_iter()
                .filter(|entry| !entry.trim().is_empty())
                .collect();
            if entries.is_empty() {
                None
            } else if is_list(field_type) {
                Some(entries_to_value(&entries))
            } else {
                Some(entries.join(", "))
            }
        }
        (false, true) => Some(entries_to_value(&[value])),
        (false, false) => Some(value.to_string()),
    }
}

/// A value offered by a `choice-list` field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceOption {
    pub label: String,
    pub selected: bool,
    /// False for a value that is only stored in the field, not in the choice list.
    pub in_list: bool,
}

/// All choices, followed by the values of the field that are not among them. `None` if the value
/// cannot be edited as a list.
pub fn choice_options(
    choices: &[String],
    saved: Option<&str>,
    value: &str,
) -> Option<Vec<ChoiceOption>> {
    let selected = list_entries(value)?;
    let saved = saved.and_then(list_entries).unwrap_or_default();
    let mut options: Vec<ChoiceOption> = Vec::new();
    for (label, in_list) in choices
        .iter()
        .map(|choice| (choice, true))
        .chain(saved.iter().chain(&selected).map(|value| (value, false)))
    {
        if !options.iter().any(|option| option.label == *label) {
            options.push(ChoiceOption {
                label: label.clone(),
                selected: selected.contains(label),
                in_list,
            });
        }
    }
    Some(options)
}

/// The value after selecting or deselecting one choice. All other entries stay as they are.
pub fn toggle_choice(value: &str, choice: &str, selected: bool) -> String {
    let Some(mut entries) = list_entries(value) else {
        return value.to_string();
    };
    if !selected {
        entries.retain(|entry| entry != choice);
    } else if !entries.iter().any(|entry| entry == choice) {
        entries.push(choice.to_string());
    }
    entries_to_value(&entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lists_are_parsed_as_json() {
        assert_eq!(
            value_to_save("text", None, r#"["", "Red"]"#).as_deref(),
            Some(r#"["", "Red"]"#)
        );
        assert_eq!(
            value_to_save("list", None, r#"["", "A, B"]"#).as_deref(),
            Some(r#"["A, B"]"#)
        );
    }

    #[test]
    fn plain_input_is_stored_unchanged_unless_empty() {
        assert_eq!(
            value_to_save("text", None, " a, b ").as_deref(),
            Some(" a, b ")
        );
        assert_eq!(value_to_save("checkbox", None, "0").as_deref(), Some("0"));
        assert_eq!(value_to_save("text", Some("a"), ""), None);
    }

    #[test]
    fn media_types_never_send_a_value() {
        for datum_type in ["image", "sign", "file", "video"] {
            assert_eq!(value_to_save(datum_type, None, "uploads/a.png"), None);
        }
    }

    #[test]
    fn scraped_lists_keep_their_commas() {
        let scraped = Some(r#"["Herbert, F.",""]"#);
        assert_eq!(
            scraped_value("list", "list", scraped).as_deref(),
            Some(r#"["Herbert, F."]"#)
        );
        assert_eq!(
            scraped_value("list", "text", Some(r#"["A","B"]"#)).as_deref(),
            Some("A, B")
        );
        assert_eq!(
            scraped_value("text", "list", Some("Herbert, F.")).as_deref(),
            Some(r#"["Herbert, F."]"#)
        );
    }

    #[test]
    fn empty_scraped_values_are_ignored() {
        for (datum_type, value) in [
            ("text", None),
            ("text", Some("  ")),
            ("list", Some("[]")),
            ("list", Some(r#"[" "]"#)),
        ] {
            assert_eq!(scraped_value(datum_type, datum_type, value), None);
        }
        assert_eq!(scraped_value("text", "image", Some("a.png")), None);
        assert_eq!(scraped_value("text", "section", Some("a")), None);
    }

    fn choices() -> Vec<String> {
        vec!["Mint".to_string(), "Good".to_string()]
    }

    #[test]
    fn values_missing_from_the_choice_list_are_offered() {
        let options = |saved, value| -> Vec<(String, bool, bool)> {
            choice_options(&choices(), saved, value)
                .unwrap()
                .into_iter()
                .map(|o| (o.label, o.selected, o.in_list))
                .collect()
        };
        let saved = r#"["Mint","Poor"]"#;
        assert_eq!(
            options(Some(saved), saved),
            [
                ("Mint".to_string(), true, true),
                ("Good".to_string(), false, true),
                ("Poor".to_string(), true, false),
            ]
        );
        // It stays available after it was deselected, so that this can be undone
        assert_eq!(
            options(Some(saved), "[]")[2],
            ("Poor".to_string(), false, false)
        );
        assert_eq!(options(None, "Worn")[2].0, "Worn");
    }

    #[test]
    fn toggling_a_choice_keeps_the_other_entries() {
        assert_eq!(
            toggle_choice(r#"["Poor"]"#, "Good", true),
            r#"["Poor","Good"]"#
        );
        assert_eq!(
            toggle_choice(r#"["Poor","Good"]"#, "Good", false),
            r#"["Poor"]"#
        );
        assert_eq!(toggle_choice("Worn", "Good", true), r#"["Worn","Good"]"#);
    }

    #[test]
    fn values_that_are_no_list_are_never_replaced() {
        let value = r#"{"a": 1}"#;
        assert_eq!(choice_options(&choices(), Some(value), value), None);
        assert_eq!(toggle_choice(value, "Good", true), value);
    }
}
