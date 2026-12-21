use chrono::NaiveDateTime;
use koillection_shared::{user_iri, InventoryCollectionSnapshot, InventoryDto};
use sqlx::types::Json;

use crate::models::user::format_utc_datetime;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct InventoryRow {
    pub id: String,
    pub owner_id: Option<String>,
    pub name: String,
    pub content: Json<Vec<InventoryCollectionSnapshot>>,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
}

impl InventoryRow {
    pub fn trimmed_id(&self) -> String {
        self.id.trim().to_string()
    }

    pub fn to_dto(&self) -> InventoryDto {
        InventoryDto {
            id: self.trimmed_id(),
            name: self.name.clone(),
            content: self.content.0.clone(),
            owner: user_iri(self.owner_id.as_deref().unwrap_or("").trim()),
            created_at: format_utc_datetime(self.created_at),
            updated_at: self.updated_at.map(format_utc_datetime),
        }
    }
}
