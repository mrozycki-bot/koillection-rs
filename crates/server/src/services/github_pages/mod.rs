pub mod crypto;
pub mod git_publisher;
pub mod site_builder;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::Arc;
use std::time::Duration;

use chrono::{NaiveDateTime, Utc};
use koillection_shared::{
    GitHubPagesConfigDto, GitHubPagesExportStatsDto, GitHubPagesVisibilityCheckResponse,
    UpdateGitHubPagesConfigRequest, VisibilityWarningItemDto,
};
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use tokio::sync::mpsc;
use tokio::time::Instant;
use uuid::Uuid;

use crate::api::error::ApiError;
use crate::config::AppConfig;
use crate::services::github_pages::crypto::{decrypt_secret, encrypt_secret};
use crate::services::github_pages::git_publisher::{
    is_git_available, normalize_target_subdir, publish_site_to_git, test_git_connection,
    validate_branch_name, validate_repo_url, GitAuth, GitPublishOptions,
};
use crate::services::github_pages::site_builder::{
    build_static_site, ExportAlbum, ExportCollection, ExportDataset, ExportDatum, ExportItem,
    ExportPhoto, ExportTag, ExportWish, ExportWishlist, ImageMode, SiteBuildOptions,
};

#[derive(Debug, Clone)]
pub enum GitHubPagesJobMessage {
    ContentChanged { owner_id: String },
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
    pub last_export_status: Option<String>,
    pub last_export_at: Option<NaiveDateTime>,
    pub last_export_commit: Option<String>,
    pub last_export_error: Option<String>,
    pub last_export_stats: Option<Value>,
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

