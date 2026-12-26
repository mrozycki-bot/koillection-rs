pub mod credential_rotation;
pub mod crypto;
pub mod dataset;
pub mod git_publisher;
mod git_runner;
pub mod git_server_rules;
mod git_target;
pub mod host_key;
mod image_metadata;
mod mp4_metadata;
mod page_time;
pub mod site_builder;
mod site_pages;
mod site_sync;
mod submodules;
#[cfg(test)]
mod test_videos;
mod video_metadata;
mod waiting_exports;
mod webm_metadata;

use std::collections::HashSet;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use chrono::{NaiveDateTime, Utc};
use futures_util::FutureExt;
use koillection_shared::{
    GitHostKeyDto, GitHubPagesConfigDto, GitHubPagesExportStatsDto,
    GitHubPagesVisibilityCheckResponse, UpdateGitHubPagesConfigRequest, VisibilityWarningItemDto,
    GITHUB_PAGES_DEFAULT_MAX_FILE_SIZE_MIB, GITHUB_PAGES_MAX_FILE_SIZE_MIB_LIMIT,
    GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION, GITHUB_PAGES_STATUS_NEEDS_HOST_KEY,
};
use serde_json::Value;
use sqlx::{FromRow, PgExecutor, PgPool, Postgres, Transaction};
use tokio::sync::mpsc;
use tokio::time::Instant;
use uuid::Uuid;

use crate::api::error::ApiError;
use crate::config::AppConfig;
use crate::models::user::is_user_enabled;
use crate::services::github_pages::crypto::{decrypt_secret, encrypt_secret};
use crate::services::github_pages::dataset::{
    assemble, confirmation_set, decide_manual_export, load_raw_rows, needs_confirmation_message,
    non_public_elements, parse_confirmed, unconfirmed_elements, AssembledExport, ExportSelection,
    ManualExportDecision,
};
use crate::services::github_pages::git_publisher::{
    fetch_unconfirmed_host_key, is_git_available, normalize_target_subdir, publish_site_to_git,
    server_to_confirm, test_git_connection, validate_branch_name, validate_repo_url, GitAuth,
    GitFailure, GitPublishOptions,
};
use crate::services::github_pages::git_runner::{remove_stale_work_dirs, WorkDir};
use crate::services::github_pages::git_server_rules::GitServerRules;
use crate::services::github_pages::host_key::HostKey;
use crate::services::github_pages::site_builder::{build_static_site, ImageMode, SiteBuildOptions};
use crate::services::github_pages::waiting_exports::WaitingExports;

#[derive(Debug, Clone)]
pub enum GitHubPagesJobMessage {
    ContentChanged { owner_id: String, delay: Duration },
    ManualExport { owner_id: String },
}

#[derive(Debug, Clone, FromRow)]
pub struct GitHubPagesConfigRow {
    pub id: String,
    pub owner_id: String,
    pub enabled: bool,
    pub repo_url: String,
    pub branch: String,
    pub target_subdir: String,
    pub auth_method: String,
    pub pat_token: Option<String>,
    pub ssh_private_key: Option<String>,
    pub ssh_public_key: Option<String>,
    pub site_title: String,
    pub custom_domain: Option<String>,
    pub selected_collection_ids: Value,
    pub selected_wishlist_ids: Value,
    pub selected_album_ids: Value,
    pub respect_public_visibility_only: bool,
    pub image_mode: String,
    pub interactive_js: bool,
    pub debounce_seconds: i32,
    pub max_file_size_mib: i32,
    pub last_export_status: Option<String>,
    pub last_export_at: Option<NaiveDateTime>,
    pub last_export_commit: Option<String>,
    pub last_export_error: Option<String>,
    pub last_export_stats: Option<Value>,
    /// Non-public elements the user agreed to publish; see [`dataset::ConfirmedElement`].
    pub confirmed_non_public: Value,
    /// The confirmed key of an SSH server, which may be another one than `repo_url` names.
    pub ssh_host_key: Option<String>,
    /// Set while a change of the content or a manual request is not exported yet.
    pub pending_change: Option<String>,
    pub pending_manual_export: Option<String>,
}

impl GitHubPagesConfigRow {
    pub fn collection_ids(&self) -> Vec<String> {
        parse_string_array(&self.selected_collection_ids)
    }

    pub fn wishlist_ids(&self) -> Vec<String> {
        parse_string_array(&self.selected_wishlist_ids)
    }

    pub fn album_ids(&self) -> Vec<String> {
        parse_string_array(&self.selected_album_ids)
    }

    pub fn selection(&self) -> ExportSelection {
        ExportSelection {
            collection_ids: self.collection_ids(),
            wishlist_ids: self.wishlist_ids(),
            album_ids: self.album_ids(),
            public_only: self.respect_public_visibility_only,
        }
    }

    fn confirmed_host_key(&self) -> Option<HostKey> {
        self.ssh_host_key.as_deref().and_then(HostKey::parse)
    }

    /// The server whose key the user has to confirm, now or if it changes. See
    /// [`server_to_confirm`].
    fn server_to_confirm(&self) -> Option<String> {
        server_to_confirm(&self.repo_url).filter(|_| self.auth_method == "ssh")
    }

