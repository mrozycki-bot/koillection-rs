use chrono::NaiveDateTime;
use koillection_shared::{album_iri, user_iri, AlbumDto, PhotoDto};
use serde_json::Value;
use sqlx::types::Json;

use crate::models::user::format_utc_datetime;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AlbumRow {
    pub id: String,
    pub owner_id: Option<String>,
    pub parent_id: Option<String>,
    pub children_display_configuration_id: Option<String>,
    pub photos_display_configuration_id: Option<String>,
    pub title: String,
    pub normalized_title: Option<String>,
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

impl AlbumRow {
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

    pub fn to_dto(&self) -> AlbumDto {
        AlbumDto {
            id: self.trimmed_id(),
            title: self.title.clone(),
            color: self.color.clone(),
            image: self.image.clone(),
            owner: user_iri(&self.trimmed_owner_id()),
            parent: self.trimmed_parent_id().map(|pid| album_iri(&pid)),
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
pub struct PhotoRow {
    pub id: String,
    pub album_id: Option<String>,
    pub owner_id: Option<String>,
    pub title: String,
    pub comment: Option<String>,
    pub place: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub taken_at: Option<NaiveDateTime>,
    pub visibility: String,
    pub parent_visibility: Option<String>,
    pub final_visibility: String,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
}

impl PhotoRow {
    pub fn trimmed_id(&self) -> String {
        self.id.trim().to_string()
    }

    pub fn trimmed_album_id(&self) -> String {
        self.album_id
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

    pub fn to_dto(&self) -> PhotoDto {
        let small_thumb = self
            .image_small_thumbnail
            .clone()
            .or_else(|| self.image.clone());

        PhotoDto {
            id: self.trimmed_id(),
            title: self.title.clone(),
            comment: self.comment.clone(),
            place: self.place.clone(),
            album: album_iri(&self.trimmed_album_id()),
            owner: user_iri(&self.trimmed_owner_id()),
            image: self.image.clone(),
            image_small_thumbnail: small_thumb,
            taken_at: self.taken_at.map(format_utc_datetime),
            visibility: self.visibility.clone(),
            parent_visibility: self.parent_visibility.clone(),
            final_visibility: self.final_visibility.clone(),
            created_at: format_utc_datetime(self.created_at),
            updated_at: self.updated_at.map(format_utc_datetime),
        }
    }
}
