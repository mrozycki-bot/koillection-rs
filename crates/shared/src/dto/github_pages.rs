use serde::{Deserialize, Serialize};

/// `lastExportStatus` of an export that published nothing because it contains non-public elements
/// the user has not confirmed.
pub const GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION: &str = "needs_confirmation";

/// `lastExportStatus` of an export that sent nothing because the user has not confirmed the key of
/// the SSH server, or because the server has another key now.
pub const GITHUB_PAGES_STATUS_NEEDS_HOST_KEY: &str = "needs_host_key";

/// The largest file that GitHub accepts.
pub const GITHUB_PAGES_DEFAULT_MAX_FILE_SIZE_MIB: i32 = 100;

/// The largest value of `maxFileSizeMib`, 10 GiB.
pub const GITHUB_PAGES_MAX_FILE_SIZE_MIB_LIMIT: i32 = 10 * 1024;

/// The largest site that GitHub Pages publishes, "1 GB" in its documentation. Counted as the
/// smaller of the two meanings, so that the warning is never too late.
pub const GITHUB_PAGES_MAX_SITE_SIZE: u64 = 1_000_000_000;

/// A file that an export left out, and why.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitHubPagesSkippedFileDto {
    pub name: String,
    pub reason: String,
}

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
    /// Missing in the stored summaries of older versions.
    #[serde(default)]
    pub skipped_files: Vec<GitHubPagesSkippedFileDto>,
    /// The size of all files of the site in bytes. Missing in the stored summaries of older versions.
    #[serde(default)]
    pub site_size: Option<u64>,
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
    /// Larger files are left out of the export.
    pub max_file_size_mib: i32,
    /// The confirmed key of the SSH server that `repoUrl` names
    #[serde(default)]
    pub ssh_host_key: Option<GitHostKeyDto>,
    /// Exports wait until the user confirms the key of the SSH server, see
    /// [`ConfirmGitHostKeyRequest`].
    #[serde(default)]
    pub needs_host_key: bool,
    /// `"running"`, `"success"`, `"error"`, [`GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION`] or
    /// [`GITHUB_PAGES_STATUS_NEEDS_HOST_KEY`]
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
    /// Defaults to `true` when omitted, so non-public content is only exported when asked for.
    #[serde(default = "default_respect_public_visibility_only")]
    pub respect_public_visibility_only: bool,
    pub image_mode: String,
    pub interactive_js: bool,
    #[serde(default = "default_debounce_seconds")]
    pub debounce_seconds: i32,
    /// From 1 to [`GITHUB_PAGES_MAX_FILE_SIZE_MIB_LIMIT`]; `None` to keep the current value.
    #[serde(default)]
    pub max_file_size_mib: Option<i32>,
}

fn default_respect_public_visibility_only() -> bool {
    true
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

/// The public key by which an SSH server proves its identity.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitHostKeyDto {
    /// The host, or `[host]:port` if the port is not 22
    pub server: String,
    /// For example `"ssh-ed25519"`
    pub algorithm: String,
    /// For example `"SHA256:+DiY3wvv..."`
    pub fingerprint: String,
    /// The whole key as a line of a `known_hosts` file
    pub key: String,
}

/// Request to trust the key of the SSH server that the saved repository URL names.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmGitHostKeyRequest {
    /// [`GitHostKeyDto::key`] of the key that the user compared
    pub key: String,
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
    /// `"collection"`, `"item"`, `"wishlist"`, `"wish"`, `"album"`, `"photo"`,
    /// `"datum"` (custom field of an item or collection), `"tag"`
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
    /// The `confirmationToken` of the response whose warnings the user confirmed. If the non-public
    /// content changed since, the export is not started and the new list is returned. When omitted,
    /// `allowNonPublic` confirms whatever is non-public at the time of the request.
    #[serde(default)]
    pub confirmation_token: Option<String>,
}

/// Response from triggering a manual export or testing connection.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitHubPagesActionResponse {
    pub ok: bool,
    pub message: String,
    #[serde(default)]
    pub requires_confirmation: bool,
    /// With `requires_confirmation`: every non-public element that is not confirmed yet.
    #[serde(default)]
    pub warnings: Vec<VisibilityWarningItemDto>,
    /// With `requires_confirmation`: send back with `allowNonPublic` to confirm these warnings.
    #[serde(default)]
    pub confirmation_token: Option<String>,
    /// The key of the SSH server, if the user has to confirm it before anything is sent there.
    #[serde(default)]
    pub host_key: Option<GitHostKeyDto>,
    /// With `host_key`: the fingerprint of the key that was confirmed before, if it changed.
    #[serde(default)]
    pub previous_fingerprint: Option<String>,
}
