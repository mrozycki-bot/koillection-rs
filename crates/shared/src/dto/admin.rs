use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Details returned when an existing legacy Koillection database is older than the minimum supported version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyDbIncompatibleDto {
    pub detected_version: String,
    pub detected_migration: Option<String>,
    pub minimum_version: String,
    pub minimum_migration: String,
    pub message: String,
}

/// Public instance branding & feature configuration (`GET /api/config/public`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicConfigDto {
    pub app_name: String,
    pub raw_app_name: Option<String>,
    pub app_logo: Option<String>,
    pub app_logo_paths: Option<BTreeMap<String, String>>,
    pub custom_light_theme_css: Option<String>,
    pub custom_dark_theme_css: Option<String>,
    pub enable_scraping: bool,
    pub enable_import: bool,
    pub enable_metrics: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_db_incompatible: Option<LegacyDbIncompatibleDto>,
}

impl Default for PublicConfigDto {
    fn default() -> Self {
        Self {
            app_name: "Koillection".to_string(),
            raw_app_name: None,
            app_logo: None,
            app_logo_paths: None,
            custom_light_theme_css: None,
            custom_dark_theme_css: None,
            enable_scraping: true,
            enable_import: true,
            enable_metrics: false,
            legacy_db_incompatible: None,
        }
    }
}

/// Admin dashboard overview (`GET /api/admin/dashboard`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminDashboardDto {
    pub users_count: i64,
    pub collections_count: i64,
    pub items_count: i64,
    pub data_count: i64,
    pub tags_count: i64,
    pub tag_categories_count: i64,
    pub wishlists_count: i64,
    pub wishes_count: i64,
    pub albums_count: i64,
    pub photos_count: i64,
    pub templates_count: i64,
    pub scrapers_count: i64,
    pub errors_count: i64,
    pub used_disk_space_bytes: u64,
    pub available_disk_space_bytes: i64,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub update_available: bool,
}

/// Admin view of a user account (`/api/admin/users`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserDto {
    pub id: String,
    pub username: String,
    pub email: String,
    pub avatar: Option<String>,
    pub enabled: bool,
    pub roles: Vec<String>,
    pub is_admin: bool,
    pub disk_space_allowed: i64,
    pub used_disk_space: u64,
    pub visibility: String,
    pub theme: String,
    pub locale: String,
    pub currency: String,
    pub timezone: String,
    pub last_date_of_activity: Option<String>,
    pub created_at: String,
    pub updated_at: Option<String>,
}

/// Request payload for `POST /api/admin/users`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserCreateRequest {
    pub username: String,
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub disk_space_allowed: Option<i64>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub roles: Option<Vec<String>>,
}

/// Request payload for `PUT`/`PATCH /api/admin/users/{id}`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserUpdateRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk_space_allowed: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roles: Option<Vec<String>>,
}

/// Public servers the GitHub Pages export may push to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PublicGitServers {
    #[default]
    All,
    Listed,
}

/// Local servers the GitHub Pages export may push to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LocalGitServers {
    #[default]
    None,
    /// All but the server's own loopback address, which must be in the list
    All,
    Listed,
}

/// Which git servers the GitHub Pages export of all users may use. The lists hold hosts such as
/// `git.example.com`, `*.example.com`, `192.168.1.5` or `[fd00::5]`, each with an optional port.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitExportServersDto {
    pub public: PublicGitServers,
    /// Used only with [`PublicGitServers::Listed`]
    #[serde(default)]
    pub public_list: Vec<String>,
    pub local: LocalGitServers,
    /// Not used with [`LocalGitServers::None`]
    #[serde(default)]
    pub local_list: Vec<String>,
}

/// Admin view of the `koi_configuration` keys (`GET /api/admin/configuration`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminConfigurationDto {
    pub app_name: Option<String>,
    pub app_logo: Option<String>,
    pub thumbnails_format: Option<String>,
    pub custom_light_theme_css: Option<String>,
    pub custom_dark_theme_css: Option<String>,
    pub enable_metrics: bool,
    pub enable_scraping: bool,
    pub enable_import: bool,
    pub git_export_servers: GitExportServersDto,
}

/// Request payload for `PUT /api/admin/configuration`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminConfigurationUpdateRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnails_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_light_theme_css: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_dark_theme_css: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_metrics: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_scraping: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_import: Option<bool>,
    /// Replaces the whole setting
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_export_servers: Option<GitExportServersDto>,
}

/// Deduplicated server error entry (`GET /api/admin/errors`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminErrorDto {
    pub id: String,
    pub message: String,
    pub level: i16,
    pub level_name: String,
    pub trace: Value,
    pub count: i32,
    pub last_occurrence_at: String,
    pub created_at: String,
}

/// Result of `POST /api/admin/refresh-caches`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminRefreshCachesResultDto {
    pub users_refreshed: usize,
    pub collections_refreshed: i64,
    pub wishlists_refreshed: i64,
    pub albums_refreshed: i64,
}