    pub fn to_dto(&self) -> GitHubPagesConfigDto {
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
        respect_public_visibility_only: false,
        image_mode: "full".to_string(),
        interactive_js: true,
        debounce_seconds: 30,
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
    pool: &PgPool,
    owner_id: &str,
) -> Result<Option<GitHubPagesConfigRow>, ApiError> {
    sqlx::query_as::<_, GitHubPagesConfigRow>(
        "SELECT id, owner_id, enabled, repo_url, branch, target_subdir, auth_method, \
         pat_token, ssh_private_key, ssh_public_key, site_title, custom_domain, \
         selected_collection_ids, selected_wishlist_ids, selected_album_ids, \
         respect_public_visibility_only, image_mode, interactive_js, debounce_seconds, \
         last_export_status, last_export_at, last_export_commit, last_export_error, last_export_stats \
         FROM koi_github_pages_config WHERE owner_id = $1",
    )
    .bind(owner_id)
    .fetch_optional(pool)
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
        sqlx::query(
            "UPDATE koi_github_pages_config SET \
             enabled = $1, repo_url = $2, branch = $3, target_subdir = $4, auth_method = $5, \
             pat_token = $6, ssh_private_key = $7, ssh_public_key = $8, site_title = $9, \
             custom_domain = $10, selected_collection_ids = $11, selected_wishlist_ids = $12, \
             selected_album_ids = $13, respect_public_visibility_only = $14, image_mode = $15, \
             interactive_js = $16, debounce_seconds = $17, updated_at = $18 \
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
             created_at, updated_at\
             ) VALUES (\
             $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21\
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

pub async fn test_user_connection(
    pool: &PgPool,
    app_secret: &str,
    owner_id: &str,
) -> Result<String, ApiError> {
    let row = get_config_row(pool, owner_id)
        .await?
        .ok_or_else(|| ApiError::bad_request("Save your GitHub Pages configuration first"))?;
    let auth = resolve_git_auth(&row, app_secret).map_err(ApiError::bad_request)?;
    test_git_connection(&row.repo_url, &auth)
        .await
        .map_err(ApiError::bad_request)
}

/// Checks the selected collections, wishlists, and albums (and their nested descendants)
/// for non-public visibility.
pub async fn check_visibility_warnings(
    pool: &PgPool,
    owner_id: &str,
    selected_collection_ids: &[String],
    selected_wishlist_ids: &[String],
    selected_album_ids: &[String],
    respect_public_visibility_only: bool,
) -> Result<GitHubPagesVisibilityCheckResponse, ApiError> {
    let mut warnings: Vec<VisibilityWarningItemDto> = Vec::new();
    let mut non_public_root_count = 0usize;
    let mut non_public_nested_count = 0usize;

    // 1. Collections subtree
    if !selected_collection_ids.is_empty() {
        let root_set: HashSet<&str> = selected_collection_ids.iter().map(String::as_str).collect();
        let all_cols: Vec<(String, Option<String>, String, String)> = sqlx::query_as(
            "SELECT id, parent_id, title, final_visibility FROM koi_collection WHERE owner_id = $1",
        )
        .bind(owner_id)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::internal(format!("DB error loading collections: {e}")))?;

        let included_col_ids = collect_subtree_ids(
            &all_cols
                .iter()
                .map(|(id, p, _, _)| {
                    (
                        id.trim().to_string(),
                        p.as_deref().map(|s| s.trim().to_string()),
                    )
                })
                .collect::<Vec<_>>(),
            selected_collection_ids,
        );

        for (id, _, title, vis) in &all_cols {
            let tid = id.trim();
            if !included_col_ids.contains(tid) || vis == "public" {
                continue;
            }
            let is_root = root_set.contains(tid);
            if is_root {
                non_public_root_count += 1;
                warnings.push(VisibilityWarningItemDto {
                    kind: "collection".to_string(),
                    id: tid.to_string(),
                    name: title.clone(),
                    visibility: vis.clone(),
                    is_root_selection: true,
                });
            } else if !respect_public_visibility_only {
                non_public_nested_count += 1;
                warnings.push(VisibilityWarningItemDto {
                    kind: "collection".to_string(),
                    id: tid.to_string(),
                    name: title.clone(),
                    visibility: vis.clone(),
                    is_root_selection: false,
                });
            }
        }

        if !respect_public_visibility_only && !included_col_ids.is_empty() {
            let items: Vec<(String, Option<String>, String, String)> = sqlx::query_as(
                "SELECT id, collection_id, name, final_visibility FROM koi_item WHERE owner_id = $1",
            )
            .bind(owner_id)
            .fetch_all(pool)
            .await
            .map_err(|e| ApiError::internal(format!("DB error loading items: {e}")))?;

            for (id, col_id, name, vis) in items {
                let cid = col_id.as_deref().map(str::trim).unwrap_or("");
                if included_col_ids.contains(cid) && vis != "public" {
                    non_public_nested_count += 1;
                    warnings.push(VisibilityWarningItemDto {
                        kind: "item".to_string(),
                        id: id.trim().to_string(),
                        name,
                        visibility: vis,
                        is_root_selection: false,
                    });
                }
            }
        }
    }

    // 2. Wishlists subtree
    if !selected_wishlist_ids.is_empty() {
        let root_set: HashSet<&str> = selected_wishlist_ids.iter().map(String::as_str).collect();
        let all_wls: Vec<(String, Option<String>, String, String)> = sqlx::query_as(
            "SELECT id, parent_id, name, final_visibility FROM koi_wishlist WHERE owner_id = $1",
        )
        .bind(owner_id)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::internal(format!("DB error loading wishlists: {e}")))?;

        let included_wl_ids = collect_subtree_ids(
            &all_wls
                .iter()
                .map(|(id, p, _, _)| {
                    (
                        id.trim().to_string(),
                        p.as_deref().map(|s| s.trim().to_string()),
                    )
                })
                .collect::<Vec<_>>(),
            selected_wishlist_ids,
        );

        for (id, _, name, vis) in &all_wls {
            let tid = id.trim();
            if !included_wl_ids.contains(tid) || vis == "public" {
                continue;
            }
            let is_root = root_set.contains(tid);
            if is_root {
                non_public_root_count += 1;
                warnings.push(VisibilityWarningItemDto {
                    kind: "wishlist".to_string(),
                    id: tid.to_string(),
                    name: name.clone(),
                    visibility: vis.clone(),
                    is_root_selection: true,
                });
            } else if !respect_public_visibility_only {
                non_public_nested_count += 1;
                warnings.push(VisibilityWarningItemDto {
                    kind: "wishlist".to_string(),
                    id: tid.to_string(),
                    name: name.clone(),
                    visibility: vis.clone(),
                    is_root_selection: false,
                });
            }
        }

        if !respect_public_visibility_only && !included_wl_ids.is_empty() {
            let wishes: Vec<(String, Option<String>, String, String)> = sqlx::query_as(
                "SELECT id, wishlist_id, name, final_visibility FROM koi_wish WHERE owner_id = $1",
            )
            .bind(owner_id)
            .fetch_all(pool)
            .await
            .map_err(|e| ApiError::internal(format!("DB error loading wishes: {e}")))?;

            for (id, wl_id, name, vis) in wishes {
                let wid = wl_id.as_deref().map(str::trim).unwrap_or("");
                if included_wl_ids.contains(wid) && vis != "public" {
                    non_public_nested_count += 1;
                    warnings.push(VisibilityWarningItemDto {
                        kind: "wish".to_string(),
                        id: id.trim().to_string(),
                        name,
                        visibility: vis,
                        is_root_selection: false,
                    });
                }
            }
        }
    }

    // 3. Albums subtree
    if !selected_album_ids.is_empty() {
        let root_set: HashSet<&str> = selected_album_ids.iter().map(String::as_str).collect();
        let all_albums: Vec<(String, Option<String>, String, String)> = sqlx::query_as(
            "SELECT id, parent_id, title, final_visibility FROM koi_album WHERE owner_id = $1",
        )
        .bind(owner_id)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::internal(format!("DB error loading albums: {e}")))?;

        let included_album_ids = collect_subtree_ids(
            &all_albums
                .iter()
                .map(|(id, p, _, _)| {
                    (
                        id.trim().to_string(),
                        p.as_deref().map(|s| s.trim().to_string()),
                    )
                })
                .collect::<Vec<_>>(),
            selected_album_ids,
        );

        for (id, _, title, vis) in &all_albums {
            let tid = id.trim();
            if !included_album_ids.contains(tid) || vis == "public" {
                continue;
            }
            let is_root = root_set.contains(tid);
            if is_root {
                non_public_root_count += 1;
                warnings.push(VisibilityWarningItemDto {
                    kind: "album".to_string(),
                    id: tid.to_string(),
                    name: title.clone(),
                    visibility: vis.clone(),
                    is_root_selection: true,
                });
            } else if !respect_public_visibility_only {
                non_public_nested_count += 1;
                warnings.push(VisibilityWarningItemDto {
                    kind: "album".to_string(),
                    id: tid.to_string(),
                    name: title.clone(),
                    visibility: vis.clone(),
                    is_root_selection: false,
                });
            }
        }

        if !respect_public_visibility_only && !included_album_ids.is_empty() {
            let photos: Vec<(String, Option<String>, String, String)> = sqlx::query_as(
                "SELECT id, album_id, title, final_visibility FROM koi_photo WHERE owner_id = $1",
            )
            .bind(owner_id)
            .fetch_all(pool)
            .await
            .map_err(|e| ApiError::internal(format!("DB error loading photos: {e}")))?;

            for (id, album_id, title, vis) in photos {
                let aid = album_id.as_deref().map(str::trim).unwrap_or("");
                if included_album_ids.contains(aid) && vis != "public" {
                    non_public_nested_count += 1;
                    warnings.push(VisibilityWarningItemDto {
                        kind: "photo".to_string(),
                        id: id.trim().to_string(),
                        name: title,
                        visibility: vis,
                        is_root_selection: false,
                    });
                }
            }
        }
    }

