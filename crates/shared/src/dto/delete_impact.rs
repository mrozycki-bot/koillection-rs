use serde::{Deserialize, Serialize};

/// Response payload for `GET /api/collections/{id}/delete-impact`: what is deleted with the collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionDeleteImpactDto {
    /// Collections at any depth below this one
    pub subcollections: usize,
    pub items: i64,
}

/// Response payload for `GET /api/wishlists/{id}/delete-impact`: what is deleted with the wishlist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WishlistDeleteImpactDto {
    /// Wishlists at any depth below this one
    pub subwishlists: usize,
    pub wishes: i64,
}

/// Response payload for `GET /api/albums/{id}/delete-impact`: what is deleted with the album.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumDeleteImpactDto {
    /// Albums at any depth below this one
    pub subalbums: usize,
    pub photos: i64,
}
