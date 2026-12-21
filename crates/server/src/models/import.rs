use chrono::NaiveDateTime;
use koillection_shared::{ImportJobDto, ImportJobErrorDto};

use crate::models::user::format_utc_datetime;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ImportRow {
    pub id: String,
    pub collection_id: Option<String>,
    pub owner_id: Option<String>,
    pub filename: String,
    pub status: String,
    pub total_rows: i32,
    pub processed_rows: i32,
    pub imported_items: i32,
    pub errors: serde_json::Value,
    pub created_at: NaiveDateTime,
    pub finished_at: Option<NaiveDateTime>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ImportWithCollectionRow {
    pub id: String,
    pub collection_id: Option<String>,
    pub collection_title: Option<String>,
    pub owner_id: Option<String>,
    pub filename: String,
    pub status: String,
    pub total_rows: i32,
    pub processed_rows: i32,
    pub imported_items: i32,
    pub errors: serde_json::Value,
    pub created_at: NaiveDateTime,
    pub finished_at: Option<NaiveDateTime>,
}

impl ImportWithCollectionRow {
    pub fn to_dto(&self) -> ImportJobDto {
        let errors: Vec<ImportJobErrorDto> =
            serde_json::from_value(self.errors.clone()).unwrap_or_default();

        ImportJobDto {
            id: self.id.trim().to_string(),
            collection_id: self
                .collection_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
            collection_title: self.collection_title.clone(),
            filename: self.filename.clone(),
            status: self.status.clone(),
            total_rows: self.total_rows,
            processed_rows: self.processed_rows,
            imported_items: self.imported_items,
            errors,
            created_at: format_utc_datetime(self.created_at),
            finished_at: self.finished_at.map(format_utc_datetime),
        }
    }
}