    pub fn to_dto(&self) -> GitHubPagesConfigDto {
        let server = self.server_to_confirm();
        let host_key = self
            .confirmed_host_key()
            .filter(|key| server.as_deref() == Some(key.server()));
        let stopped =
            self.last_export_status.as_deref() == Some(GITHUB_PAGES_STATUS_NEEDS_HOST_KEY);
        let stats: Option<GitHubPagesExportStatsDto> = self
            .last_export_stats
            .as_ref()
            .and_then(|v| serde_json::from_value(v.clone()).ok());

        GitHubPagesConfigDto {
            enabled: self.enabled,
            repo_url: self.repo_url.clone(),
            branch: self.branch.clone(),
            target_subdir: self.target_subdir.clone(),
            auth_method: self.auth_method.clone(),
            has_pat_token: self
                .pat_token
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false),
            has_ssh_private_key: self
                .ssh_private_key
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false),
            ssh_public_key: self.ssh_public_key.clone(),
            site_title: self.site_title.clone(),
            custom_domain: self.custom_domain.clone(),
            selected_collection_ids: self.collection_ids(),
            selected_wishlist_ids: self.wishlist_ids(),
            selected_album_ids: self.album_ids(),
            respect_public_visibility_only: self.respect_public_visibility_only,
            image_mode: self.image_mode.clone(),
            interactive_js: self.interactive_js,
            debounce_seconds: self.debounce_seconds,
            max_file_size_mib: self.max_file_size_mib,
            needs_host_key: server.is_some() && (host_key.is_none() || stopped),
            ssh_host_key: host_key.as_ref().map(host_key_dto),
            last_export_status: self.last_export_status.clone(),
            last_export_at: self
                .last_export_at
                .map(|dt| dt.format("%Y-%m-%dT%H:%M:%SZ").to_string()),
            last_export_commit: self.last_export_commit.clone(),
            last_export_error: self.last_export_error.clone(),
            last_export_stats: stats,
            git_available: is_git_available(),
        }
    }
}

fn host_key_dto(key: &HostKey) -> GitHostKeyDto {
    GitHostKeyDto {
        server: key.server().to_string(),
        algorithm: key.algorithm().to_string(),
        fingerprint: key.fingerprint(),
        key: key.to_string(),
    }
}

pub fn default_config_dto() -> GitHubPagesConfigDto {
    GitHubPagesConfigDto {
        enabled: false,
        repo_url: String::new(),
        branch: "gh-pages".to_string(),
        target_subdir: String::new(),
        auth_method: "pat".to_string(),
        has_pat_token: false,
        has_ssh_private_key: false,
        ssh_public_key: None,
        site_title: String::new(),
        custom_domain: None,
        selected_collection_ids: vec![],
        selected_wishlist_ids: vec![],
        selected_album_ids: vec![],
        respect_public_visibility_only: true,
        image_mode: "full".to_string(),
        interactive_js: true,
        debounce_seconds: 30,
        max_file_size_mib: GITHUB_PAGES_DEFAULT_MAX_FILE_SIZE_MIB,
        ssh_host_key: None,
        needs_host_key: false,
        last_export_status: None,
        last_export_at: None,
        last_export_commit: None,
        last_export_error: None,
        last_export_stats: None,
        git_available: is_git_available(),
    }
}

