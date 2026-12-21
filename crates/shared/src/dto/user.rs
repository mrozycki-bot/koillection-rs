use serde::{Deserialize, Serialize};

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
