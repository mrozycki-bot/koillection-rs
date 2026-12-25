use chrono::NaiveDateTime;
use koillection_shared::{
    collection_iri, template_iri, user_iri, CollectionDto, DisplayConfigurationDto,
};
use serde_json::Value;
use sqlx::types::Json;

use crate::models::user::format_utc_datetime;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CollectionRow {
    pub id: String,
    pub children_display_configuration_id: Option<String>,
    pub parent_id: Option<String>,
    pub owner_id: Option<String>,
    pub items_display_configuration_id: Option<String>,
    pub items_default_template_id: Option<String>,
    pub title: String,
    pub normalized_title: Option<String>,
    pub color: String,
    pub image: Option<String>,
    pub seen_counter: i32,
    pub cached_values: Json<Value>,
    pub visibility: String,
    pub parent_visibility: Option<String>,
    pub final_visibility: String,
    pub scraped_from_url: Option<String>,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
}

impl CollectionRow {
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

    pub fn to_dto(
        &self,
        children_dc: DisplayConfigurationDto,
        items_dc: DisplayConfigurationDto,
    ) -> CollectionDto {
        CollectionDto {
            id: self.trimmed_id(),
            title: self.title.clone(),
            children_display_configuration: children_dc,
            parent: self.trimmed_parent_id().map(|pid| collection_iri(&pid)),
            owner: user_iri(&self.trimmed_owner_id()),
            items_display_configuration: items_dc,
            color: self.color.clone(),
            image: self.image.clone(),
            seen_counter: self.seen_counter,
            items_default_template: self
                .items_default_template_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(template_iri),
            visibility: self.visibility.clone(),
            parent_visibility: self.parent_visibility.clone(),
            final_visibility: self.final_visibility.clone(),
            scraped_from_url: self.scraped_from_url.clone(),
            created_at: format_utc_datetime(self.created_at),
            updated_at: self.updated_at.map(format_utc_datetime),
            column_values: None,
            counters: None,
        }
    }
}