fn parse_string_array(val: &Value) -> Vec<String> {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

pub async fn get_config_row(
    executor: impl PgExecutor<'_>,
    owner_id: &str,
) -> Result<Option<GitHubPagesConfigRow>, ApiError> {
    sqlx::query_as::<_, GitHubPagesConfigRow>(
        "SELECT id, owner_id, enabled, repo_url, branch, target_subdir, auth_method, \
         pat_token, ssh_private_key, ssh_public_key, site_title, custom_domain, \
         selected_collection_ids, selected_wishlist_ids, selected_album_ids, \
         respect_public_visibility_only, image_mode, interactive_js, debounce_seconds, \
         max_file_size_mib, last_export_status, last_export_at, last_export_commit, \
         last_export_error, last_export_stats, \
         confirmed_non_public, ssh_host_key, pending_change, pending_manual_export \
         FROM koi_github_pages_config WHERE owner_id = $1",
    )
    .bind(owner_id)
    .fetch_optional(executor)
    .await
    .map_err(|e| ApiError::internal(format!("Failed to load GitHub Pages config: {e}")))
}

pub async fn upsert_config(
    pool: &PgPool,
    app_secret: &str,
    owner_id: &str,
    req: &UpdateGitHubPagesConfigRequest,
) -> Result<GitHubPagesConfigDto, ApiError> {
    let auth_method = match req.auth_method.trim().to_ascii_lowercase().as_str() {
        "ssh" => "ssh",
        "pat" => "pat",
        other => {
            return Err(ApiError::bad_request(format!(
                "Invalid authMethod '{other}': expected 'pat' or 'ssh'"
            )))
        }
    };

    let image_mode = match req.image_mode.trim().to_ascii_lowercase().as_str() {
        "thumbnails_only" => "thumbnails_only",
        "full" => "full",
        other => {
            return Err(ApiError::bad_request(format!(
                "Invalid imageMode '{other}': expected 'full' or 'thumbnails_only'"
            )))
        }
    };

    let repo_url = req.repo_url.trim().to_string();
    if !repo_url.is_empty() {
        validate_repo_url(&repo_url).map_err(ApiError::bad_request)?;
    } else if req.enabled {
        return Err(ApiError::bad_request(
            "Repository URL is required when automated export is enabled",
        ));
    }

    let branch = validate_branch_name(&req.branch).map_err(ApiError::bad_request)?;
    let target_subdir =
        normalize_target_subdir(&req.target_subdir).map_err(ApiError::bad_request)?;
    let debounce_seconds = req.debounce_seconds.clamp(5, 3600);
    if let Some(size) = req.max_file_size_mib {
        if !(1..=GITHUB_PAGES_MAX_FILE_SIZE_MIB_LIMIT).contains(&size) {
            return Err(ApiError::bad_request(format!(
                "Invalid maxFileSizeMib {size}: expected 1 to {GITHUB_PAGES_MAX_FILE_SIZE_MIB_LIMIT}"
            )));
        }
    }
    let custom_domain = req
        .custom_domain
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let existing = get_config_row(pool, owner_id).await?;

    let pat_token = match &req.pat_token {
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => Some(
            encrypt_secret(raw.trim(), app_secret)
                .map_err(|e| ApiError::internal(format!("Failed to encrypt PAT: {e}")))?,
        ),
        None => existing.as_ref().and_then(|r| r.pat_token.clone()),
    };

    let (ssh_private_key, ssh_public_key) = match &req.ssh_private_key {
        Some(raw) if raw.trim().is_empty() => (None, None),
        Some(raw) => (
            Some(
                encrypt_secret(raw.trim(), app_secret)
                    .map_err(|e| ApiError::internal(format!("Failed to encrypt SSH key: {e}")))?,
            ),
            // If user manually pasted a private key, clear any previously generated public key
            None,
        ),
        None => (
            existing.as_ref().and_then(|r| r.ssh_private_key.clone()),
            existing.as_ref().and_then(|r| r.ssh_public_key.clone()),
        ),
    };

    let col_ids_json = serde_json::to_value(&req.selected_collection_ids)
        .map_err(|e| ApiError::internal(format!("JSON error: {e}")))?;
    let wl_ids_json = serde_json::to_value(&req.selected_wishlist_ids)
        .map_err(|e| ApiError::internal(format!("JSON error: {e}")))?;
    let album_ids_json = serde_json::to_value(&req.selected_album_ids)
        .map_err(|e| ApiError::internal(format!("JSON error: {e}")))?;

    let now = Utc::now().naive_utc();
    if let Some(row) = existing {
        // Confirmations were given for one repository, and only matter while non-public content is
        // exported: drop them when either changes.
        sqlx::query(
            "UPDATE koi_github_pages_config SET \
             confirmed_non_public = CASE WHEN $14 OR repo_url <> $2 \
             THEN '[]'::jsonb ELSE confirmed_non_public END, \
             enabled = $1, repo_url = $2, branch = $3, target_subdir = $4, auth_method = $5, \
             pat_token = $6, ssh_private_key = $7, ssh_public_key = $8, site_title = $9, \
             custom_domain = $10, selected_collection_ids = $11, selected_wishlist_ids = $12, \
             selected_album_ids = $13, respect_public_visibility_only = $14, image_mode = $15, \
             interactive_js = $16, debounce_seconds = $17, updated_at = $18, \
             max_file_size_mib = COALESCE($20, max_file_size_mib) \
             WHERE id = $19",
        )
        .bind(req.enabled)
        .bind(&repo_url)
        .bind(&branch)
        .bind(&target_subdir)
        .bind(auth_method)
        .bind(&pat_token)
        .bind(&ssh_private_key)
        .bind(&ssh_public_key)
        .bind(req.site_title.trim())
        .bind(&custom_domain)
        .bind(&col_ids_json)
        .bind(&wl_ids_json)
        .bind(&album_ids_json)
        .bind(req.respect_public_visibility_only)
        .bind(image_mode)
        .bind(req.interactive_js)
        .bind(debounce_seconds)
        .bind(now)
        .bind(&row.id)
        .bind(req.max_file_size_mib)
        .execute(pool)
        .await
        .map_err(|e| ApiError::internal(format!("Failed to update GitHub Pages config: {e}")))?;
    } else {
        let id = Uuid::now_v7().to_string();
        sqlx::query(
            "INSERT INTO koi_github_pages_config (\
             id, owner_id, enabled, repo_url, branch, target_subdir, auth_method, \
             pat_token, ssh_private_key, ssh_public_key, site_title, custom_domain, \
             selected_collection_ids, selected_wishlist_ids, selected_album_ids, \
             respect_public_visibility_only, image_mode, interactive_js, debounce_seconds, \
             created_at, updated_at, max_file_size_mib\
             ) VALUES (\
             $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22\
             )",
        )
        .bind(&id)
        .bind(owner_id)
        .bind(req.enabled)
        .bind(&repo_url)
        .bind(&branch)
        .bind(&target_subdir)
        .bind(auth_method)
        .bind(&pat_token)
        .bind(&ssh_private_key)
        .bind(&ssh_public_key)
        .bind(req.site_title.trim())
        .bind(&custom_domain)
        .bind(&col_ids_json)
        .bind(&wl_ids_json)
        .bind(&album_ids_json)
        .bind(req.respect_public_visibility_only)
        .bind(image_mode)
        .bind(req.interactive_js)
        .bind(debounce_seconds)
        .bind(now)
        .bind(now)
        .bind(
            req.max_file_size_mib
                .unwrap_or(GITHUB_PAGES_DEFAULT_MAX_FILE_SIZE_MIB),
        )
        .execute(pool)
        .await
        .map_err(|e| ApiError::internal(format!("Failed to insert GitHub Pages config: {e}")))?;
    }

    let updated = get_config_row(pool, owner_id)
        .await?
        .ok_or_else(|| ApiError::internal("GitHub Pages config disappeared after save"))?;
    Ok(updated.to_dto())
}

pub async fn save_generated_ssh_keypair(
    pool: &PgPool,
    app_secret: &str,
    owner_id: &str,
    private_key: &str,
    public_key: &str,
) -> Result<(), ApiError> {
    let encrypted = encrypt_secret(private_key, app_secret)
        .map_err(|e| ApiError::internal(format!("Failed to encrypt SSH key: {e}")))?;
    let now = Utc::now().naive_utc();

    if let Some(row) = get_config_row(pool, owner_id).await? {
        sqlx::query(
            "UPDATE koi_github_pages_config SET \
             auth_method = 'ssh', ssh_private_key = $1, ssh_public_key = $2, updated_at = $3 \
             WHERE id = $4",
        )
        .bind(&encrypted)
        .bind(public_key)
        .bind(now)
        .bind(&row.id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::internal(format!("Failed to store SSH keypair: {e}")))?;
    } else {
        let id = Uuid::now_v7().to_string();
        sqlx::query(
            "INSERT INTO koi_github_pages_config (\
             id, owner_id, auth_method, ssh_private_key, ssh_public_key, created_at, updated_at\
             ) VALUES ($1, $2, 'ssh', $3, $4, $5, $6)",
        )
        .bind(&id)
        .bind(owner_id)
        .bind(&encrypted)
        .bind(public_key)
        .bind(now)
        .bind(now)
        .execute(pool)
        .await
        .map_err(|e| ApiError::internal(format!("Failed to insert SSH keypair: {e}")))?;
    }

    Ok(())
}

pub fn resolve_git_auth(row: &GitHubPagesConfigRow, app_secret: &str) -> Result<GitAuth, String> {
    match row.auth_method.as_str() {
        "ssh" => {
            let enc = row
                .ssh_private_key
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "SSH private key is not configured".to_string())?;
            let dec = decrypt_secret(enc, app_secret)?;
            Ok(GitAuth::SshPrivateKey(dec))
        }
        _ => {
            let enc = row
                .pat_token
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "GitHub Personal Access Token (PAT) is not configured".to_string()
                })?;
            let dec = decrypt_secret(enc, app_secret)?;
            Ok(GitAuth::Pat(dec))
        }
    }
}

