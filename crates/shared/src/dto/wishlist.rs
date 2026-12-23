use serde::{Deserialize, Serialize};

use crate::dto::deserialize_nullable;

/// Wishlist API resource matching Legacy API Platform `wishlist:read` (`skip_null_values: false`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WishlistDto {
    pub id: String,
    pub name: String,
    pub owner: String,
    pub color: String,
    pub parent: Option<String>,
    pub image: Option<String>,
    pub seen_counter: i32,
    pub visibility: String,
    pub parent_visibility: Option<String>,
    pub final_visibility: String,
    pub created_at: String,
    pub updated_at: Option<String>,
}

/// Request payload for `POST /api/wishlists`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WishlistCreateRequest {
    pub name: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub visibility: Option<String>,
}

/// Request payload for `PUT /api/wishlists/{id}` (merge semantics) and `PATCH /api/wishlists/{id}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WishlistUpdateRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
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

/// Wish API resource matching Legacy API Platform `wish:read` (`skip_null_values: false`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WishDto {
    pub id: String,
    pub name: String,
    pub url: Option<String>,
    pub price: Option<String>,
    pub currency: Option<String>,
    pub wishlist: String,
    pub owner: String,
    pub comment: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub visibility: String,
    pub parent_visibility: Option<String>,
    pub final_visibility: String,
    pub scraped_from_url: Option<String>,
    pub position: i32,
    pub created_at: String,
    pub updated_at: Option<String>,
}

/// Request payload for `POST /api/wishes`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WishCreateRequest {
    pub name: String,
    pub wishlist: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub price: Option<String>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub comment: Option<String>,
    #[serde(default)]
    pub visibility: Option<String>,
    #[serde(default)]
    pub position: Option<i32>,
    /// Address that the values were scraped from, `http` or `https`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scraped_from_url: Option<String>,
}

/// Request payload for `PUT /api/wishes/{id}` and `PATCH /api/wishes/{id}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WishUpdateRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wishlist: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub url: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub price: Option<Option<String>>,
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
    pub comment: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_image: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub scraped_from_url: Option<Option<String>>,
}

/// Request payload for `POST /api/wishlists/{id}/sort-wishes`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SortWishesRequest {
    pub wish_ids: Vec<String>,
}

/// Request payload for `POST /api/wishes/{id}/transfer`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferWishRequest {
    pub collection: String,
}
