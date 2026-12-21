use chrono::NaiveDateTime;
use koillection_shared::{tag_category_iri, user_iri, TagCategoryDto, TagDto};

use crate::models::user::format_utc_datetime;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TagCategoryRow {
    pub id: String,
    pub owner_id: Option<String>,
    pub label: String,
    pub description: Option<String>,
    pub color: String,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
}

impl TagCategoryRow {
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

    pub fn to_dto(&self) -> TagCategoryDto {
        TagCategoryDto {
            id: self.trimmed_id(),
            label: self.label.clone(),
            description: self.description.clone(),
            color: self.color.clone(),
            owner: user_iri(&self.trimmed_owner_id()),
            created_at: format_utc_datetime(self.created_at),
            updated_at: self.updated_at.map(format_utc_datetime),
        }
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TagRow {
    pub id: String,
    pub owner_id: Option<String>,
    pub category_id: Option<String>,
    pub items_display_configuration_id: Option<String>,
    pub label: String,
    pub normalized_label: Option<String>,
    pub description: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub seen_counter: i32,
    pub visibility: String,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
}

impl TagRow {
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

    pub fn trimmed_category_id(&self) -> Option<String> {
        self.category_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    }

    pub fn trimmed_items_dc_id(&self) -> Option<String> {
        self.items_display_configuration_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    }

    pub fn to_dto(&self) -> TagDto {
        // Legacy PHP Tag::getImageSmallThumbnail() falls back to image when small thumbnail is null.
        let small_thumb = self
            .image_small_thumbnail
            .clone()
            .or_else(|| self.image.clone());

        TagDto {
            id: self.trimmed_id(),
            label: self.label.clone(),
            description: self.description.clone(),
            image: self.image.clone(),
            image_small_thumbnail: small_thumb,
            owner: user_iri(&self.trimmed_owner_id()),
            category: self.trimmed_category_id().as_deref().map(tag_category_iri),
            seen_counter: self.seen_counter,
            visibility: self.visibility.clone(),
            created_at: format_utc_datetime(self.created_at),
            updated_at: self.updated_at.map(format_utc_datetime),
        }
    }
}