/// Outcome of [`test_user_connection`].
pub enum ConnectionTest {
    Connected(String),
    /// Nothing was sent to the server yet.
    NeedsHostKey {
        message: String,
        key: GitHostKeyDto,
        previous_fingerprint: Option<String>,
    },
}

pub async fn test_user_connection(
    pool: &PgPool,
    app_secret: &str,
    owner_id: &str,
) -> Result<ConnectionTest, ApiError> {
    let row = get_config_row(pool, owner_id)
        .await?
        .ok_or_else(|| ApiError::bad_request("Save your GitHub Pages configuration first"))?;
    let auth = resolve_git_auth(&row, app_secret).map_err(ApiError::bad_request)?;
    let rules = GitServerRules::load(pool)
        .await
        .map_err(ApiError::internal)?;
    let confirmed = row.confirmed_host_key();
    let failure = match test_git_connection(&row.repo_url, &auth, &rules, confirmed.as_ref()).await
    {
        Ok(message) => return Ok(ConnectionTest::Connected(message)),
        Err(failure) => failure,
    };
    if !failure.needs_host_key() {
        return Err(ApiError::bad_request(failure.to_string()));
    }

    let key = fetch_unconfirmed_host_key(&row.repo_url, &rules)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    if confirmed.as_ref() == Some(&key) {
        return Err(ApiError::bad_request(
            "The git server answered with different keys, one of which is the key you confirmed. Ask whoever runs the server, and test the connection again.",
        ));
    }
    let previous = confirmed.filter(|previous| previous.server() == key.server());
    let message = if previous.is_some() {
        "The git server has another key than the one you confirmed. Exports wait until you confirm the new key. Another server may be posing as yours, so ask whoever runs the server before you confirm."
    } else {
        "Koillection does not know this git server yet. Compare the fingerprint of its key with the one that whoever runs the server gives you, and confirm the key if they are the same."
    };
    Ok(ConnectionTest::NeedsHostKey {
        message: message.to_string(),
        key: host_key_dto(&key),
        previous_fingerprint: previous.map(|key| key.fingerprint()),
    })
}

/// Stores the key of the SSH server that the user has confirmed. Returns whether an export had
/// stopped because of the key.
pub async fn confirm_host_key(pool: &PgPool, owner_id: &str, key: &str) -> Result<bool, ApiError> {
    let key = HostKey::parse(key)
        .ok_or_else(|| ApiError::bad_request("This is not the key of an SSH server"))?;
    let conflict = || {
        ApiError::conflict(
            "This key does not belong to the server of the saved repository URL. Test the connection again.",
        )
    };
    let row = get_config_row(pool, owner_id)
        .await?
        .filter(|row| row.server_to_confirm().as_deref() == Some(key.server()))
        .ok_or_else(conflict)?;
    // Guarded so that a confirmation never lands on a configuration saved meanwhile.
    let updated = sqlx::query(
        "UPDATE koi_github_pages_config SET ssh_host_key = $1, \
         last_export_error = CASE WHEN last_export_status = $4 THEN $5 ELSE last_export_error END, \
         last_export_status = CASE WHEN last_export_status = $4 THEN 'error' ELSE last_export_status END \
         WHERE id = $2 AND repo_url = $3",
    )
    .bind(key.to_string())
    .bind(&row.id)
    .bind(&row.repo_url)
    .bind(GITHUB_PAGES_STATUS_NEEDS_HOST_KEY)
    .bind("This export stopped because the key of the git server was not confirmed. The key is confirmed now, so you can export again.")
    .execute(pool)
    .await
    .map_err(|e| ApiError::internal(format!("Failed to store the key of the server: {e}")))?;
    if updated.rows_affected() == 0 {
        return Err(conflict());
    }
    tracing::info!(
        owner_id = %owner_id,
        server = %key.server(),
        fingerprint = %key.fingerprint(),
        "The user confirmed the key of an SSH server for the GitHub Pages export"
    );
    Ok(row.last_export_status.as_deref() == Some(GITHUB_PAGES_STATUS_NEEDS_HOST_KEY))
}

