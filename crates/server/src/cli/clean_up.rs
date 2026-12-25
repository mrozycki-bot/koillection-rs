use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;
use sqlx::PgPool;

use crate::services::configuration::{parse_logo_paths, CONFIG_APP_LOGO};
use crate::services::upload::IMPORT_DRAFTS_DIR;

#[derive(Debug, Clone, Default)]
pub struct CleanUpReport {
    pub db_referenced_count: usize,
    pub disk_scanned_count: usize,
    pub orphaned_files: Vec<PathBuf>,
    pub deleted_count: usize,
}

/// SQL query collecting every file/image/video/avatar column across all Koillection tables.
/// Explicitly includes `koi_datum.video` in addition to all image, thumbnail, file, and avatar columns.
pub const REFERENCED_UPLOAD_COLUMNS_SQL: &str = "\
    SELECT image AS path FROM koi_collection WHERE image IS NOT NULL \
    UNION \
    SELECT image AS path FROM koi_album WHERE image IS NOT NULL \
    UNION \
    SELECT image AS path FROM koi_wishlist WHERE image IS NOT NULL \
    UNION \
    SELECT avatar AS path FROM koi_user WHERE avatar IS NOT NULL \
    UNION \
    SELECT image AS path FROM koi_tag WHERE image IS NOT NULL \
    UNION \
    SELECT image_small_thumbnail AS path FROM koi_tag WHERE image_small_thumbnail IS NOT NULL \
    UNION \
    SELECT image AS path FROM koi_photo WHERE image IS NOT NULL \
    UNION \
    SELECT image_small_thumbnail AS path FROM koi_photo WHERE image_small_thumbnail IS NOT NULL \
    UNION \
    SELECT image AS path FROM koi_item WHERE image IS NOT NULL \
    UNION \
    SELECT image_small_thumbnail AS path FROM koi_item WHERE image_small_thumbnail IS NOT NULL \
    UNION \
    SELECT image_large_thumbnail AS path FROM koi_item WHERE image_large_thumbnail IS NOT NULL \
    UNION \
    SELECT image AS path FROM koi_datum WHERE image IS NOT NULL \
    UNION \
    SELECT image_small_thumbnail AS path FROM koi_datum WHERE image_small_thumbnail IS NOT NULL \
    UNION \
    SELECT image_large_thumbnail AS path FROM koi_datum WHERE image_large_thumbnail IS NOT NULL \
    UNION \
    SELECT file AS path FROM koi_datum WHERE file IS NOT NULL \
    UNION \
    SELECT video AS path FROM koi_datum WHERE video IS NOT NULL \
    UNION \
    SELECT image AS path FROM koi_wish WHERE image IS NOT NULL \
    UNION \
    SELECT image_small_thumbnail AS path FROM koi_wish WHERE image_small_thumbnail IS NOT NULL";

/// Normalizes a relative upload path to canonical `uploads/...` forward-slash form.
pub fn normalize_upload_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim().replace('\\', "/");
    let stripped = trimmed.trim_start_matches('/');
    if stripped.is_empty() {
        return None;
    }
    if stripped.starts_with("uploads/") {
        Some(stripped.to_string())
    } else {
        Some(format!("uploads/{stripped}"))
    }
}

/// Combines raw DB column paths and the optional `koi_configuration` `app-logo` JSON value
/// into a canonical set of referenced `uploads/...` paths.
pub fn collect_referenced_paths(
    db_column_paths: impl IntoIterator<Item = String>,
    app_logo_raw: Option<&str>,
) -> HashSet<String> {
    let mut referenced = HashSet::new();

    for raw in db_column_paths {
        if let Some(norm) = normalize_upload_path(&raw) {
            referenced.insert(norm);
        }
    }

    if let Some(logo_map) = parse_logo_paths(app_logo_raw) {
        for path in logo_map.into_values() {
            if let Some(norm) = normalize_upload_path(&path) {
                referenced.insert(norm);
            }
        }
    }

    referenced
}

/// Walks `uploads_dir` recursively and returns `(total_files_scanned, orphaned_disk_paths)`.
/// Skips `.gitkeep` and `.import_drafts/` (active temporary import drafts).
pub fn find_orphaned_files(
    uploads_dir: &Path,
    referenced: &HashSet<String>,
) -> anyhow::Result<(usize, Vec<PathBuf>)> {
    if !uploads_dir.is_dir() {
        return Ok((0, Vec::new()));
    }

    let mut scanned = 0usize;
    let mut orphaned = Vec::new();
    walk_uploads(
        uploads_dir,
        uploads_dir,
        referenced,
        &mut scanned,
        &mut orphaned,
    )?;
    orphaned.sort();
    Ok((scanned, orphaned))
}

fn walk_uploads(
    root: &Path,
    current: &Path,
    referenced: &HashSet<String>,
    scanned: &mut usize,
    orphaned: &mut Vec<PathBuf>,
) -> anyhow::Result<()> {
    let entries = fs::read_dir(current)
        .with_context(|| format!("Failed to read directory {}", current.display()))?;

    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let file_name = entry.file_name();
        let name_str = file_name.to_string_lossy();

        if path.is_dir() {
            // Skip active temporary import drafts (managed by the hourly draft cleanup task)
            if name_str == IMPORT_DRAFTS_DIR {
                continue;
            }
            walk_uploads(root, &path, referenced, scanned, orphaned)?;
        } else {
            if name_str == ".gitkeep" {
                continue;
            }
            *scanned += 1;
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let canonical = format!("uploads/{}", rel.trim_start_matches('/'));
            if !referenced.contains(&canonical) {
                orphaned.push(path);
            }
        }
    }

    Ok(())
}

