use serde::{Deserialize, Serialize};

use crate::dto::deserialize_nullable;

/// Public API representation of a `Datum` resource (`datum:read` group, `skip_null_values: false`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatumDto {
    pub id: String,
    pub item: Option<String>,
    pub collection: Option<String>,
    #[serde(rename = "type")]
    pub datum_type: String,
    pub label: Option<String>,
    pub value: Option<String>,
    pub position: Option<i32>,
    pub currency: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub image_large_thumbnail: Option<String>,
    pub file: Option<String>,
    pub video: Option<String>,
    pub original_filename: Option<String>,
    pub choice_list: Option<String>,
    pub owner: String,
    pub visibility: String,
    pub parent_visibility: Option<String>,
    pub final_visibility: String,
    pub created_at: String,
    pub updated_at: Option<String>,
}

/// Value of a field that a list shows as a column. Lists of the web app contain it, see
/// `columnValues` of items and collections.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnValueDto {
    pub label: String,
    #[serde(rename = "type")]
    pub datum_type: String,
    pub value: Option<String>,
    pub currency: Option<String>,
    pub file: Option<String>,
    pub original_filename: Option<String>,
}

/// Request payload for `POST /api/data`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatumCreateRequest {
    pub item: Option<String>,
    pub collection: Option<String>,
    #[serde(rename = "type")]
    pub datum_type: String,
    pub label: Option<String>,
    pub value: Option<String>,
    pub position: Option<i32>,
    pub currency: Option<String>,
    pub choice_list: Option<String>,
    pub visibility: Option<String>,
}

/// Request payload for `PUT /api/data/{id}` and `PATCH /api/data/{id}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatumUpdateRequest {
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub item: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub collection: Option<Option<String>>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub datum_type: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub label: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub value: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub position: Option<Option<i32>>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub currency: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub choice_list: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
}

/// SPA DTO for `GET /api/signatures` gallery entries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureDto {
    pub id: String,
    pub label: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub image_large_thumbnail: Option<String>,
    pub item_id: String,
    pub item_name: String,
    pub visibility: String,
    pub final_visibility: String,
}

/// SPA DTO for `GET /api/collections/{id}/common-fields` and `collection-fields`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedFieldDto {
    pub label: String,
    #[serde(rename = "type")]
    pub datum_type: String,
    pub choice_list: Option<String>,
    pub visibility: String,
}