/// Opens a transaction in which every query sees the same snapshot of the database, so the
/// configuration, the confirmations and the exported data are consistent with each other.
async fn begin_snapshot(pool: &PgPool) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

/// Lists the non-public elements an export of `selection` would publish. In public-only mode
/// nothing non-public is published, so it lists the selected roots that would be skipped instead.
pub async fn check_visibility_warnings(
    pool: &PgPool,
    owner_id: &str,
    selection: &ExportSelection,
) -> Result<GitHubPagesVisibilityCheckResponse, ApiError> {
    let mut tx = begin_snapshot(pool)
        .await
        .map_err(|e| ApiError::internal(format!("Database error: {e}")))?;
    let raw = load_raw_rows(&mut tx, owner_id, selection)
        .await
        .map_err(ApiError::internal)?;
    drop(tx);

    let assembled = assemble(raw, selection);
    let mut warnings = non_public_elements(&assembled.dataset, selection);
    warnings.extend(assembled.skipped_roots);

    let non_public_root_count = warnings.iter().filter(|w| w.is_root_selection).count();
    let non_public_nested_count = warnings.len() - non_public_root_count;
    // Cap the returned detail list to keep payloads tidy while keeping accurate counts
    warnings.truncate(100);

    Ok(GitHubPagesVisibilityCheckResponse {
        has_warnings: !warnings.is_empty(),
        non_public_root_count,
        non_public_nested_count,
        warnings,
    })
}

/// Outcome of [`authorize_manual_export`].
pub enum ManualExportAuthorization {
    Granted,
    NeedsConfirmation {
        unconfirmed: Vec<VisibilityWarningItemDto>,
        token: String,
    },
}

/// Checks whether a manual export may be queued, and stores the user's confirmation when the
/// request carries one. The worker checks again against the data it actually publishes.
pub async fn authorize_manual_export(
    pool: &PgPool,
    owner_id: &str,
    allow_non_public: bool,
    token: Option<&str>,
) -> Result<ManualExportAuthorization, ApiError> {
    let db_error = |e: sqlx::Error| ApiError::internal(format!("Database error: {e}"));

    let mut tx = begin_snapshot(pool).await.map_err(db_error)?;
    let row = get_config_row(&mut *tx, owner_id)
        .await?
        .ok_or_else(|| ApiError::bad_request("Save your GitHub Pages configuration first"))?;
    if row.repo_url.trim().is_empty() {
        return Err(ApiError::bad_request("Repository URL is not configured"));
    }
    let selection = row.selection();
    let raw = load_raw_rows(&mut tx, owner_id, &selection)
        .await
        .map_err(ApiError::internal)?;
    drop(tx);

    let non_public = non_public_elements(&assemble(raw, &selection).dataset, &selection);
    match decide_manual_export(
        &row.repo_url,
        &non_public,
        &parse_confirmed(&row.confirmed_non_public),
        allow_non_public,
        token,
    ) {
        ManualExportDecision::Proceed => Ok(ManualExportAuthorization::Granted),
        ManualExportDecision::Ask { unconfirmed, token } => {
            Ok(ManualExportAuthorization::NeedsConfirmation { unconfirmed, token })
        }
        ManualExportDecision::Confirm(set) => {
            let set_json = serde_json::to_value(&set)
                .map_err(|e| ApiError::internal(format!("JSON error: {e}")))?;
            // Guarded so that a confirmation never lands on a configuration saved meanwhile.
            let updated = sqlx::query(
                "UPDATE koi_github_pages_config SET confirmed_non_public = $1 \
                 WHERE id = $2 AND repo_url = $3 AND NOT respect_public_visibility_only",
            )
            .bind(&set_json)
            .bind(&row.id)
            .bind(&row.repo_url)
            .execute(pool)
            .await
            .map_err(db_error)?;
            if updated.rows_affected() == 0 {
                return Err(ApiError::conflict(
                    "The GitHub Pages configuration changed in the meantime; please try again",
                ));
            }
            Ok(ManualExportAuthorization::Granted)
        }
    }
}

/// Why an export run did not publish anything.
enum ExportFailure {
    NeedsConfirmation(String),
    NeedsHostKey(String),
    Failed(String),
}

