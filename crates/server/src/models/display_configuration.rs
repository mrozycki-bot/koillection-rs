use chrono::NaiveDateTime;
use koillection_shared::{
    DisplayConfigurationDto, DisplayConfigurationPatch, DisplayConfigurationSpaDto, DisplayMode,
    SortingDirection,
};
use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct DisplayConfigurationRow {
    pub id: String,
    pub owner_id: Option<String>,
    pub label: Option<String>,
    pub display_mode: String,
    pub sorting_property: Option<String>,
    pub sorting_type: Option<String>,
    pub sorting_direction: String,
    pub show_visibility: bool,
    pub show_actions: bool,
    pub show_number_of_children: bool,
    pub show_number_of_items: bool,
    pub show_item_quantities: bool,
    /// The stored JSON, which may have any form. See [`Self::sanitized_columns`].
    pub columns: Option<String>,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
}

impl DisplayConfigurationRow {
    pub fn sanitized_columns(&self) -> Option<Vec<String>> {
        parse_columns(self.columns.as_deref()?)
    }

    pub fn to_dto(&self) -> DisplayConfigurationDto {
        DisplayConfigurationDto {
            label: self.label.clone(),
            display_mode: self.display_mode.clone(),
            sorting_property: self.sorting_property.clone(),
            sorting_type: self.sorting_type.clone(),
            sorting_direction: self.sorting_direction.clone(),
            show_visibility: self.show_visibility,
            show_actions: self.show_actions,
            show_number_of_children: self.show_number_of_children,
            show_number_of_items: self.show_number_of_items,
            show_item_quantities: self.show_item_quantities,
            columns: self.sanitized_columns(),
        }
    }

    pub fn to_spa_dto(&self) -> DisplayConfigurationSpaDto {
        DisplayConfigurationSpaDto {
            id: self.id.trim().to_string(),
            label: self.label.clone(),
            display_mode: self.display_mode.clone(),
            sorting_property: self.sorting_property.clone(),
            sorting_type: self.sorting_type.clone(),
            sorting_direction: self.sorting_direction.clone(),
            show_visibility: self.show_visibility,
            show_actions: self.show_actions,
            show_number_of_children: self.show_number_of_children,
            show_number_of_items: self.show_number_of_items,
            show_item_quantities: self.show_item_quantities,
            columns: self.sanitized_columns(),
        }
    }
}

/// The names in a stored value. PHP writes a list or `null`. Before June 2026 it also stored objects
/// such as `{"3": "Author", "0": "Pages"}`, in the chosen order, and other values between the names.
fn parse_columns(json: &str) -> Option<Vec<String>> {
    struct Name(Option<String>);

    impl<'de> Deserialize<'de> for Name {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let value = serde_json::Value::deserialize(deserializer)?;
            Ok(Self(value.as_str().map(ToString::to_string)))
        }
    }

    struct Names;

    // `serde_json::Value` would sort the keys of an object
    impl<'de> Visitor<'de> for Names {
        type Value = Vec<String>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a list or an object")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Self::Value, A::Error> {
            let mut names = Vec::new();
            while let Some(Name(name)) = list.next_element()? {
                names.extend(name);
            }
            Ok(names)
        }

        fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<Self::Value, A::Error> {
            let mut names = Vec::new();
            while let Some((_, Name(name))) = object.next_entry::<IgnoredAny, _>()? {
                names.extend(name);
            }
            Ok(names)
        }
    }

    let names = serde_json::Deserializer::from_str(json).deserialize_any(Names);
    sanitize_columns(names.ok())
}

pub fn sanitize_columns(columns: Option<Vec<String>>) -> Option<Vec<String>> {
    columns.map(|list| list.into_iter().filter(|c| !c.is_empty()).collect())
}

pub fn validate_display_configuration_patch(
    patch: &DisplayConfigurationPatch,
) -> Result<(), String> {
    if let Some(ref mode) = patch.display_mode {
        DisplayMode::from_str(mode)?;
    }
    if let Some(ref dir) = patch.sorting_direction {
        SortingDirection::from_str(dir)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_stored_form_of_columns_is_read() {
        for (json, names) in [
            (r#"["Pages","Author"]"#, Some(vec!["Pages", "Author"])),
            ("[]", Some(vec![])),
            ("null", None),
            (
                r#"{"10":"Pages","2":"Author","0":"caf\u00e9"}"#,
                Some(vec!["Pages", "Author", "café"]),
            ),
            (
                r#"["Pages",null,"",7,["Room"],{"a":"b"},"Author"]"#,
                Some(vec!["Pages", "Author"]),
            ),
            (r#""Pages""#, None),
            ("7", None),
            (r#"["\ud800"]"#, None),
            ("", None),
        ] {
            let names = names.map(|n| n.into_iter().map(String::from).collect::<Vec<_>>());
            assert_eq!(parse_columns(json), names, "{json}");
        }
    }
}
