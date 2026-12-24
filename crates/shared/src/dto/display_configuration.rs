use serde::{Deserialize, Serialize};

use crate::dto::deserialize_nullable;

/// Inline DisplayConfiguration embedded on Collection API responses (`skip_null_values: false`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayConfigurationDto {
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
    pub columns: Option<Vec<String>>,
}

impl Default for DisplayConfigurationDto {
    fn default() -> Self {
        Self {
            label: None,
            display_mode: "grid".to_string(),
            sorting_property: None,
            sorting_type: Some("text".to_string()),
            sorting_direction: "ASC".to_string(),
            show_visibility: true,
            show_actions: true,
            show_number_of_children: true,
            show_number_of_items: true,
            show_item_quantities: false,
            columns: Some(Vec::new()),
        }
    }
}

impl DisplayConfigurationDto {
    /// Names of the fields that the list shows as columns. Only a table has columns.
    pub fn shown_columns(&self) -> &[String] {
        match &self.columns {
            Some(columns) if self.display_mode == "list" => columns,
            _ => &[],
        }
    }
}

/// SPA DisplayConfiguration representation including its UUID `id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayConfigurationSpaDto {
    pub id: String,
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
    pub columns: Option<Vec<String>>,
}

/// User's 3 root display configurations (`GET /api/me/display-configurations`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RootDisplayConfigurationsResponse {
    pub collections: Option<DisplayConfigurationSpaDto>,
    pub wishlists: Option<DisplayConfigurationSpaDto>,
    pub albums: Option<DisplayConfigurationSpaDto>,
}

/// Patch payload for inline or standalone `DisplayConfiguration` updates.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayConfigurationPatch {
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub label: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_mode: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub sorting_property: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub sorting_type: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sorting_direction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_visibility: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_actions: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_number_of_children: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_number_of_items: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_item_quantities: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub columns: Option<Option<Vec<String>>>,
}
