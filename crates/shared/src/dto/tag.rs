use serde::{Deserialize, Serialize};

use crate::dto::deserialize_nullable;

/// TagCategory API resource matching Legacy API Platform `tagCategory:read` (`skip_null_values: false`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagCategoryDto {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub color: String,
    pub owner: String,
    pub created_at: String,
    pub updated_at: Option<String>,
}

/// Request payload for `POST /api/tag_categories`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagCategoryCreateRequest {
    pub label: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
}

/// Request payload for `PUT /api/tag_categories/{id}` and `PATCH /api/tag_categories/{id}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagCategoryUpdateRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub description: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// Tag API resource matching Legacy API Platform `tag:read` (`skip_null_values: false`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagDto {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub owner: String,
    pub category: Option<String>,
    pub seen_counter: i32,
    pub visibility: String,
    pub created_at: String,
    pub updated_at: Option<String>,
}

/// Category as shown next to a tag in [`TagUsageDto`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagUsageCategoryDto {
    pub id: String,
    pub label: String,
    pub color: String,
}

/// A tag with the number of items that have it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagUsageDto {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub category: Option<TagUsageCategoryDto>,
    pub item_count: u64,
}

/// One page of `GET /api/tags/usage`, used only by the web app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagUsagePageDto {
    pub tags: Vec<TagUsageDto>,
    /// Number of matching tags on all pages.
    pub total: u64,
    /// Number of all items of the user, with or without tags.
    pub total_items: u64,
}

/// Request payload for `POST /api/tags`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagCreateRequest {
    pub label: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub visibility: Option<String>,
}

/// Request payload for `PUT /api/tags/{id}` and `PATCH /api/tags/{id}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagUpdateRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub description: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub category: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_image: Option<bool>,
}

/// Autocomplete suggestion item for `GET /api/tags/autocomplete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagAutocompleteItem {
    pub id: String,
    pub label: String,
    pub category_color: Option<String>,
}

/// Autocomplete suggestion item for `GET /api/items/autocomplete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemAutocompleteItem {
    pub id: String,
    pub name: String,
    pub collection_id: String,
}

/// Request payload for `POST /api/collections/{id}/batch-tagging`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchTaggingRequest {
    pub tags: Vec<String>,
    #[serde(default)]
    pub recursive: bool,
}

/// Response payload for `POST /api/collections/{id}/batch-tagging`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchTaggingResponse {
    pub items_tagged: usize,
    pub tags_applied: Vec<TagDto>,
}

/// Response payload for `GET /api/tags/unused`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnusedTagsDto {
    pub count: i64,
}

/// Response payload for `DELETE /api/tags/unused`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteUnusedTagsResponse {
    pub deleted: usize,
}
