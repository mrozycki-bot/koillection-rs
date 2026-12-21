use std::str::FromStr;

use chrono::NaiveDate;
use koillection_shared::{ConstraintViolation, DatumType, SearchNormalizer, Visibility};

/// Pure input representation for validating a `Datum` before persisting.
#[derive(Debug, Clone)]
pub struct DatumValidationInput<'a> {
    pub item_id: Option<&'a str>,
    pub collection_id: Option<&'a str>,
    pub datum_type: &'a str,
    pub label: Option<&'a str>,
    pub value: Option<&'a str>,
    pub currency: Option<&'a str>,
    pub choice_list_id: Option<&'a str>,
    pub visibility: &'a str,
}

fn violation(property_path: &str, message: &str) -> ConstraintViolation {
    ConstraintViolation {
        property_path: property_path.to_string(),
        message: message.to_string(),
        code: None,
    }
}

/// Validates a `Datum` payload across all 18 `DatumType` variants and parent constraints.
/// Returns `Ok(DatumType)` if valid, or `Err(Vec<ConstraintViolation>)` for `422 Unprocessable Entity`.
pub fn validate_datum(
    input: &DatumValidationInput<'_>,
) -> Result<DatumType, Vec<ConstraintViolation>> {
    let mut violations = Vec::new();

    // 1. Exactly ONE of collection or item must be set
    let has_item = input.item_id.is_some_and(|s| !s.trim().is_empty());
    let has_collection = input.collection_id.is_some_and(|s| !s.trim().is_empty());
    if has_item && has_collection {
        violations.push(violation(
            "",
            "error.datum.cant_be_used_by_both_collections_and_items",
        ));
    } else if !has_item && !has_collection {
        violations.push(violation("", "error.datum.must_provide_collection_or_item"));
    }

    // 2. Visibility
    if Visibility::from_str(input.visibility).is_err() {
        violations.push(violation(
            "visibility",
            "The value you selected is not a valid choice.",
        ));
    }

    // 3. Type
    let parsed_type = match DatumType::from_str(input.datum_type) {
        Ok(t) => Some(t),
        Err(_) => {
            violations.push(violation(
                "type",
                "The value you selected is not a valid choice.",
            ));
            None
        }
    };

    // 4. Label (required for all types except blank-line)
    let is_blank_line = parsed_type == Some(DatumType::BlankLine);
    let label_blank = input.label.is_none_or(|l| l.trim().is_empty());
    if !is_blank_line && label_blank {
        violations.push(violation("label", "This value should not be blank."));
    }

    // 5. Currency (optional, must be 3 uppercase ASCII letters when present)
    if let Some(curr) = input.currency.filter(|c| !c.is_empty()) {
        if curr.len() != 3 || !curr.chars().all(|c| c.is_ascii_uppercase()) {
            violations.push(violation("currency", "This value is not a valid currency."));
        }
    }

    // 6. Type-specific value & choiceList validations
    if let Some(dtype) = parsed_type {
        validate_type_specific(dtype, input.value, input.choice_list_id, &mut violations);
    }

    if violations.is_empty() {
        Ok(parsed_type.unwrap_or(DatumType::Text))
    } else {
        Err(violations)
    }
}

fn validate_type_specific(
    dtype: DatumType,
    value: Option<&str>,
    choice_list_id: Option<&str>,
    violations: &mut Vec<ConstraintViolation>,
) {
    if dtype == DatumType::ChoiceList && choice_list_id.is_none_or(|s| s.trim().is_empty()) {
        violations.push(violation("choiceList", "This value should not be null."));
    }

    if dtype.is_media() {
        if value.is_some() {
            violations.push(violation("value", "This value should be null."));
        }
        return;
    }

    let Some(val) = value else {
        return;
    };

    if val.is_empty() {
        return;
    }

    match dtype {
        DatumType::Rating => {
            let valid = matches!(
                val,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "10"
            );
            if !valid {
                violations.push(violation("value", "error.datum.value.rating"));
            }
        }
        DatumType::Checkbox => {
            if val != "0" && val != "1" {
                violations.push(violation("value", "error.datum.value.checkbox"));
            }
        }
        DatumType::Price => {
            if !is_valid_non_negative_decimal(val) {
                violations.push(violation("value", "error.datum.value.price"));
            }
        }
        DatumType::Number => {
            if !is_valid_signed_decimal(val) {
                violations.push(violation("value", "error.datum.value.number"));
            }
        }
        DatumType::Country => {
            if !is_valid_country_alpha2(val) {
                violations.push(violation("value", "error.datum.value.country"));
            }
        }
        DatumType::Date => {
            if NaiveDate::parse_from_str(val, "%Y-%m-%d").is_err() {
                violations.push(violation("value", "error.datum.value.date"));
            }
        }
        DatumType::Link => {
            if !is_valid_http_url(val) {
                violations.push(violation("value", "This value is not a valid URL."));
            }
        }
        DatumType::List | DatumType::ChoiceList => {
            if serde_json::from_str::<serde_json::Value>(val).is_err() {
                violations.push(violation("value", "This value should be valid JSON."));
            }
        }
        DatumType::Text
        | DatumType::Textarea
        | DatumType::Markdown
        | DatumType::Section
        | DatumType::BlankLine
        | DatumType::Image
        | DatumType::Sign
        | DatumType::File
        | DatumType::Video => {}
    }
}

