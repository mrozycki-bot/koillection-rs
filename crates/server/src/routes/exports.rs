use std::collections::HashMap;

use axum::extract::State;
use axum::response::{Html, IntoResponse};
use axum::Json;
use chrono::Utc;
use http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use http::StatusCode;
use koillection_shared::{PrintableCollectionDto, PrintableItemDto, PrintableListDto};

use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::user::UserRow;
use crate::services::export::{
    build_csv_export, list_user_files, render_printable_list_html, stream_zip,
};
use crate::state::AppState;

/// `GET /api/exports/csv` and `GET /tools/export/csv`
pub async fn export_csv(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<impl IntoResponse, ApiError> {
    let owner_id = auth.user.id.trim().to_string();

    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT i.id, i.name, c.title \
         FROM koi_item i \
         INNER JOIN koi_collection c ON c.id = i.collection_id \
         WHERE i.owner_id = $1 AND c.owner_id = $1 \
         ORDER BY c.title COLLATE koi_natural ASC, i.name COLLATE koi_natural ASC, i.id ASC",
    )
    .bind(&owner_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let trimmed_rows: Vec<(String, String, String)> = rows
        .into_iter()
        .map(|(id, name, title)| (id.trim().to_string(), name, title))
        .collect();

    let csv_bytes = build_csv_export(&trimmed_rows)?;
    let filename = format!(
        "{}-koillection-export.csv",
        Utc::now().format("%Y%m%d%H%M%S")
    );

    Ok((
        StatusCode::OK,
        [
            (CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (
                CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
        ],
        csv_bytes,
    ))
}

/// `GET /api/exports/images` and `GET /tools/export/images`
pub async fn export_images(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<impl IntoResponse, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let uploads_dir = state.config.uploads_dir.clone();

    let files = tokio::task::spawn_blocking(move || list_user_files(&uploads_dir, &owner_id))
        .await
        .map_err(|err| ApiError::internal(format!("Task join error: {err}")))??;

    let filename = format!(
        "{}-koillection-images.zip",
        Utc::now().format("%Y%m%d%H%M%S")
    );

    Ok((
        StatusCode::OK,
        [
            (CONTENT_TYPE, "application/zip".to_string()),
            (
                CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
        ],
        stream_zip(files),
    ))
}

/// `GET /api/exports/printable-list` (JSON hierarchy for SPA printable view)
pub async fn export_printable_list_json(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<impl IntoResponse, ApiError> {
    let list = fetch_printable_list(&state, &auth.user).await?;
    Ok((StatusCode::OK, Json(list)))
}

/// `GET /tools/export/printable-list` (Server-rendered printable HTML)
pub async fn export_printable_list_html(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<impl IntoResponse, ApiError> {
    let list = fetch_printable_list(&state, &auth.user).await?;
    let html = render_printable_list_html(&list);
    Ok((StatusCode::OK, Html(html)))
}

async fn fetch_printable_list(
    state: &AppState,
    owner: &UserRow,
) -> Result<PrintableListDto, ApiError> {
    let owner_id = owner.id.trim();
    let col_rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, title, parent_id \
         FROM koi_collection \
         WHERE owner_id = $1 \
         ORDER BY title COLLATE koi_natural ASC, id ASC",
    )
    .bind(owner_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let item_rows: Vec<(String, String, String, i32, String)> = sqlx::query_as(
        "SELECT id, collection_id, name, quantity, final_visibility \
         FROM koi_item \
         WHERE owner_id = $1 AND collection_id IS NOT NULL \
         ORDER BY name COLLATE koi_natural ASC, id ASC",
    )
    .bind(owner_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let tag_rows: Vec<(String, String)> = if owner.tags_feature_enabled {
        sqlx::query_as(
            "SELECT it.item_id, t.label \
             FROM koi_item_tag it \
             INNER JOIN koi_tag t ON t.id = it.tag_id \
             WHERE t.owner_id = $1 \
             ORDER BY t.label COLLATE koi_natural ASC, t.id ASC",
        )
        .bind(owner_id)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    } else {
        Vec::new()
    };

    let mut tags_by_item: HashMap<String, Vec<String>> = HashMap::new();
    for (item_id, label) in tag_rows {
        tags_by_item
            .entry(item_id.trim().to_string())
            .or_default()
            .push(label);
    }

    let mut items_by_collection: HashMap<String, Vec<PrintableItemDto>> = HashMap::new();
    let total_items = item_rows.len() as i64;
    for (id, col_id, name, quantity, visibility) in item_rows {
        let trimmed_id = id.trim().to_string();
        let trimmed_col = col_id.trim().to_string();
        let tags = tags_by_item.remove(&trimmed_id).unwrap_or_default();
        items_by_collection
            .entry(trimmed_col)
            .or_default()
            .push(PrintableItemDto {
                id: trimmed_id,
                name,
                quantity,
                visibility,
                tags,
            });
    }

    let total_collections = col_rows.len() as i64;
    let collections = col_rows
        .into_iter()
        .map(|(id, title, parent_id)| {
            let trimmed_id = id.trim().to_string();
            let items = items_by_collection.remove(&trimmed_id).unwrap_or_default();
            PrintableCollectionDto {
                id: trimmed_id,
                title,
                parent_id: parent_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string),
                items,
            }
        })
        .collect();

    Ok(PrintableListDto {
        collections,
        total_collections,
        total_items,
    })
}
