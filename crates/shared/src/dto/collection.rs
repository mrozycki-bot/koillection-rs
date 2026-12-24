use serde::{Deserialize, Serialize};

use crate::dto::datum::ColumnValueDto;
use crate::dto::deserialize_nullable;
use crate::dto::display_configuration::{DisplayConfigurationDto, DisplayConfigurationPatch};

/// Collection API resource matching Legacy API Platform `collection:read` (`skip_null_values: false`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionDto {
    pub id: String,
    pub title: String,
    pub children_display_configuration: DisplayConfigurationDto,
    pub parent: Option<String>,
    pub owner: String,
    pub items_display_configuration: DisplayConfigurationDto,
    pub color: String,
    pub image: Option<String>,
    pub seen_counter: i32,
    pub items_default_template: Option<String>,
    pub visibility: String,
    pub parent_visibility: Option<String>,
    pub final_visibility: String,
    pub scraped_from_url: Option<String>,
    pub created_at: String,
    pub updated_at: Option<String>,
    /// Only in lists of the web app that show columns, and never in the API of Legacy PHP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_values: Option<Vec<ColumnValueDto>>,
}

/// Request payload for `POST /api/collections`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionCreateRequest {
    pub title: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub visibility: Option<String>,
    #[serde(default)]
    pub items_default_template: Option<String>,
    #[serde(default)]
    pub children_display_configuration: Option<DisplayConfigurationPatch>,
    #[serde(default)]
    pub items_display_configuration: Option<DisplayConfigurationPatch>,
    /// Address that the values were scraped from, `http` or `https`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scraped_from_url: Option<String>,
}

/// Request payload for `PUT /api/collections/{id}` (merge semantics) and `PATCH /api/collections/{id}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionUpdateRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub parent: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub items_default_template: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_image: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub children_display_configuration: Option<DisplayConfigurationPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items_display_configuration: Option<DisplayConfigurationPatch>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub scraped_from_url: Option<Option<String>>,
}

/// Response for `GET /api/collections/{id}/guess-item-name`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuessItemNameResponse {
    pub suggestion: Option<String>,
}

/// Breadcrumb entry for `GET /api/collections/{id}/breadcrumbs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BreadcrumbItem {
    pub id: String,
    pub title: String,
}