/// Computes `normalized_value` for a datum matching Legacy PHP `Datum::refreshNormalizedValue()`.
pub fn compute_normalized_value(dtype: DatumType, value: Option<&str>) -> Option<String> {
    let val = value?;
    match dtype {
        DatumType::List | DatumType::ChoiceList => Some(SearchNormalizer::normalize_list(val)),
        _ => Some(SearchNormalizer::normalize(val)),
    }
}

/// Matches `^(?:\d+|\d*\.\d+)$` (non-negative decimal, Legacy PHP `price` validation).
pub fn is_valid_non_negative_decimal(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    if let Some((int_part, frac_part)) = s.split_once('.') {
        !frac_part.is_empty()
            && int_part.chars().all(|c| c.is_ascii_digit())
            && frac_part.chars().all(|c| c.is_ascii_digit())
    } else {
        s.chars().all(|c| c.is_ascii_digit())
    }
}

/// Matches `^-?(?:\d+|\d*\.\d+)$` (signed decimal, Legacy PHP `number` validation).
pub fn is_valid_signed_decimal(s: &str) -> bool {
    let unsigned = s.strip_prefix('-').unwrap_or(s);
    is_valid_non_negative_decimal(unsigned)
}

/// Validates a 2-letter uppercase ISO 3166-1 alpha-2 country code.
pub fn is_valid_country_alpha2(s: &str) -> bool {
    s.len() == 2 && s.chars().all(|c| c.is_ascii_uppercase())
}