/// Removes orphaned files in `uploads_dir` that are not referenced in the database.
pub async fn run_clean_up(
    pool: &PgPool,
    uploads_dir: &Path,
    dry_run: bool,
) -> anyhow::Result<CleanUpReport> {
    let db_paths: Vec<String> = sqlx::query_scalar(REFERENCED_UPLOAD_COLUMNS_SQL)
        .fetch_all(pool)
        .await
        .context("Failed to query referenced upload paths from database")?;

    let app_logo_raw: Option<String> =
        sqlx::query_scalar("SELECT value FROM koi_configuration WHERE label = $1")
            .bind(CONFIG_APP_LOGO)
            .fetch_optional(pool)
            .await
            .context("Failed to query app-logo from koi_configuration")?
            .flatten();

    let referenced = collect_referenced_paths(db_paths, app_logo_raw.as_deref());
    let (scanned, orphaned) = find_orphaned_files(uploads_dir, &referenced)?;

    let mut deleted_count = 0usize;
    if !dry_run {
        for path in &orphaned {
            if path.exists() {
                fs::remove_file(path).with_context(|| {
                    format!("Failed to delete orphaned file {}", path.display())
                })?;
                deleted_count += 1;
            }
        }
    }

    Ok(CleanUpReport {
        db_referenced_count: referenced.len(),
        disk_scanned_count: scanned,
        orphaned_files: orphaned,
        deleted_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn sql_query_includes_datum_video_and_all_upload_columns() {
        assert!(REFERENCED_UPLOAD_COLUMNS_SQL.contains("SELECT video AS path FROM koi_datum"));
        assert!(REFERENCED_UPLOAD_COLUMNS_SQL.contains("SELECT file AS path FROM koi_datum"));
        assert!(REFERENCED_UPLOAD_COLUMNS_SQL.contains("SELECT avatar AS path FROM koi_user"));
        assert!(REFERENCED_UPLOAD_COLUMNS_SQL.contains("koi_collection"));
        assert!(REFERENCED_UPLOAD_COLUMNS_SQL.contains("koi_item"));
        assert!(REFERENCED_UPLOAD_COLUMNS_SQL.contains("koi_tag"));
        assert!(REFERENCED_UPLOAD_COLUMNS_SQL.contains("koi_wishlist"));
        assert!(REFERENCED_UPLOAD_COLUMNS_SQL.contains("koi_wish"));
        assert!(REFERENCED_UPLOAD_COLUMNS_SQL.contains("koi_album"));
        assert!(REFERENCED_UPLOAD_COLUMNS_SQL.contains("koi_photo"));
    }

    #[test]
    fn protects_videos_avatars_files_and_app_logo_branding_while_deleting_orphans() {
        let dir = tempdir().unwrap();
        let uploads = dir.path();

        // Create referenced files on disk
        let user_dir = uploads.join("user-1");
        let branding_dir = uploads.join("branding");
        let drafts_dir = uploads.join(IMPORT_DRAFTS_DIR);
        fs::create_dir_all(&user_dir).unwrap();
        fs::create_dir_all(&branding_dir).unwrap();
        fs::create_dir_all(&drafts_dir).unwrap();

        let item_img = user_dir.join("item123.png");
        let datum_video = user_dir.join("clip456.mp4");
        let datum_file = user_dir.join("manual.pdf");
        let avatar = user_dir.join("avatar.webp");
        let logo_orig = branding_dir.join("logo789.png");
        let logo_192 = branding_dir.join("logo789_192.png");
        let gitkeep = uploads.join(".gitkeep");
        let draft_file = drafts_dir.join("temp.csv");

        // Create orphaned files on disk
        let orphan_user = user_dir.join("orphan_old.jpg");
        let orphan_branding = branding_dir.join("stale_logo.png");

        for p in [
            &item_img,
            &datum_video,
            &datum_file,
            &avatar,
            &logo_orig,
            &logo_192,
            &gitkeep,
            &draft_file,
            &orphan_user,
            &orphan_branding,
        ] {
            fs::write(p, b"test-data").unwrap();
        }

        let db_paths = vec![
            "uploads/user-1/item123.png".to_string(),
            "uploads/user-1/clip456.mp4".to_string(),
            "uploads/user-1/manual.pdf".to_string(),
            "/uploads/user-1/avatar.webp".to_string(), // leading slash normalized
        ];
        let app_logo_json = r#"{"original":"uploads/branding/logo789.png","192":"uploads/branding/logo789_192.png"}"#;

        let referenced = collect_referenced_paths(db_paths, Some(app_logo_json));
        assert!(referenced.contains("uploads/user-1/clip456.mp4"));
        assert!(referenced.contains("uploads/user-1/avatar.webp"));
        assert!(referenced.contains("uploads/branding/logo789.png"));
        assert!(referenced.contains("uploads/branding/logo789_192.png"));

        let (scanned, orphaned) = find_orphaned_files(uploads, &referenced).unwrap();
        // 8 non-gitkeep, non-draft files scanned
        assert_eq!(scanned, 8);
        assert_eq!(orphaned.len(), 2);
        assert!(orphaned.contains(&orphan_user));
        assert!(orphaned.contains(&orphan_branding));

        // Verify referenced files are NOT in orphaned list
        assert!(!orphaned.contains(&datum_video));
        assert!(!orphaned.contains(&datum_file));
        assert!(!orphaned.contains(&avatar));
        assert!(!orphaned.contains(&logo_orig));
        assert!(!orphaned.contains(&logo_192));
        assert!(!orphaned.contains(&gitkeep));
        assert!(!orphaned.contains(&draft_file));
    }
}
