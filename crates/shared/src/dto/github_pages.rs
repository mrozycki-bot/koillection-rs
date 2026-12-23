use serde::{Deserialize, Serialize};

/// Summary of the most recent GitHub Pages static export run.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitHubPagesExportStatsDto {
    pub collections: usize,
    pub items: usize,
    pub wishlists: usize,
    pub wishes: usize,
    pub albums: usize,
    pub photos: usize,
    pub assets: usize,
    pub files_written: usize,
    pub skipped_non_public: usize,
}

/// Public representation of a user's GitHub Pages export configuration.
/// Secrets (`pat_token`, `ssh_private_key`) are never returned — only boolean flags
/// indicating whether they are currently configured.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitHubPagesConfigDto {
    pub enabled: bool,
    pub repo_url: String,
    pub branch: String,
    pub target_subdir: String,
    /// `"pat"` or `"ssh"`
    pub auth_method: String,
    pub has_pat_token: bool,
    pub has_ssh_private_key: bool,
    pub ssh_public_key: Option<String>,
    pub site_title: String,
    pub custom_domain: Option<String>,
    pub selected_collection_ids: Vec<String>,
    pub selected_wishlist_ids: Vec<String>,
    pub selected_album_ids: Vec<String>,
    pub respect_public_visibility_only: bool,
    /// `"full"` (thumbnails + full images) or `"thumbnails_only"`
    pub image_mode: String,
    /// `true` = HTML/CSS + lightweight JS (search, tag filters, lightbox), `false` = pure HTML/CSS
    pub interactive_js: bool,
    pub debounce_seconds: i32,
    pub last_export_status: Option<String>,
    pub last_export_at: Option<String>,
    pub last_export_commit: Option<String>,
    pub last_export_error: Option<String>,
    pub last_export_stats: Option<GitHubPagesExportStatsDto>,
    pub git_available: bool,
}

/// Request payload to create or update the user's GitHub Pages export configuration.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateGitHubPagesConfigRequest {
    pub enabled: bool,
    pub repo_url: String,
    pub branch: String,
    #[serde(default)]
    pub target_subdir: String,
    pub auth_method: String,
    /// Only updated when `Some(...)`; pass `Some("")` to clear, `None` to keep existing.
    #[serde(default)]
    pub pat_token: Option<String>,
    /// Only updated when `Some(...)`; pass `Some("")` to clear, `None` to keep existing.
    #[serde(default)]
    pub ssh_private_key: Option<String>,
    #[serde(default)]
    pub site_title: String,
    #[serde(default)]
    pub custom_domain: Option<String>,
    #[serde(default)]
    pub selected_collection_ids: Vec<String>,
    #[serde(default)]
    pub selected_wishlist_ids: Vec<String>,
    #[serde(default)]
    pub selected_album_ids: Vec<String>,
    #[serde(default)]
    pub respect_public_visibility_only: bool,
    pub image_mode: String,
    pub interactive_js: bool,
    #[serde(default = "default_debounce_seconds")]
    pub debounce_seconds: i32,
}

fn default_debounce_seconds() -> i32 {
    30
}

/// Response from generating a new SSH deploy keypair.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GenerateSshKeyResponse {
    pub ssh_public_key: String,
}

/// Request to check visibility of selected entities before saving or exporting.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitHubPagesVisibilityCheckRequest {
    #[serde(default)]
    pub selected_collection_ids: Vec<String>,
    #[serde(default)]
    pub selected_wishlist_ids: Vec<String>,
    #[serde(default)]
    pub selected_album_ids: Vec<String>,
    #[serde(default)]
    pub respect_public_visibility_only: bool,
}

/// One non-public entity warning found in the user's export selection.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VisibilityWarningItemDto {
    /// `"collection"`, `"item"`, `"wishlist"`, `"wish"`, `"album"`, `"photo"`
    pub kind: String,
    pub id: String,
    pub name: String,
    /// `"internal"` or `"private"`
    pub visibility: String,
    /// `true` if this is one of the directly selected root entities, `false` if nested inside one.
    pub is_root_selection: bool,
}

/// Response summarizing non-public items that would be exported (or skipped if public-only is enabled).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitHubPagesVisibilityCheckResponse {
    pub has_warnings: bool,
    pub non_public_root_count: usize,
    pub non_public_nested_count: usize,
    pub warnings: Vec<VisibilityWarningItemDto>,
}

/// Request to trigger a manual export run.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TriggerGitHubPagesExportRequest {
    /// Must be `true` if non-public content would be exported and the user confirmed proceeding anyway.
    #[serde(default)]
    pub allow_non_public: bool,
}

/// Response from triggering a manual export or testing connection.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitHubPagesActionResponse {
    pub ok: bool,
    pub message: String,
    #[serde(default)]
    pub requires_confirmation: bool,
    #[serde(default)]
    pub warnings: Vec<VisibilityWarningItemDto>,
}
