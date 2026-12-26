use chrono::NaiveDateTime;
use koillection_shared::{collection_iri, user_iri, ItemDto};

use crate::models::user::format_utc_datetime;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ItemRow {
    pub id: String,
    pub collection_id: Option<String>,
    pub owner_id: Option<String>,
    pub name: String,
    pub normalized_name: Option<String>,
    pub quantity: i32,
    pub description: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub image_large_thumbnail: Option<String>,
    pub seen_counter: i32,
    pub visibility: String,
    pub parent_visibility: Option<String>,
    pub final_visibility: String,
    pub scraped_from_url: Option<String>,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
}

impl ItemRow {
    pub fn trimmed_id(&self) -> String {
        self.id.trim().to_string()
    }

    pub fn trimmed_collection_id(&self) -> String {
        self.collection_id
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

    pub fn to_dto(&self) -> ItemDto {
        // Legacy PHP Item::getImageSmallThumbnail() falls back to imageLargeThumbnail then image,
        // and Item::getImageLargeThumbnail() falls back to image.
        let small_thumb = self
            .image_small_thumbnail
            .clone()
            .or_else(|| self.image_large_thumbnail.clone())
            .or_else(|| self.image.clone());
        let large_thumb = self
            .image_large_thumbnail
            .clone()
            .or_else(|| self.image.clone());

        ItemDto {
            id: self.trimmed_id(),
            name: self.name.clone(),
            quantity: self.quantity,
            description: self.description.clone(),
            collection: collection_iri(&self.trimmed_collection_id()),
            owner: user_iri(&self.trimmed_owner_id()),
            image: self.image.clone(),
            image_small_thumbnail: small_thumb,
            image_large_thumbnail: large_thumb,
            seen_counter: self.seen_counter,
            visibility: self.visibility.clone(),
            parent_visibility: self.parent_visibility.clone(),
            final_visibility: self.final_visibility.clone(),
            scraped_from_url: self.scraped_from_url.clone(),
            created_at: format_utc_datetime(self.created_at),
            updated_at: self.updated_at.map(format_utc_datetime),
            tags: None,
            related_items: None,
            all_related_items: None,
            column_values: None,
            lent: None,
        }
    }
}
