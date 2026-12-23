use std::collections::HashMap;

use axum::extract::State;
use axum::response::IntoResponse;
use http::header::CONTENT_TYPE;
use http::StatusCode;

use crate::api::error::ApiError;
use crate::services::configuration::CONFIG_ENABLE_METRICS;
use crate::services::metrics::{
    format_prometheus_metrics, is_metrics_enabled, MetricsSnapshot, UserMetricsRow,
};
use crate::services::upload::user_used_disk_space;
use crate::state::AppState;

/// `GET /api/metrics` (PUBLIC route — no JWT required).
/// Returns `404 Not Found` when `enable-metrics != '1'` (matching Legacy `AccessDeniedListener`),
/// and `200 OK` with `Content-Type: text/plain` when enabled.
pub async fn get_metrics(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    let enabled_val: Option<String> =
        sqlx::query_scalar("SELECT value FROM koi_configuration WHERE label = $1")
            .bind(CONFIG_ENABLE_METRICS)
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();

    if !is_metrics_enabled(enabled_val.as_deref()) {
        return Err(ApiError::not_found("Not Found"));
    }

    let users: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT id, username, disk_space_allowed FROM koi_user ORDER BY username ASC, id ASC",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let collections = count_by_owner(&state, "koi_collection").await?;
    let items = count_by_owner(&state, "koi_item").await?;
    let data = count_by_owner(&state, "koi_datum").await?;
    let tags = count_by_owner(&state, "koi_tag").await?;
    let tag_categories = count_by_owner(&state, "koi_tag_category").await?;
    let wishlists = count_by_owner(&state, "koi_wishlist").await?;
    let wishes = count_by_owner(&state, "koi_wish").await?;
    let albums = count_by_owner(&state, "koi_album").await?;
    let photos = count_by_owner(&state, "koi_photo").await?;
    let templates = count_by_owner(&state, "koi_template").await?;
    let scrapers = count_by_owner(&state, "koi_scraper").await?;

    let mut total_used_disk = 0u64;
    let mut per_user = Vec::with_capacity(users.len());
    for (raw_id, username, disk_space_allowed) in &users {
        let uid = raw_id.trim();
        let used = user_used_disk_space(&state.config.uploads_dir, uid);
        total_used_disk = total_used_disk.saturating_add(used);
        per_user.push(UserMetricsRow {
            username: username.clone(),
            collections: *collections.1.get(uid).unwrap_or(&0),
            items: *items.1.get(uid).unwrap_or(&0),
            data: *data.1.get(uid).unwrap_or(&0),
            tags: *tags.1.get(uid).unwrap_or(&0),
            tag_categories: *tag_categories.1.get(uid).unwrap_or(&0),
            wishlists: *wishlists.1.get(uid).unwrap_or(&0),
            wishes: *wishes.1.get(uid).unwrap_or(&0),
            albums: *albums.1.get(uid).unwrap_or(&0),
            photos: *photos.1.get(uid).unwrap_or(&0),
            templates: *templates.1.get(uid).unwrap_or(&0),
            scrapers: *scrapers.1.get(uid).unwrap_or(&0),
            used_disk_space_bytes: used,
            available_disk_space_bytes: *disk_space_allowed,
        });
    }

    let snapshot = MetricsSnapshot {
        users_count: users.len() as i64,
        collections_count: collections.0,
        items_count: items.0,
        data_count: data.0,
        tags_count: tags.0,
        tag_categories_count: tag_categories.0,
        wishlists_count: wishlists.0,
        wishes_count: wishes.0,
        albums_count: albums.0,
        photos_count: photos.0,
        templates_count: templates.0,
        scrapers_count: scrapers.0,
        total_used_disk_space_bytes: total_used_disk,
        per_user,
    };

    let body = format_prometheus_metrics(&snapshot);
    Ok((
        StatusCode::OK,
        [(CONTENT_TYPE, "text/plain; charset=utf-8")],
        body,
    ))
}

async fn count_by_owner(
    state: &AppState,
    table: &str,
) -> Result<(i64, HashMap<String, i64>), ApiError> {
    let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {table}"))
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let rows: Vec<(String, i64)> = sqlx::query_as(&format!(
        "SELECT owner_id, COUNT(*)::bigint FROM {table} WHERE owner_id IS NOT NULL GROUP BY owner_id"
    ))
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let map = rows
        .into_iter()
        .map(|(owner_id, cnt)| (owner_id.trim().to_string(), cnt))
        .collect();
    Ok((total, map))
}
