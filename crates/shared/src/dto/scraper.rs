use serde::{Deserialize, Serialize};

/// Custom HTTP header entry stored in `koi_scraper.headers` JSON column.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScraperHeaderDto {
    pub header: String,
    pub value: String,
}

/// Extracted metadata path definition (`koi_path` row).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScraperPathDto {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub path_type: String,
    pub path: String,
    pub position: i32,
}

/// Input payload for creating or updating a scraper path.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScraperPathInput {
    pub name: String,
    #[serde(rename = "type")]
    pub path_type: String,
    pub path: String,
    #[serde(default)]
    pub position: Option<i32>,
}

/// Full scraper definition returned by `/api/scrapers`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScraperDto {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub scraper_type: String,
    pub url_pattern: Option<String>,
    pub content_type: String,
    pub name_path: Option<String>,
    pub image_path: Option<String>,
    pub price_path: Option<String>,
    pub headers: Vec<ScraperHeaderDto>,
    pub data_paths: Vec<ScraperPathDto>,
    pub created_at: String,
    pub updated_at: Option<String>,
}

/// Request payload for `POST /api/scrapers`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScraperCreateRequest {
    pub name: String,
    #[serde(rename = "type")]
    pub scraper_type: String,
    pub url_pattern: Option<String>,
    pub content_type: String,
    pub name_path: Option<String>,
    pub image_path: Option<String>,
    pub price_path: Option<String>,
    #[serde(default)]
    pub headers: Vec<ScraperHeaderDto>,
    #[serde(default)]
    pub data_paths: Vec<ScraperPathInput>,
}

/// Request payload for `PUT /api/scrapers/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScraperUpdateRequest {
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub scraper_type: Option<String>,
    pub url_pattern: Option<String>,
    pub content_type: Option<String>,
    pub name_path: Option<String>,
    pub image_path: Option<String>,
    pub price_path: Option<String>,
    pub headers: Option<Vec<ScraperHeaderDto>>,
    pub data_paths: Option<Vec<ScraperPathInput>>,
}

/// JSON export / import schema matching Legacy PHP Koillection scraper export files.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScraperExportDto {
    pub name: String,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub scraper_type: Option<String>,
    pub name_path: Option<String>,
    pub image_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_path: Option<String>,
    pub url_pattern: Option<String>,
    pub content_type: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<ScraperHeaderDto>,
    #[serde(default)]
    pub data_paths: Vec<ScraperPathInput>,
}

/// JSON body request for `POST /api/scrapers/{id}/scrape` (when scraping a URL).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrapeRequest {
    pub url: Option<String>,
    #[serde(default)]
    pub scrap_name: Option<bool>,
    #[serde(default)]
    pub scrap_image: Option<bool>,
    #[serde(default)]
    pub scrap_price: Option<bool>,
    #[serde(default)]
    pub data_path_ids: Option<Vec<String>>,
    #[serde(default)]
    /// Also download the main image and the images of the fields.
    pub download_image: Option<bool>,
}

/// Single scraped custom metadata entry returned in `ScrapeResultDto`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrapedDatumDto {
    pub label: String,
    #[serde(rename = "type")]
    pub datum_type: String,
    pub value: Option<String>,
    pub image_url: Option<String>,
    /// The downloaded image as a `data:` URL.
    #[serde(default)]
    pub image_data_url: Option<String>,
    pub position: i32,
}

/// Result returned by `POST /api/scrapers/{id}/scrape`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrapeResultDto {
    pub name: Option<String>,
    pub image: Option<String>,
    /// The downloaded image as a `data:` URL.
    pub image_data_url: Option<String>,
    pub price: Option<String>,
    /// The address as the user typed it. `None` for a file.
    pub scraped_url: Option<String>,
    pub data: Vec<ScrapedDatumDto>,
    /// Images that could not be downloaded.
    #[serde(default)]
    pub warnings: Vec<String>,
}