impl From<String> for ExportFailure {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

impl From<GitFailure> for ExportFailure {
    fn from(failure: GitFailure) -> Self {
        let message = failure.to_string();
        if failure.needs_host_key() {
            Self::NeedsHostKey(message)
        } else {
            Self::Failed(message)
        }
    }
}

/// Turns a panic into a failure, so that the export does not stay "running".
async fn fail_on_panic<T>(
    export: impl Future<Output = Result<T, ExportFailure>>,
) -> Result<T, ExportFailure> {
    AssertUnwindSafe(export)
        .catch_unwind()
        .await
        .unwrap_or_else(|_| {
            Err(ExportFailure::Failed(
                "The export stopped because of an internal error".to_string(),
            ))
        })
}

/// Cleans up after a server that stopped during an export. Only call this before the first export.
/// The interrupted exports stay pending, but not a second time: they may be what stops the server.
async fn recover_interrupted_exports(pool: &PgPool, temp_root: &Path) {
    remove_stale_work_dirs(temp_root);

    let result = sqlx::query(
        "UPDATE koi_github_pages_config SET \
         last_export_status = 'error', last_export_at = $1, last_export_error = $2, \
         pending_change = CASE WHEN pending_retried THEN NULL ELSE pending_change END, \
         pending_manual_export = CASE WHEN pending_retried THEN NULL ELSE pending_manual_export END, \
         pending_retried = TRUE \
         WHERE last_export_status = 'running'",
    )
    .bind(Utc::now().naive_utc())
    .bind("The server stopped before the export finished")
    .execute(pool)
    .await;
    match result {
        Ok(done) if done.rows_affected() > 0 => tracing::warn!(
            exports = done.rows_affected(),
            "Marked interrupted GitHub Pages exports as failed"
        ),
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e, "Failed to reset interrupted GitHub Pages exports"),
    }
}

/// The users whose export is running.
#[derive(Clone, Default)]
struct RunningExports(Arc<Mutex<HashSet<String>>>);

/// Marks the export of one user as running until it is dropped, however the export ends.
struct RunningExport {
    owner_id: String,
    running: RunningExports,
}

impl RunningExports {
    /// Returns `None` if an export of this user is already running.
    fn start(&self, owner_id: &str) -> Option<RunningExport> {
        let mut owners = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        owners.insert(owner_id.to_string()).then(|| RunningExport {
            owner_id: owner_id.to_string(),
            running: self.clone(),
        })
    }
}

impl Drop for RunningExport {
    fn drop(&mut self) {
        self.running
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.owner_id);
    }
}

/// Loads the configuration and the data to publish from one snapshot, and refuses if that data
/// contains non-public elements the user has not confirmed. This is the check every export goes
/// through, whatever triggered it.
async fn load_confirmed_export(
    pool: &PgPool,
    owner_id: &str,
) -> Result<(GitHubPagesConfigRow, AssembledExport), ExportFailure> {
    let mut tx = begin_snapshot(pool)
        .await
        .map_err(|e| format!("Database error: {e}"))?;
    let row = get_config_row(&mut *tx, owner_id)
        .await
        .map_err(|e| e.detail)?
        .ok_or_else(|| "GitHub Pages export is not configured".to_string())?;
    let selection = row.selection();
    let raw = load_raw_rows(&mut tx, owner_id, &selection).await?;
    drop(tx);

    let assembled = assemble(raw, &selection);
    let non_public = non_public_elements(&assembled.dataset, &selection);
    let unconfirmed =
        unconfirmed_elements(&non_public, &parse_confirmed(&row.confirmed_non_public));
    if !unconfirmed.is_empty() {
        return Err(ExportFailure::NeedsConfirmation(
            needs_confirmation_message(&unconfirmed),
        ));
    }

    // Forget confirmations for elements that are no longer non-public or no longer exported: if one
    // becomes private again after this export, it must be confirmed again. The comparison with the
    // old value keeps a confirmation given since the snapshot.
    let current = serde_json::to_value(confirmation_set(&non_public))
        .map_err(|e| format!("JSON error: {e}"))?;
    if current != row.confirmed_non_public {
        sqlx::query(
            "UPDATE koi_github_pages_config SET confirmed_non_public = $1 \
             WHERE id = $2 AND confirmed_non_public = $3",
        )
        .bind(&current)
        .bind(&row.id)
        .bind(&row.confirmed_non_public)
        .execute(pool)
        .await
        .map_err(|e| format!("Failed to update export confirmations: {e}"))?;
    }

    Ok((row, assembled))
}

