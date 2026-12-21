use chrono::NaiveDateTime;
use koillection_shared::{user_iri, wishlist_iri, WishDto, WishlistDto};
use serde_json::Value;
use sqlx::types::Json;

use crate::models::user::format_utc_datetime;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct WishlistRow {
    pub id: String,
    pub owner_id: Option<String>,
    pub parent_id: Option<String>,
    pub children_display_configuration_id: Option<String>,
    pub name: String,
    pub normalized_name: Option<String>,
    pub color: String,
    pub image: Option<String>,
    pub seen_counter: i32,
    pub cached_values: Json<Value>,
    pub visibility: String,
    pub parent_visibility: Option<String>,
    pub final_visibility: String,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
}

impl WishlistRow {
    pub fn trimmed_id(&self) -> String {
        self.id.trim().to_string()
    }

    pub fn trimmed_owner_id(&self) -> String {
        self.owner_id
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_string()
    }

    pub fn trimmed_parent_id(&self) -> Option<String> {
        self.parent_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    }

    pub fn to_dto(&self) -> WishlistDto {
        WishlistDto {
            id: self.trimmed_id(),
            name: self.name.clone(),
            owner: user_iri(&self.trimmed_owner_id()),
            color: self.color.clone(),
            parent: self.trimmed_parent_id().map(|pid| wishlist_iri(&pid)),
            image: self.image.clone(),
            seen_counter: self.seen_counter,
            visibility: self.visibility.clone(),
            parent_visibility: self.parent_visibility.clone(),
            final_visibility: self.final_visibility.clone(),
            created_at: format_utc_datetime(self.created_at),
            updated_at: self.updated_at.map(format_utc_datetime),
        }
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct WishRow {
    pub id: String,
    pub wishlist_id: Option<String>,
    pub owner_id: Option<String>,
    pub name: String,
    pub url: Option<String>,
    pub price: Option<String>,
    pub currency: Option<String>,
    pub comment: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub visibility: String,
    pub parent_visibility: Option<String>,
    pub final_visibility: String,
    pub scraped_from_url: Option<String>,
    pub position: i32,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
}

impl WishRow {
    pub fn trimmed_id(&self) -> String {
        self.id.trim().to_string()
    }

    pub fn trimmed_wishlist_id(&self) -> String {
        self.wishlist_id
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_string()
    }

    pub fn trimmed_owner_id(&self) -> String {
        self.owner_id
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_string()
    }

    pub fn to_dto(&self) -> WishDto {
        let small_thumb = self
            .image_small_thumbnail
            .clone()
            .or_else(|| self.image.clone());

        WishDto {
            id: self.trimmed_id(),
            name: self.name.clone(),
            url: self.url.clone(),
            price: self.price.clone(),
            currency: self.currency.clone(),
            wishlist: wishlist_iri(&self.trimmed_wishlist_id()),
            owner: user_iri(&self.trimmed_owner_id()),
            comment: self.comment.clone(),
            image: self.image.clone(),
            image_small_thumbnail: small_thumb,
            visibility: self.visibility.clone(),
            parent_visibility: self.parent_visibility.clone(),
            final_visibility: self.final_visibility.clone(),
            scraped_from_url: self.scraped_from_url.clone(),
            position: self.position,
            created_at: format_utc_datetime(self.created_at),
            updated_at: self.updated_at.map(format_utc_datetime),
        }
    }
}
