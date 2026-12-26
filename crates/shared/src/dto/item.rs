use serde::{Deserialize, Serialize};

use crate::dto::datum::ColumnValueDto;
use crate::dto::deserialize_nullable;

/// Item API resource matching Legacy API Platform `item:read` (`skip_null_values: false`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemDto {
    pub id: String,
    pub name: String,
    pub quantity: i32,
    pub description: Option<String>,
    pub collection: String,
    pub owner: String,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub image_large_thumbnail: Option<String>,
    pub seen_counter: i32,
    pub visibility: String,
    pub parent_visibility: Option<String>,
    pub final_visibility: String,
    pub scraped_from_url: Option<String>,
    pub created_at: String,
    pub updated_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related_items: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_related_items: Option<Vec<ItemDto>>,
    /// Only in lists of the web app that show columns, and never in the API of Legacy PHP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_values: Option<Vec<ColumnValueDto>>,
    /// Whether the item is lent right now. Only in lists that ask for it, never on shared pages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lent: Option<bool>,
}

/// The items before and after an item in a list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemNeighboursDto {
    pub previous: Option<ItemLinkDto>,
    pub next: Option<ItemLinkDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemLinkDto {
    pub id: String,
    pub name: String,
}

/// Request payload for `POST /api/items`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemCreateRequest {
    pub name: String,
    #[serde(default)]
    pub quantity: Option<i32>,
    #[serde(default)]
    pub description: Option<String>,
    pub collection: String,
    #[serde(default)]
    pub visibility: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub related_items: Option<Vec<String>>,
    /// Address that the values were scraped from, `http` or `https`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scraped_from_url: Option<String>,
}

/// Request payload for `PUT /api/items/{id}` (merge semantics) and `PATCH /api/items/{id}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemUpdateRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantity: Option<i32>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub description: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_image: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related_items: Option<Vec<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub scraped_from_url: Option<Option<String>>,
}
