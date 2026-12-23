use serde::{Deserialize, Serialize};

use crate::dto::deserialize_nullable;

/// Album API resource matching Legacy API Platform `album:read` (`skip_null_values: false`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumDto {
    pub id: String,
    pub title: String,
    pub color: String,
    pub image: Option<String>,
    pub owner: String,
    pub parent: Option<String>,
    pub seen_counter: i32,
    pub visibility: String,
    pub parent_visibility: Option<String>,
    pub final_visibility: String,
    pub created_at: String,
    pub updated_at: Option<String>,
}

/// Request payload for `POST /api/albums`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumCreateRequest {
    pub title: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub visibility: Option<String>,
}

/// Request payload for `PUT /api/albums/{id}` (merge semantics) and `PATCH /api/albums/{id}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumUpdateRequest {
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_image: Option<bool>,
}

/// Photo API resource matching Legacy API Platform `photo:read` (`skip_null_values: false`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoDto {
    pub id: String,
    pub title: String,
    pub comment: Option<String>,
    pub place: Option<String>,
    pub album: String,
    pub owner: String,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub taken_at: Option<String>,
    pub visibility: String,
    pub parent_visibility: Option<String>,
    pub final_visibility: String,
    pub created_at: String,
    pub updated_at: Option<String>,
}

/// Request payload for `POST /api/photos`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoCreateRequest {
    pub title: String,
    pub album: String,
    #[serde(default)]
    pub comment: Option<String>,
    #[serde(default)]
    pub place: Option<String>,
    #[serde(default)]
    pub taken_at: Option<String>,
    #[serde(default)]
    pub visibility: Option<String>,
}

/// Request payload for `PUT /api/photos/{id}` and `PATCH /api/photos/{id}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoUpdateRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub comment: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub place: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub taken_at: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
}
