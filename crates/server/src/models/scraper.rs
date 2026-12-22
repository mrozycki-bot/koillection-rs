use chrono::NaiveDateTime;
use koillection_shared::{ScraperDto, ScraperHeaderDto, ScraperPathDto};
use sqlx::types::Json;

use crate::models::user::format_utc_datetime;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ScraperRow {
    pub id: String,
    pub owner_id: Option<String>,
    pub name: String,
    #[sqlx(rename = "type")]
    pub scraper_type: String,
    pub url_pattern: Option<String>,
    pub content_type: String,
    pub name_path: Option<String>,
    pub image_path: Option<String>,
    pub price_path: Option<String>,
    pub headers: Option<Json<Vec<ScraperHeaderDto>>>,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ScraperPathRow {
    pub id: String,
    pub scraper_id: Option<String>,
    pub owner_id: Option<String>,
    pub name: String,
    #[sqlx(rename = "type")]
    pub path_type: String,
    pub path: String,
    pub position: i32,
}

impl ScraperPathRow {
    pub fn to_dto(&self) -> ScraperPathDto {
        ScraperPathDto {
            id: self.id.trim().to_string(),
            name: self.name.clone(),
            path_type: self.path_type.clone(),
            path: self.path.clone(),
            position: self.position,
        }
    }
}

impl ScraperRow {
    pub fn headers_vec(&self) -> Vec<ScraperHeaderDto> {
        self.headers
            .as_ref()
            .map(|h| h.0.clone())
            .unwrap_or_default()
    }

    pub fn to_dto(&self, paths: Vec<ScraperPathRow>) -> ScraperDto {
        ScraperDto {
            id: self.id.trim().to_string(),
            name: self.name.clone(),
            scraper_type: self.scraper_type.clone(),
            url_pattern: self.url_pattern.clone(),
            content_type: self.content_type.clone(),
            name_path: self.name_path.clone(),
            image_path: self.image_path.clone(),
            price_path: self.price_path.clone(),
            headers: self.headers_vec(),
            data_paths: paths.iter().map(ScraperPathRow::to_dto).collect(),
            created_at: format_utc_datetime(self.created_at),
            updated_at: self.updated_at.map(format_utc_datetime),
        }
    }
}