/// Runs a full static site build and git push for `owner_id`, updating DB status columns.
/// Does nothing if the owner is disabled.
pub async fn execute_export_for_user(
    pool: &PgPool,
    config: &AppConfig,
    owner_id: &str,
) -> Result<(), String> {
    // The export may have been queued before the owner was disabled
    if !is_user_enabled(pool, owner_id)
        .await
        .map_err(|e| format!("Database error: {e}"))?
    {
        tracing::info!(owner_id = %owner_id, "Skipped GitHub Pages export of a disabled user");
        return Err("The account is disabled".to_string());
    }

    // What is pending here is done when this export ends, even if it fails. It must not be read
    // later than the data, or a change made in between would count as exported.
    let Some(row) = get_config_row(pool, owner_id)
        .await
        .map_err(|e| format!("{e:?}"))?
    else {
        return Err("GitHub Pages export is not configured".to_string());
    };

    if row.repo_url.trim().is_empty() {
        return Err("Repository URL is not configured".to_string());
    }

    // Mark running
    let _ = sqlx::query(
        "UPDATE koi_github_pages_config SET last_export_status = 'running', last_export_error = NULL WHERE id = $1",
    )
    .bind(&row.id)
    .execute(pool)
    .await;

    let run_result = fail_on_panic(async {
        // Use the configuration from the same snapshot as the data from here on.
        let (row, assembled) = load_confirmed_export(pool, owner_id).await?;
        let AssembledExport {
            dataset,
            skipped_non_public,
            ..
        } = assembled;

        let auth = resolve_git_auth(&row, &config.app_secret)?;

        let username: String = sqlx::query_scalar("SELECT username FROM koi_user WHERE id = $1")
            .bind(owner_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| format!("Failed to load user: {e}"))?
            .unwrap_or_else(|| "Koillection".to_string());

        let site_dir = WorkDir::create(&std::env::temp_dir())?;

        let build_opts = SiteBuildOptions {
            site_title: row.site_title.clone(),
            username,
            custom_domain: row.custom_domain.clone(),
            image_mode: ImageMode::from_str_lossy(&row.image_mode),
            interactive_js: row.interactive_js,
            max_file_size: u64::from(row.max_file_size_mib.unsigned_abs()) * 1024 * 1024,
            skipped_non_public,
            generated_at: Utc::now(),
        };

        let uploads_dir = config.uploads_dir.clone();
        // The build cannot be cancelled: its clone keeps the directory until it has finished.
        let site_dir_clone = site_dir.clone();
        let stats = tokio::task::spawn_blocking(move || {
            build_static_site(&dataset, &uploads_dir, site_dir_clone.path(), &build_opts)
        })
        .await
        .map_err(|e| format!("Static site build task failed: {e}"))??;

        let commit_msg = format!(
            "Koillection export ({} collections, {} items, {} wishlists, {} albums)",
            stats.collections, stats.items, stats.wishlists, stats.albums
        );

        let publish_opts = GitPublishOptions {
            repo_url: row.repo_url.clone(),
            branch: row.branch.clone(),
            target_subdir: row.target_subdir.clone(),
            auth,
            commit_message: commit_msg,
            last_export_commit: row.last_export_commit.clone(),
        };

        // Read as late as possible, so that a change by an admin also applies to waiting exports.
        let rules = GitServerRules::load(pool).await?;
        let publish_res = publish_site_to_git(
            site_dir.path(),
            &publish_opts,
            &rules,
            row.confirmed_host_key().as_ref(),
        )
        .await?;

        Ok((stats, publish_res))
    })
    .await;

    let now = Utc::now().naive_utc();
    match run_result {
        Ok((stats, published)) => {
            let stats_json = serde_json::to_value(&stats).ok();
            let _ = sqlx::query(
                "UPDATE koi_github_pages_config SET \
                 last_export_status = 'success', last_export_at = $1, \
                 last_export_commit = $2, last_export_error = NULL, last_export_stats = $3, \
                 pending_change = NULLIF(pending_change, $5), \
                 pending_manual_export = NULLIF(pending_manual_export, $6) \
                 WHERE id = $4",
            )
            .bind(now)
            .bind(&published.commit_sha)
            .bind(&stats_json)
            .bind(&row.id)
            .bind(&row.pending_change)
            .bind(&row.pending_manual_export)
            .execute(pool)
            .await;

            tracing::info!(
                owner_id = %owner_id,
                commit = %published.commit_sha,
                changed = published.pushed_changes,
                collections = stats.collections,
                items = stats.items,
                "GitHub Pages export succeeded"
            );
            Ok(())
        }
        Err(failure) => {
            let (status, err) = match failure {
                ExportFailure::NeedsConfirmation(msg) => {
                    (GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION, msg)
                }
                ExportFailure::NeedsHostKey(msg) => (GITHUB_PAGES_STATUS_NEEDS_HOST_KEY, msg),
                ExportFailure::Failed(msg) => ("error", msg),
            };
            let _ = sqlx::query(
                "UPDATE koi_github_pages_config SET \
                 last_export_status = $1, last_export_at = $2, last_export_error = $3, \
                 pending_change = NULLIF(pending_change, $5), \
                 pending_manual_export = NULLIF(pending_manual_export, $6) \
                 WHERE id = $4",
            )
            .bind(status)
            .bind(now)
            .bind(&err)
            .bind(&row.id)
            .bind(&row.pending_change)
            .bind(&row.pending_manual_export)
            .execute(pool)
            .await;

            tracing::warn!(owner_id = %owner_id, status, error = %err, "GitHub Pages export did not run");
            Err(err)
        }
    }
}

/// Queues an automatic export because the content of a user changed, if they have switched that on.
/// The change is also stored, so that a restart does not lose the export. Call this after the
/// change is committed and before the user gets an answer.
pub async fn notify_content_changed(
    pool: &PgPool,
    tx: &mpsc::Sender<GitHubPagesJobMessage>,
    owner_id: &str,
) {
    let (pool, tx) = (pool.clone(), tx.clone());
    let owner_id = owner_id.trim().to_string();
    // A task of its own also finishes when the client disconnects
    let task = tokio::spawn(async move {
        let stored = sqlx::query_scalar::<_, i32>(
            "UPDATE koi_github_pages_config SET pending_change = $1, pending_retried = FALSE \
             WHERE owner_id = $2 AND enabled AND repo_url <> '' RETURNING debounce_seconds",
        )
        .bind(Uuid::now_v7().to_string())
        .bind(&owner_id)
        .fetch_optional(&pool)
        .await;
        match stored {
            Ok(Some(seconds)) => {
                let delay = export_delay(seconds);
                let _ = tx
                    .send(GitHubPagesJobMessage::ContentChanged { owner_id, delay })
                    .await;
            }
            Ok(None) => {}
            Err(e) => {
                tracing::warn!(owner_id = %owner_id, error = %e, "Failed to queue a GitHub Pages export");
            }
        }
    });
    let _ = task.await;
}

