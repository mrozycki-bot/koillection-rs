use serde::{Deserialize, Serialize};

use crate::dto::FeaturesDto;

/// API Platform 5 `User` representation (`user:read` normalization group, `skip_null_values: false`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDto {
    pub id: String,
    pub username: String,
    pub email: String,
    pub avatar: Option<String>,
    pub currency: String,
    pub locale: String,
    pub timezone: String,
    pub date_format: String,
    pub first_day_of_week: i16,
    pub disk_space_allowed: i64,
    pub visibility: String,
    pub last_date_of_activity: Option<String>,
    pub wishlists_feature_enabled: bool,
    pub tags_feature_enabled: bool,
    pub signs_feature_enabled: bool,
    pub albums_feature_enabled: bool,
    pub loans_feature_enabled: bool,
    pub templates_feature_enabled: bool,
    pub history_feature_enabled: bool,
    pub statistics_feature_enabled: bool,
    pub scraping_feature_enabled: bool,
    pub import_feature_enabled: bool,
    pub search_in_data_by_default_enabled: bool,
    pub display_items_name_in_grid_view: bool,
    pub search_results_display_mode: String,
    pub created_at: String,
    pub updated_at: Option<String>,
}

/// Authenticated user's full profile and settings (`GET /api/me`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeDto {
    pub id: String,
    pub username: String,
    pub email: String,
    pub avatar: Option<String>,
    pub enabled: bool,
    pub roles: Vec<String>,
    pub currency: String,
    pub locale: String,
    pub timezone: String,
    pub date_format: String,
    pub first_day_of_week: i16,
    pub disk_space_allowed: i64,
    pub used_disk_space: u64,
    pub visibility: String,
    pub theme: String,
    pub last_date_of_activity: Option<String>,
    pub wishlists_feature_enabled: bool,
    pub tags_feature_enabled: bool,
    pub signs_feature_enabled: bool,
    pub albums_feature_enabled: bool,
    pub loans_feature_enabled: bool,
    pub templates_feature_enabled: bool,
    pub history_feature_enabled: bool,
    pub statistics_feature_enabled: bool,
    pub scraping_feature_enabled: bool,
    pub import_feature_enabled: bool,
    pub instance_scraping_enabled: bool,
    pub instance_import_enabled: bool,
    pub search_in_data_by_default_enabled: bool,
    pub display_items_name_in_grid_view: bool,
    pub search_results_display_mode: String,
    pub created_at: String,
    pub updated_at: Option<String>,
}

impl MeDto {
    pub fn features(&self) -> FeaturesDto {
        FeaturesDto {
            wishlists: self.wishlists_feature_enabled,
            tags: self.tags_feature_enabled,
            signs: self.signs_feature_enabled,
            albums: self.albums_feature_enabled,
            loans: self.loans_feature_enabled,
            templates: self.templates_feature_enabled,
            history: self.history_feature_enabled,
            statistics: self.statistics_feature_enabled,
            scraping: self.scraping_feature_enabled && self.instance_scraping_enabled,
            import: self.import_feature_enabled && self.instance_import_enabled,
        }
    }
}

/// Request payload for `PATCH /api/me` (profile & settings updates).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeUpdateRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// Required to change `password` or `email`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_password: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_day_of_week: Option<i16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wishlists_feature_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags_feature_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signs_feature_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub albums_feature_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loans_feature_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub templates_feature_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history_feature_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub statistics_feature_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scraping_feature_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub import_feature_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_in_data_by_default_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_items_name_in_grid_view: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_results_display_mode: Option<String>,
}