    // Cap the returned detail list to keep payloads tidy while keeping accurate counts
    warnings.truncate(100);

    Ok(GitHubPagesVisibilityCheckResponse {
        has_warnings: non_public_root_count > 0 || non_public_nested_count > 0,
        non_public_root_count,
        non_public_nested_count,
        warnings,
    })
}

fn collect_subtree_ids(
    nodes: &[(String, Option<String>)],
    selected_roots: &[String],
) -> HashSet<String> {
    let mut children_by_parent: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut existing: HashSet<&str> = HashSet::new();
    for (id, parent) in nodes {
        existing.insert(id.as_str());
        if let Some(ref pid) = parent {
            children_by_parent
                .entry(pid.as_str())
                .or_default()
                .push(id.as_str());
        }
    }

    let mut result: HashSet<String> = HashSet::new();
    let mut stack: Vec<&str> = selected_roots
        .iter()
        .map(|s| s.trim())
        .filter(|id| existing.contains(id))
        .collect();

    while let Some(curr) = stack.pop() {
        if !result.insert(curr.to_string()) {
            continue;
        }
        if let Some(children) = children_by_parent.get(curr) {
            for child in children {
                stack.push(*child);
            }
        }
    }
    result
}

/// Loads all selected entities (and their nested descendants) for static site generation.
async fn load_export_dataset(
    pool: &PgPool,
    owner_id: &str,
    row: &GitHubPagesConfigRow,
) -> Result<(ExportDataset, usize), String> {
    let public_only = row.respect_public_visibility_only;
    let mut skipped_non_public = 0usize;
    let mut dataset = ExportDataset::default();

    type ExportContainerRow = (
        String,
        Option<String>,
        String,
        String,
        Option<String>,
        String,
    );
    type ExportItemRow = (
        String,
        Option<String>,
        String,
        i32,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
    );
    type ExportDatumRow = (
        Option<String>,
        Option<String>,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
    );
    type ExportWishRow = (
        String,
        Option<String>,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
    );
    type ExportPhotoRow = (
        String,
        Option<String>,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<NaiveDateTime>,
        String,
    );

    // 1. Collections & Items
    let selected_cols = row.collection_ids();
    if !selected_cols.is_empty() {
        let all_cols: Vec<ExportContainerRow> = sqlx::query_as(
            "SELECT id, parent_id, title, color, image, final_visibility \
                 FROM koi_collection WHERE owner_id = $1 ORDER BY title ASC",
        )
        .bind(owner_id)
        .fetch_all(pool)
        .await
        .map_err(|e| format!("DB error loading collections: {e}"))?;

        let subtree = collect_subtree_ids(
            &all_cols
                .iter()
                .map(|(id, p, ..)| {
                    (
                        id.trim().to_string(),
                        p.as_deref().map(|s| s.trim().to_string()),
                    )
                })
                .collect::<Vec<_>>(),
            &selected_cols,
        );

        let mut kept_col_ids: HashSet<String> = HashSet::new();
        for (id, parent_id, title, color, image, vis) in all_cols {
            let tid = id.trim().to_string();
            if !subtree.contains(&tid) {
                continue;
            }
            if public_only && vis != "public" {
                skipped_non_public += 1;
                continue;
            }
            kept_col_ids.insert(tid.clone());
            dataset.collections.push(ExportCollection {
                id: tid,
                parent_id: parent_id.map(|s| s.trim().to_string()),
                title,
                color,
                image,
                data: vec![],
            });
        }

        // Compute top-level roots within the exported set
        dataset.root_collection_ids = dataset
            .collections
            .iter()
            .filter(|c| {
                c.parent_id
                    .as_deref()
                    .map(|p| !kept_col_ids.contains(p))
                    .unwrap_or(true)
            })
            .map(|c| c.id.clone())
            .collect();

        if !kept_col_ids.is_empty() {
            // Load items
            let item_rows: Vec<ExportItemRow> = sqlx::query_as(
                "SELECT id, collection_id, name, quantity, description, image, \
                 image_small_thumbnail, image_large_thumbnail, final_visibility \
                 FROM koi_item WHERE owner_id = $1 ORDER BY name ASC",
            )
            .bind(owner_id)
            .fetch_all(pool)
            .await
            .map_err(|e| format!("DB error loading items: {e}"))?;

            let mut kept_item_ids: HashSet<String> = HashSet::new();
            for (id, col_id, name, quantity, description, image, small, large, vis) in item_rows {
                let Some(cid) = col_id.map(|s| s.trim().to_string()) else {
                    continue;
                };
                if !kept_col_ids.contains(&cid) {
                    continue;
                }
                if public_only && vis != "public" {
                    skipped_non_public += 1;
                    continue;
                }
                let tid = id.trim().to_string();
                kept_item_ids.insert(tid.clone());
                dataset.items.push(ExportItem {
                    id: tid,
                    collection_id: cid,
                    name,
                    quantity,
                    description,
                    image,
                    image_small_thumbnail: small,
                    image_large_thumbnail: large,
                    tags: vec![],
                    data: vec![],
                    related_item_ids: vec![],
                });
            }

            // Load tags for exported items
            if !kept_item_ids.is_empty() {
                let tag_rows: Vec<(String, String, String, Option<String>, String)> =
                    sqlx::query_as(
                        "SELECT it.item_id, t.id, t.label, tc.color, t.visibility \
                         FROM koi_item_tag it \
                         INNER JOIN koi_tag t ON t.id = it.tag_id \
                         LEFT JOIN koi_tag_category tc ON tc.id = t.category_id \
                         WHERE t.owner_id = $1 ORDER BY t.label ASC",
                    )
                    .bind(owner_id)
                    .fetch_all(pool)
                    .await
                    .map_err(|e| format!("DB error loading tags: {e}"))?;

                let mut tags_by_item: HashMap<String, Vec<ExportTag>> = HashMap::new();
                for (item_id, tag_id, label, color, vis) in tag_rows {
                    let iid = item_id.trim().to_string();
                    if !kept_item_ids.contains(&iid) {
                        continue;
                    }
                    if public_only && vis != "public" {
                        continue;
                    }
                    tags_by_item.entry(iid).or_default().push(ExportTag {
                        id: tag_id.trim().to_string(),
                        label,
                        color,
                    });
                }

                // Load related items
                let rel_rows: Vec<(String, String)> = sqlx::query_as(
                    "SELECT r.item_id, r.related_item_id \
                     FROM koi_item_related_item r \
                     INNER JOIN koi_item i ON i.id = r.item_id \
                     WHERE i.owner_id = $1",
                )
                .bind(owner_id)
                .fetch_all(pool)
                .await
                .map_err(|e| format!("DB error loading related items: {e}"))?;

                let mut rel_by_item: HashMap<String, Vec<String>> = HashMap::new();
                for (iid, rid) in rel_rows {
                    let i_trim = iid.trim().to_string();
                    let r_trim = rid.trim().to_string();
                    if kept_item_ids.contains(&i_trim) && kept_item_ids.contains(&r_trim) {
                        rel_by_item.entry(i_trim).or_default().push(r_trim);
                    }
                }

                for item in &mut dataset.items {
                    if let Some(tags) = tags_by_item.remove(&item.id) {
                        item.tags = tags;
                    }
                    if let Some(rels) = rel_by_item.remove(&item.id) {
                        item.related_item_ids = rels;
                    }
                }
            }

            // Load custom data (collection data & item data)
            let datum_rows: Vec<ExportDatumRow> = sqlx::query_as(
                "SELECT item_id, collection_id, type, label, value, currency, image, \
                 image_small_thumbnail, image_large_thumbnail, file, original_filename, final_visibility \
                 FROM koi_datum WHERE owner_id = $1 ORDER BY position ASC NULLS LAST, created_at ASC",
            )
            .bind(owner_id)
            .fetch_all(pool)
            .await
            .map_err(|e| format!("DB error loading datum rows: {e}"))?;

            let mut data_by_col: HashMap<String, Vec<ExportDatum>> = HashMap::new();
            let mut data_by_item: HashMap<String, Vec<ExportDatum>> = HashMap::new();
            for (
                item_id,
                col_id,
                datum_type,
                label,
                value,
                currency,
                image,
                small,
                large,
                file,
                orig,
                vis,
            ) in datum_rows
            {
                if public_only && vis != "public" {
                    continue;
                }
                let datum = ExportDatum {
                    datum_type,
                    label,
                    value,
                    currency,
                    image,
                    image_small_thumbnail: small,
                    image_large_thumbnail: large,
                    file,
                    original_filename: orig,
                };
                if let Some(iid) = item_id.map(|s| s.trim().to_string()) {
                    if kept_item_ids.contains(&iid) {
                        data_by_item.entry(iid).or_default().push(datum);
                    }
                } else if let Some(cid) = col_id.map(|s| s.trim().to_string()) {
                    if kept_col_ids.contains(&cid) {
                        data_by_col.entry(cid).or_default().push(datum);
                    }
                }
            }

            for col in &mut dataset.collections {
                if let Some(d) = data_by_col.remove(&col.id) {
                    col.data = d;
                }
            }
            for item in &mut dataset.items {
                if let Some(d) = data_by_item.remove(&item.id) {
                    item.data = d;
                }
            }
        }
    }

    // 2. Wishlists & Wishes
    let selected_wls = row.wishlist_ids();
    if !selected_wls.is_empty() {
        let all_wls: Vec<ExportContainerRow> = sqlx::query_as(
            "SELECT id, parent_id, name, color, image, final_visibility \
                 FROM koi_wishlist WHERE owner_id = $1 ORDER BY name ASC",
        )
        .bind(owner_id)
        .fetch_all(pool)
        .await
        .map_err(|e| format!("DB error loading wishlists: {e}"))?;

        let subtree = collect_subtree_ids(
            &all_wls
                .iter()
                .map(|(id, p, ..)| {
                    (
                        id.trim().to_string(),
                        p.as_deref().map(|s| s.trim().to_string()),
                    )
                })
                .collect::<Vec<_>>(),
            &selected_wls,
        );

        let mut kept_wl_ids: HashSet<String> = HashSet::new();
        for (id, parent_id, name, color, image, vis) in all_wls {
            let tid = id.trim().to_string();
            if !subtree.contains(&tid) {
                continue;
            }
            if public_only && vis != "public" {
                skipped_non_public += 1;
                continue;
            }
            kept_wl_ids.insert(tid.clone());
            dataset.wishlists.push(ExportWishlist {
                id: tid,
                parent_id: parent_id.map(|s| s.trim().to_string()),
                name,
                color,
                image,
            });
        }

        dataset.root_wishlist_ids = dataset
            .wishlists
            .iter()
            .filter(|w| {
                w.parent_id
                    .as_deref()
                    .map(|p| !kept_wl_ids.contains(p))
                    .unwrap_or(true)
            })
            .map(|w| w.id.clone())
            .collect();

        if !kept_wl_ids.is_empty() {
            let wish_rows: Vec<ExportWishRow> = sqlx::query_as(
                "SELECT id, wishlist_id, name, url, price, currency, comment, image, \
                 image_small_thumbnail, final_visibility \
                 FROM koi_wish WHERE owner_id = $1 ORDER BY position ASC, name ASC",
            )
            .bind(owner_id)
            .fetch_all(pool)
            .await
            .map_err(|e| format!("DB error loading wishes: {e}"))?;

            for (id, wl_id, name, url, price, currency, comment, image, small, vis) in wish_rows {
                let Some(wid) = wl_id.map(|s| s.trim().to_string()) else {
                    continue;
                };
                if !kept_wl_ids.contains(&wid) {
                    continue;
                }
                if public_only && vis != "public" {
                    skipped_non_public += 1;
                    continue;
                }
                dataset.wishes.push(ExportWish {
                    id: id.trim().to_string(),
                    wishlist_id: wid,
                    name,
                    url,
                    price,
                    currency,
                    comment,
                    image,
                    image_small_thumbnail: small,
                });
            }
        }
    }

    // 3. Albums & Photos
    let selected_albums = row.album_ids();
    if !selected_albums.is_empty() {
        let all_albums: Vec<ExportContainerRow> = sqlx::query_as(
            "SELECT id, parent_id, title, color, image, final_visibility \
                 FROM koi_album WHERE owner_id = $1 ORDER BY title ASC",
        )
        .bind(owner_id)
        .fetch_all(pool)
        .await
        .map_err(|e| format!("DB error loading albums: {e}"))?;

        let subtree = collect_subtree_ids(
            &all_albums
                .iter()
                .map(|(id, p, ..)| {
                    (
                        id.trim().to_string(),
                        p.as_deref().map(|s| s.trim().to_string()),
                    )
                })
                .collect::<Vec<_>>(),
            &selected_albums,
        );

        let mut kept_album_ids: HashSet<String> = HashSet::new();
        for (id, parent_id, title, color, image, vis) in all_albums {
            let tid = id.trim().to_string();
            if !subtree.contains(&tid) {
                continue;
            }
            if public_only && vis != "public" {
                skipped_non_public += 1;
                continue;
            }
            kept_album_ids.insert(tid.clone());
            dataset.albums.push(ExportAlbum {
                id: tid,
                parent_id: parent_id.map(|s| s.trim().to_string()),
                title,
                color,
                image,
            });
        }

        dataset.root_album_ids = dataset
            .albums
            .iter()
            .filter(|a| {
                a.parent_id
                    .as_deref()
                    .map(|p| !kept_album_ids.contains(p))
                    .unwrap_or(true)
            })
            .map(|a| a.id.clone())
            .collect();

        if !kept_album_ids.is_empty() {
            let photo_rows: Vec<ExportPhotoRow> = sqlx::query_as(
                "SELECT id, album_id, title, comment, place, image, image_small_thumbnail, \
                 taken_at, final_visibility \
                 FROM koi_photo WHERE owner_id = $1 ORDER BY taken_at DESC NULLS LAST, title ASC",
            )
            .bind(owner_id)
            .fetch_all(pool)
            .await
            .map_err(|e| format!("DB error loading photos: {e}"))?;

            for (id, album_id, title, comment, place, image, small, taken_at, vis) in photo_rows {
                let Some(aid) = album_id.map(|s| s.trim().to_string()) else {
                    continue;
                };
                if !kept_album_ids.contains(&aid) {
                    continue;
                }
                if public_only && vis != "public" {
                    skipped_non_public += 1;
                    continue;
                }
                dataset.photos.push(ExportPhoto {
                    id: id.trim().to_string(),
                    album_id: aid,
                    title,
                    comment,
                    place,
                    image,
                    image_small_thumbnail: small,
                    taken_at,
                });
            }
        }
    }

    Ok((dataset, skipped_non_public))
}

