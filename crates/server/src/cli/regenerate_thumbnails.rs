use std::fs;
use std::path::Path;

use anyhow::Context;
use sqlx::PgPool;

use crate::services::configuration::CONFIG_THUMBNAILS_FORMAT;
use crate::services::upload::{
    apply_exif_orientation, generate_thumbnail_file, read_exif_orientation, resolve_output_format,
    resolve_upload_disk_path, unlink_upload,
};

#[derive(Debug, Clone, Copy, Default)]
pub struct RegenerateThumbnailsReport {
    pub processed: usize,
    pub updated: usize,
    pub skipped_missing: usize,
    pub skipped_invalid: usize,
}

#[derive(Debug, sqlx::FromRow)]
struct DualThumbRow {
    id: String,
    owner_id: Option<String>,
    image: String,
    image_small_thumbnail: Option<String>,
    image_large_thumbnail: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct SmallThumbRow {
    id: String,
    owner_id: Option<String>,
    image: String,
    image_small_thumbnail: Option<String>,
}

/// Regenerates `_small` (300px) and `_large` (600px) thumbnails in the currently configured
/// `thumbnails-format` across all thumbnail-bearing entities (`koi_item`, `koi_datum`, `koi_tag`,
/// `koi_wish`, `koi_photo`), updating DB columns and removing stale thumbnail files.
///
/// Note: `koi_collection`, `koi_wishlist`, and `koi_album` store only 200x200 cropped `image`
/// covers with no separate thumbnail columns in the Koillection schema.
pub async fn run_regenerate_thumbnails(
    pool: &PgPool,
    uploads_dir: &Path,
) -> anyhow::Result<RegenerateThumbnailsReport> {
    let configured_format: Option<String> =
        sqlx::query_scalar("SELECT value FROM koi_configuration WHERE label = $1")
            .bind(CONFIG_THUMBNAILS_FORMAT)
            .fetch_optional(pool)
            .await
            .context("Failed to read thumbnails-format configuration")?
            .flatten()
            .map(|v: String| v.trim().to_string())
            .filter(|v| !v.is_empty());

    let mut report = RegenerateThumbnailsReport::default();

    for table in ["koi_item", "koi_datum"] {
        let query = format!(
            "SELECT id, owner_id, image, image_small_thumbnail, image_large_thumbnail \
             FROM {table} WHERE image IS NOT NULL"
        );
        let rows = sqlx::query_as::<_, DualThumbRow>(&query)
            .fetch_all(pool)
            .await
            .with_context(|| format!("Failed to query {table} images"))?;

        for row in rows {
            report.processed += 1;
            let Some((new_small, new_large)) = regenerate_for_image(
                uploads_dir,
                &row.image,
                row.owner_id.as_deref(),
                configured_format.as_deref(),
                true,
                &mut report,
            )?
            else {
                continue;
            };

            let update_sql = format!(
                "UPDATE {table} SET image_small_thumbnail = $1, image_large_thumbnail = $2 WHERE id = $3"
            );
            sqlx::query(&update_sql)
                .bind(&new_small)
                .bind(&new_large)
                .bind(&row.id)
                .execute(pool)
                .await
                .with_context(|| format!("Failed to update {table} thumbnails for {}", row.id))?;

            if row.image_small_thumbnail.as_deref() != new_small.as_deref() {
                unlink_upload(uploads_dir, row.image_small_thumbnail.as_deref());
            }
            if row.image_large_thumbnail.as_deref() != new_large.as_deref() {
                unlink_upload(uploads_dir, row.image_large_thumbnail.as_deref());
            }

            report.updated += 1;
        }
    }

    for table in ["koi_tag", "koi_wish", "koi_photo"] {
        let query = format!(
            "SELECT id, owner_id, image, image_small_thumbnail \
             FROM {table} WHERE image IS NOT NULL"
        );
        let rows = sqlx::query_as::<_, SmallThumbRow>(&query)
            .fetch_all(pool)
            .await
            .with_context(|| format!("Failed to query {table} images"))?;

        for row in rows {
            report.processed += 1;
            let Some((new_small, _)) = regenerate_for_image(
                uploads_dir,
                &row.image,
                row.owner_id.as_deref(),
                configured_format.as_deref(),
                false,
                &mut report,
            )?
            else {
                continue;
            };

            let update_sql = format!("UPDATE {table} SET image_small_thumbnail = $1 WHERE id = $2");
            sqlx::query(&update_sql)
                .bind(&new_small)
                .bind(&row.id)
                .execute(pool)
                .await
                .with_context(|| format!("Failed to update {table} thumbnail for {}", row.id))?;

            if row.image_small_thumbnail.as_deref() != new_small.as_deref() {
                unlink_upload(uploads_dir, row.image_small_thumbnail.as_deref());
            }

            report.updated += 1;
        }
    }

    Ok(report)
}

fn regenerate_for_image(
    uploads_dir: &Path,
    image_rel: &str,
    owner_id: Option<&str>,
    configured_format: Option<&str>,
    include_large: bool,
    report: &mut RegenerateThumbnailsReport,
) -> anyhow::Result<Option<(Option<String>, Option<String>)>> {
    let disk_path = resolve_upload_disk_path(uploads_dir, image_rel);
    if !disk_path.is_file() {
        tracing::warn!(path = %image_rel, "Original image missing on disk; skipping");
        report.skipped_missing += 1;
        return Ok(None);
    }

    let bytes = match fs::read(&disk_path) {
        Ok(b) => b,
        Err(err) => {
            tracing::warn!(path = %image_rel, error = %err, "Failed to read image; skipping");
            report.skipped_invalid += 1;
            return Ok(None);
        }
    };

    let orientation = read_exif_orientation(&bytes);
    let decoded = match image::load_from_memory(&bytes) {
        Ok(img) => img,
        Err(err) => {
            tracing::warn!(path = %image_rel, error = %err, "Failed to decode image; skipping");
            report.skipped_invalid += 1;
            return Ok(None);
        }
    };
    let oriented = apply_exif_orientation(decoded, orientation);

    let stem = disk_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("image");
    let orig_ext = disk_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("webp");

    let target_fmt_str = configured_format.unwrap_or(orig_ext);
    let (thumb_format, thumb_ext) = resolve_output_format(target_fmt_str);

    // Derive subdir from the existing image path (e.g. uploads/{user_id}/file.png -> {user_id})
    let subdir = derive_upload_subdir(image_rel, owner_id);
    let target_dir = if subdir.is_empty() {
        uploads_dir.to_path_buf()
    } else {
        uploads_dir.join(&subdir)
    };
    fs::create_dir_all(&target_dir)
        .with_context(|| format!("Failed to create directory {}", target_dir.display()))?;

    let small_name = format!("{stem}_small.{thumb_ext}");
    let new_small = generate_thumbnail_file(
        &oriented,
        bytes.len(),
        &target_dir,
        &subdir,
        &small_name,
        300,
        thumb_format,
    )
    .map_err(|err| anyhow::anyhow!("Failed to generate small thumbnail: {}", err.detail))?;

    let new_large = if include_large {
        let large_name = format!("{stem}_large.{thumb_ext}");
        generate_thumbnail_file(
            &oriented,
            bytes.len(),
            &target_dir,
            &subdir,
            &large_name,
            600,
            thumb_format,
        )
        .map_err(|err| anyhow::anyhow!("Failed to generate large thumbnail: {}", err.detail))?
    } else {
        None
    };

    Ok(Some((new_small, new_large)))
}

fn derive_upload_subdir(image_rel: &str, owner_id: Option<&str>) -> String {
    let trimmed = image_rel
        .trim_start_matches('/')
        .strip_prefix("uploads/")
        .unwrap_or(image_rel.trim_start_matches('/'));
    if let Some((dir, _)) = trimmed.rsplit_once('/') {
        if !dir.is_empty() {
            return dir.to_string();
        }
    }
    owner_id.map(|s| s.trim().to_string()).unwrap_or_default()
}
