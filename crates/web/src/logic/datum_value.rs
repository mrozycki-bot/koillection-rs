//! Conversion of datum values between the API and the text shown in form inputs.

/// Text to edit for a stored value. A `list` is stored as a JSON array and edited as
/// comma-separated text; a list that is not valid JSON is shown as it is.
pub fn value_to_input(datum_type: &str, value: Option<&str>) -> String {
    let value = value.unwrap_or_default();
    if datum_type == "list" {
        if let Ok(items) = serde_json::from_str::<Vec<String>>(value) {
            return items.join(", ");
        }
    }
    value.to_string()
}

/// Value to store for the edited text. `None` for an empty value, and for media types, whose
/// content is uploaded separately.
pub fn input_to_value(datum_type: &str, input: &str) -> Option<String> {
    if matches!(datum_type, "image" | "sign" | "file" | "video") {
        return None;
    }
    if datum_type == "list" {
        let items: Vec<&str> = input
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if items.is_empty() {
            return None;
        }
        return serde_json::to_string(&items).ok();
    }
    if input.is_empty() {
        None
    } else {
        Some(input.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_is_edited_as_comma_separated_text() {
        assert_eq!(
            value_to_input("list", Some(r#"["Red","Dark blue"]"#)),
            "Red, Dark blue"
        );
        assert_eq!(value_to_input("list", Some("[]")), "");
        assert_eq!(value_to_input("list", None), "");
    }

    #[test]
    fn list_with_invalid_json_is_shown_unchanged() {
        assert_eq!(value_to_input("list", Some("Red; Blue")), "Red; Blue");
    }

    #[test]
    fn only_lists_are_parsed_as_json() {
        assert_eq!(value_to_input("text", Some(r#"["Red"]"#)), r#"["Red"]"#);
        assert_eq!(value_to_input("text", None), "");
    }

    #[test]
    fn list_input_is_trimmed_and_stored_as_json() {
        assert_eq!(
            input_to_value("list", " Red ,, \"Dark\" blue,").as_deref(),
            Some(r#"["Red","\"Dark\" blue"]"#)
        );
        assert_eq!(input_to_value("list", " , "), None);
    }

    #[test]
    fn plain_input_is_stored_unchanged_unless_empty() {
        assert_eq!(input_to_value("text", " a, b ").as_deref(), Some(" a, b "));
        assert_eq!(input_to_value("checkbox", "0").as_deref(), Some("0"));
        assert_eq!(input_to_value("text", ""), None);
    }

    #[test]
    fn media_types_never_send_a_value() {
        for datum_type in ["image", "sign", "file", "video"] {
            assert_eq!(input_to_value(datum_type, "uploads/a.png"), None);
        }
    }
}