/// Validates an HTTP(S) URL with a non-empty host containing a TLD dot (matching Symfony `Url(requireTld: true)`).
pub fn is_valid_http_url(s: &str) -> bool {
    let rest = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"));
    let Some(rest) = rest else {
        return false;
    };
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host_port.split(':').next().unwrap_or("");
    if host.is_empty() || host.contains(char::is_whitespace) {
        return false;
    }
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() >= 2
        && parts.iter().all(|p| !p.is_empty())
        && parts
            .last()
            .is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_input<'a>(datum_type: &'a str, value: Option<&'a str>) -> DatumValidationInput<'a> {
        DatumValidationInput {
            item_id: Some("item-1"),
            collection_id: None,
            datum_type,
            label: Some("Field"),
            value,
            currency: None,
            choice_list_id: if datum_type == "choice-list" {
                Some("cl-1")
            } else {
                None
            },
            visibility: "public",
        }
    }

    #[test]
    fn enforces_exclusive_parent_constraint() {
        let mut both = base_input("text", Some("abc"));
        both.collection_id = Some("col-1");
        let err = validate_datum(&both).unwrap_err();
        assert_eq!(
            err[0].message,
            "error.datum.cant_be_used_by_both_collections_and_items"
        );

        let mut neither = base_input("text", Some("abc"));
        neither.item_id = None;
        let err = validate_datum(&neither).unwrap_err();
        assert_eq!(
            err[0].message,
            "error.datum.must_provide_collection_or_item"
        );
    }

    #[test]
    fn validates_all_18_datum_types_positive_and_negative() {
        // 1-3: text, textarea, markdown
        assert!(validate_datum(&base_input("text", Some("Hello"))).is_ok());
        assert!(validate_datum(&base_input("textarea", Some("Line 1\nLine 2"))).is_ok());
        assert!(validate_datum(&base_input("markdown", Some("**Bold**"))).is_ok());

        // 4: country
        assert!(validate_datum(&base_input("country", Some("FR"))).is_ok());
        assert!(validate_datum(&base_input("country", Some("US"))).is_ok());
        assert!(validate_datum(&base_input("country", Some("France"))).is_err());
        assert!(validate_datum(&base_input("country", Some("fr"))).is_err());

        // 5: date
        assert!(validate_datum(&base_input("date", Some("2026-05-15"))).is_ok());
        assert!(validate_datum(&base_input("date", Some("2026-13-45"))).is_err());
        assert!(validate_datum(&base_input("date", Some("not-a-date"))).is_err());

        // 6: rating (1..=10)
        for r in ["1", "5", "10"] {
            assert!(validate_datum(&base_input("rating", Some(r))).is_ok());
        }
        for bad in ["0", "11", "99", "abc", "-1", "5.5"] {
            assert!(validate_datum(&base_input("rating", Some(bad))).is_err());
        }

        // 7: number (signed decimal)
        for n in ["42", "-42", "3.14", "-0.5", ".25"] {
            assert!(validate_datum(&base_input("number", Some(n))).is_ok());
        }
        for bad in ["abc", "12.", "1.2.3", "--5"] {
            assert!(validate_datum(&base_input("number", Some(bad))).is_err());
        }

        // 8: price (non-negative decimal + optional ISO currency)
        let mut price_ok = base_input("price", Some("19.99"));
        price_ok.currency = Some("EUR");
        assert!(validate_datum(&price_ok).is_ok());
        assert!(validate_datum(&base_input("price", Some("0"))).is_ok());
        assert!(validate_datum(&base_input("price", Some("-5.00"))).is_err());
        let mut bad_curr = base_input("price", Some("10"));
        bad_curr.currency = Some("euro");
        assert!(validate_datum(&bad_curr).is_err());

        // 9: link
        assert!(validate_datum(&base_input("link", Some("https://example.com/book"))).is_ok());
        assert!(validate_datum(&base_input("link", Some("http://sub.domain.org"))).is_ok());
        assert!(validate_datum(&base_input("link", Some("not-a-url"))).is_err());
        assert!(validate_datum(&base_input("link", Some("https://localhost"))).is_err());

        // 10: list (JSON)
        assert!(validate_datum(&base_input("list", Some(r#"["a","b"]"#))).is_ok());
        assert!(validate_datum(&base_input("list", Some("not json"))).is_err());

        // 11: choice-list (requires choice_list_id + JSON value)
        assert!(validate_datum(&base_input("choice-list", Some(r#"["Mint"]"#))).is_ok());
        let mut missing_cl = base_input("choice-list", Some(r#"["Mint"]"#));
        missing_cl.choice_list_id = None;
        assert!(validate_datum(&missing_cl).is_err());
        assert!(validate_datum(&base_input("choice-list", Some("{bad"))).is_err());

        // 12: checkbox ('0' or '1')
        assert!(validate_datum(&base_input("checkbox", Some("0"))).is_ok());
        assert!(validate_datum(&base_input("checkbox", Some("1"))).is_ok());
        assert!(validate_datum(&base_input("checkbox", Some("true"))).is_err());

        // 13-16: media types (image, sign, file, video) require value = None
        for media in ["image", "sign", "file", "video"] {
            assert!(validate_datum(&base_input(media, None)).is_ok());
            assert!(validate_datum(&base_input(media, Some("disallowed"))).is_err());
        }

        // 17-18: section & blank-line
        assert!(validate_datum(&base_input("section", None)).is_ok());
        let mut blank = base_input("blank-line", None);
        blank.label = None;
        assert!(validate_datum(&blank).is_ok());

        // Invalid type & blank label
        assert!(validate_datum(&base_input("unknown-type", None)).is_err());
        let mut no_label = base_input("text", Some("hi"));
        no_label.label = Some("   ");
        assert!(validate_datum(&no_label).is_err());
    }

    #[test]
    fn normalizes_list_and_scalar_values() {
        assert_eq!(
            compute_normalized_value(DatumType::Text, Some("Édition Spéciale")),
            Some("edition speciale".to_string())
        );
        assert_eq!(
            compute_normalized_value(DatumType::List, Some(r#"["Édition","Spéciale"]"#)),
            Some(r#"["edition","speciale"]"#.to_string())
        );
        assert_eq!(compute_normalized_value(DatumType::Image, None), None);
    }
}
