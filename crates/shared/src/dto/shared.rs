use serde::{Deserialize, Serialize};

use crate::dto::{
    AlbumDto, BreadcrumbItem, CollectionDto, CollectionTotalsDto, DatumDto,
    DisplayConfigurationDto, ItemDto, ItemNeighboursDto, PhotoDto, TagDto, WishDto, WishlistDto,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharedProfileDto {
    pub username: String,
    pub avatar: Option<String>,
    pub visibility: String,
    pub wishlists_feature_enabled: bool,
    pub tags_feature_enabled: bool,
    pub signs_feature_enabled: bool,
    pub albums_feature_enabled: bool,
    pub collections_display_configuration: DisplayConfigurationDto,
    pub collections: Vec<CollectionDto>,
    pub collections_count: u64,
    pub items_count: u64,
    pub tags_count: u64,
    pub wishlists_count: u64,
    pub albums_count: u64,
    pub signatures_count: u64,
}

/// Headings of lists that the owner has chosen (`GET /api/shared/{username}/headings`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharedHeadingsDto {
    pub wishlists: Option<String>,
    pub albums: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharedCollectionDetailDto {
    pub collection: CollectionDto,
    pub totals: CollectionTotalsDto,
    pub breadcrumbs: Vec<BreadcrumbItem>,
    pub children: Vec<CollectionDto>,
    pub items: Vec<ItemDto>,
    pub data: Vec<DatumDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharedItemDetailDto {
    pub item: ItemDto,
    pub neighbours: ItemNeighboursDto,
    pub collection_title: Option<String>,
    pub breadcrumbs: Vec<BreadcrumbItem>,
    pub data: Vec<DatumDto>,
    pub tags: Vec<TagDto>,
    pub related_items: Vec<ItemDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharedTagDetailDto {
    pub tag: TagDto,
    /// Heading of the items that the owner has chosen.
    pub items_label: Option<String>,
    pub items: Vec<ItemDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharedWishlistDetailDto {
    pub wishlist: WishlistDto,
    pub breadcrumbs: Vec<BreadcrumbItem>,
    pub children: Vec<WishlistDto>,
    pub wishes: Vec<WishDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharedAlbumDetailDto {
    pub album: AlbumDto,
    pub breadcrumbs: Vec<BreadcrumbItem>,
    pub children: Vec<AlbumDto>,
    pub photos: Vec<PhotoDto>,
}