/// Queues an export that the user requested. It is also stored, so that a restart does not lose it.
pub async fn queue_manual_export(
    pool: &PgPool,
    tx: &mpsc::Sender<GitHubPagesJobMessage>,
    owner_id: &str,
) -> Result<(), ApiError> {
    // First, so that a refused request is not stored
    let slot = tx
        .try_reserve()
        .map_err(|_| ApiError::internal("Export queue is full; please try again shortly"))?;
    sqlx::query(
        "UPDATE koi_github_pages_config SET pending_manual_export = $1, pending_retried = FALSE \
         WHERE owner_id = $2",
    )
    .bind(Uuid::now_v7().to_string())
    .bind(owner_id)
    .execute(pool)
    .await
    .map_err(|e| ApiError::internal(format!("Failed to queue the export: {e}")))?;
    slot.send(GitHubPagesJobMessage::ManualExport {
        owner_id: owner_id.to_string(),
    });
    Ok(())
}

fn export_delay(debounce_seconds: i32) -> Duration {
    Duration::from_secs(debounce_seconds.clamp(5, 3600) as u64)
}

/// Queues the exports that an earlier run of the server did not start or finish. The delay of
/// automatic exports begins again.
async fn queue_stored_exports(pool: &PgPool, waiting: &mut WaitingExports) {
    let stored = sqlx::query_as::<_, (String, i32, bool)>(
        "SELECT owner_id, debounce_seconds, pending_manual_export IS NOT NULL \
         FROM koi_github_pages_config \
         WHERE repo_url <> '' \
         AND (pending_manual_export IS NOT NULL OR (enabled AND pending_change IS NOT NULL))",
    )
    .fetch_all(pool)
    .await;
    let stored = match stored {
        Ok(stored) => stored,
        Err(e) => {
            tracing::error!(error = %e, "Failed to load waiting GitHub Pages exports");
            return;
        }
    };
    if !stored.is_empty() {
        tracing::info!(
            exports = stored.len(),
            "Queued GitHub Pages exports from before the restart"
        );
    }
    let now = Instant::now();
    for (owner_id, debounce_seconds, manual) in stored {
        if manual {
            waiting.manual_requested(owner_id, now);
        } else {
            waiting.content_changed(owner_id, export_delay(debounce_seconds), now);
        }
    }
}

/// Background worker that debounces per-user content changes and executes GitHub Pages exports.
pub async fn run_github_pages_worker(
    pool: PgPool,
    config: Arc<AppConfig>,
    mut rx: mpsc::Receiver<GitHubPagesJobMessage>,
) {
    recover_interrupted_exports(&pool, &std::env::temp_dir()).await;

    let mut waiting = WaitingExports::default();
    queue_stored_exports(&pool, &mut waiting).await;
    let running = RunningExports::default();
    let mut tick = tokio::time::interval(Duration::from_secs(2));

    loop {
        tokio::select! {
            maybe_msg = rx.recv() => {
                let Some(msg) = maybe_msg else {
                    break;
                };
                match msg {
                    GitHubPagesJobMessage::ContentChanged { owner_id, delay } => {
                        waiting.content_changed(owner_id, delay, Instant::now());
                    }
                    GitHubPagesJobMessage::ManualExport { owner_id } => {
                        waiting.manual_requested(owner_id, Instant::now());
                    }
                }
            }
            _ = tick.tick() => {
                for owner_id in waiting.due(Instant::now()) {
                    let Some(running_export) = running.start(&owner_id) else {
                        // Already exporting this user; keep it waiting so it re-runs right after
                        continue;
                    };

                    waiting.remove(&owner_id);

                    let pool_c = pool.clone();
                    let config_c = Arc::clone(&config);
                    tokio::spawn(async move {
                        let _ = execute_export_for_user(&pool_c, &config_c, &owner_id).await;
                        drop(running_export);
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_configurations_default_to_public_only() {
        assert!(default_config_dto().respect_public_visibility_only);

        let req: UpdateGitHubPagesConfigRequest = serde_json::from_value(serde_json::json!({
            "enabled": false,
            "repoUrl": "",
            "branch": "gh-pages",
            "authMethod": "pat",
            "imageMode": "full",
            "interactiveJs": true
        }))
        .unwrap();
        assert!(req.respect_public_visibility_only);
        assert_eq!(req.max_file_size_mib, None);
    }

    #[test]
    fn only_a_missing_or_changed_host_key_waits_for_the_user() {
        use super::git_runner::GitError;
        for (error, waits) in [
            (GitError::HostKeyNotConfirmed, true),
            (GitError::HostKeyChanged, true),
            // Cannot be confirmed
            (GitError::NotGitHub, false),
            (GitError::UntrustedServer, false),
            (GitError::AccessDenied, false),
        ] {
            let failure = ExportFailure::from(GitFailure::from(error));
            assert_eq!(
                matches!(failure, ExportFailure::NeedsHostKey(_)),
                waits,
                "{error}"
            );
        }
    }

    #[tokio::test]
    async fn a_panicking_export_fails_and_can_run_again() {
        let running = RunningExports::default();
        let export = running.start("alice").expect("first export");
        assert!(running.start("alice").is_none());
        assert!(running.start("bob").is_some());

        let result = fail_on_panic(async {
            if running.start("alice").is_none() {
                panic!("internal detail");
            }
            Ok(())
        })
        .await;
        let Err(ExportFailure::Failed(message)) = result else {
            panic!("a panic must be a failure");
        };
        assert!(!message.contains("internal detail"), "{message}");
        drop(export);
        assert!(running.start("alice").is_some());

        // Also when the task itself panics or is cancelled
        for cancel in [false, true] {
            let export = running.start("alice").expect("free again");
            let task = tokio::spawn(async move {
                let _export = export;
                if !cancel {
                    panic!("outside of the export");
                }
                std::future::pending::<()>().await;
            });
            if cancel {
                task.abort();
            }
            assert!(task.await.is_err());
        }
        assert!(running.start("alice").is_some());
    }
}