/// Runs a full static site build and git push for `owner_id`, updating DB status columns.
pub async fn execute_export_for_user(
    pool: &PgPool,
    config: &AppConfig,
    owner_id: &str,
) -> Result<(), String> {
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

    let run_result = async {
        let auth = resolve_git_auth(&row, &config.app_secret)?;

        let username: String = sqlx::query_scalar("SELECT username FROM koi_user WHERE id = $1")
            .bind(owner_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| format!("Failed to load user: {e}"))?
            .unwrap_or_else(|| "Koillection".to_string());

        let (dataset, skipped_non_public) = load_export_dataset(pool, owner_id, &row).await?;

        let site_dir = std::env::temp_dir().join(format!("koillection-gh-site-{}", Uuid::now_v7()));
        fs::create_dir_all(&site_dir)
            .map_err(|e| format!("Failed to create temporary site directory: {e}"))?;

        let build_opts = SiteBuildOptions {
            site_title: row.site_title.clone(),
            username,
            custom_domain: row.custom_domain.clone(),
            image_mode: ImageMode::from_str_lossy(&row.image_mode),
            interactive_js: row.interactive_js,
            skipped_non_public,
        };

        let uploads_dir = config.uploads_dir.clone();
        let site_dir_clone = site_dir.clone();
        let stats = tokio::task::spawn_blocking(move || {
            build_static_site(&dataset, &uploads_dir, &site_dir_clone, &build_opts)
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
        };

        let publish_res = publish_site_to_git(&site_dir, &publish_opts).await;
        let _ = fs::remove_dir_all(&site_dir);
        let publish_res = publish_res?;

        Ok::<(GitHubPagesExportStatsDto, String), String>((stats, publish_res.commit_sha))
    }
    .await;

    let now = Utc::now().naive_utc();
    match run_result {
        Ok((stats, commit_sha)) => {
            let stats_json = serde_json::to_value(&stats).ok();
            let _ = sqlx::query(
                "UPDATE koi_github_pages_config SET \
                 last_export_status = 'success', last_export_at = $1, \
                 last_export_commit = $2, last_export_error = NULL, last_export_stats = $3 \
                 WHERE id = $4",
            )
            .bind(now)
            .bind(&commit_sha)
            .bind(&stats_json)
            .bind(&row.id)
            .execute(pool)
            .await;

            tracing::info!(
                owner_id = %owner_id,
                commit = %commit_sha,
                collections = stats.collections,
                items = stats.items,
                "GitHub Pages export succeeded"
            );
            Ok(())
        }
        Err(err) => {
            let _ = sqlx::query(
                "UPDATE koi_github_pages_config SET \
                 last_export_status = 'error', last_export_at = $1, last_export_error = $2 \
                 WHERE id = $3",
            )
            .bind(now)
            .bind(&err)
            .bind(&row.id)
            .execute(pool)
            .await;

            tracing::warn!(owner_id = %owner_id, error = %err, "GitHub Pages export failed");
            Err(err)
        }
    }
}

/// Non-blocking helper to notify the GitHub Pages worker that a user's content changed.
pub fn notify_content_changed(tx: &mpsc::Sender<GitHubPagesJobMessage>, owner_id: &str) {
    let _ = tx.try_send(GitHubPagesJobMessage::ContentChanged {
        owner_id: owner_id.trim().to_string(),
    });
}

/// Background worker that debounces per-user content changes and executes GitHub Pages exports.
pub async fn run_github_pages_worker(
    pool: PgPool,
    config: Arc<AppConfig>,
    mut rx: mpsc::Receiver<GitHubPagesJobMessage>,
) {
    let mut pending: HashMap<String, Instant> = HashMap::new();
    let in_flight: Arc<tokio::sync::Mutex<HashSet<String>>> =
        Arc::new(tokio::sync::Mutex::new(HashSet::new()));
    let mut tick = tokio::time::interval(Duration::from_secs(2));

    loop {
        tokio::select! {
            maybe_msg = rx.recv() => {
                let Some(msg) = maybe_msg else {
                    break;
                };
                match msg {
                    GitHubPagesJobMessage::ContentChanged { owner_id } => {
                        if let Ok(Some((enabled, repo_url, debounce_secs))) = sqlx::query_as::<_, (bool, String, i32)>(
                            "SELECT enabled, repo_url, debounce_seconds FROM koi_github_pages_config WHERE owner_id = $1",
                        )
                        .bind(&owner_id)
                        .fetch_optional(&pool)
                        .await
                        {
                            if enabled && !repo_url.trim().is_empty() {
                                let delay = Duration::from_secs(debounce_secs.clamp(5, 3600) as u64);
                                pending.insert(owner_id, Instant::now() + delay);
                            }
                        }
                    }
                    GitHubPagesJobMessage::ManualExport { owner_id } => {
                        pending.insert(owner_id, Instant::now());
                    }
                }
            }
            _ = tick.tick() => {
                let now = Instant::now();
                let due: Vec<String> = pending
                    .iter()
                    .filter(|(_, deadline)| **deadline <= now)
                    .map(|(owner_id, _)| owner_id.clone())
                    .collect();

                for owner_id in due {
                    let mut guard = in_flight.lock().await;
                    if guard.contains(&owner_id) {
                        // Already exporting this user; keep pending so it re-runs right after
                        continue;
                    }
                    guard.insert(owner_id.clone());
                    drop(guard);

                    pending.remove(&owner_id);

                    let pool_c = pool.clone();
                    let config_c = Arc::clone(&config);
                    let in_flight_c = Arc::clone(&in_flight);
                    tokio::spawn(async move {
                        let _ = execute_export_for_user(&pool_c, &config_c, &owner_id).await;
                        in_flight_c.lock().await.remove(&owner_id);
                    });
                }
            }
        }
    }
}
