use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use axum::extract::{Multipart, Path, Query, RawQuery, State};
use axum::response::Response;
use axum::Json;
use chrono::Utc;
use http::StatusCode;
use koillection_shared::{
    album_iri, extract_id_from_iri, photo_iri, AlbumCreateRequest, AlbumDeleteImpactDto,
    AlbumUpdateRequest, BreadcrumbItem, ConstraintViolation, Feature, PhotoDto, ReservedLabel,
    SearchNormalizer, SortingDirection, Visibility,
};
use serde::Deserialize;
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use crate::api::content_negotiation::{
    collection_response, empty_collection_response, item_response, MergePatchJson, PageMeta,
    PaginationParams, ResponseFormat,
};
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::album::{AlbumRow, PhotoRow};
use crate::routes::display_configurations::insert_display_configuration;
use crate::routes::photos::PHOTO_SELECT_COLUMNS;
use crate::services::cached_values::{
    empty_counter_cached_values, recompute_user_albums_cached_values,
};
use crate::services::color_picker::ColorPicker;
use crate::services::features::require_feature;
use crate::services::logging::{log_create, log_delete, CLASS_ALBUM, CLASS_PHOTO};
use crate::services::subtree::{collect_subtree, fetch_owned_subtree, TreeTable};
use crate::services::upload::{save_collection_image, unlink_upload};
use crate::services::visibility::{
    cascade_album_visibility, compute_final_visibility, validate_album_parent,
};
use crate::state::AppState;

pub const ALBUM_SELECT_COLUMNS: &str = "id, owner_id, parent_id, \
    children_display_configuration_id, photos_display_configuration_id, title, normalized_title, \
    color, image, seen_counter, cached_values, visibility, parent_visibility, final_visibility, \
    created_at, updated_at";

#[derive(Debug, Clone, Deserialize)]
pub struct AlbumListQuery {
    pub parent: Option<String>,
    pub sort: Option<String>,
    pub direction: Option<String>,
    pub page: Option<u64>,
    #[serde(alias = "itemsPerPage")]
    pub items_per_page: Option<u64>,
}

impl AlbumListQuery {
    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            page: self.page,
            items_per_page: self.items_per_page,
        }
    }
}

pub fn album_order_clause(sort: Option<&str>, direction: Option<&str>) -> String {
    let dir = direction
        .and_then(|d| SortingDirection::from_str(d).ok())
        .unwrap_or(SortingDirection::Asc)
        .as_str();

    match sort {
        Some(ReservedLabel::NUMBER_OF_ITEMS) => format!(
            "(COALESCE((cached_values->'counters'->'publicCounters'->>'photos')::bigint, 0) + \
              COALESCE((cached_values->'counters'->'internalCounters'->>'photos')::bigint, 0) + \
              COALESCE((cached_values->'counters'->'privateCounters'->>'photos')::bigint, 0)) {dir}, title COLLATE koi_natural ASC, id ASC"
        ),
        Some(ReservedLabel::NUMBER_OF_CHILDREN) => format!(
            "(COALESCE((cached_values->'counters'->'publicCounters'->>'children')::bigint, 0) + \
              COALESCE((cached_values->'counters'->'internalCounters'->>'children')::bigint, 0) + \
              COALESCE((cached_values->'counters'->'privateCounters'->>'children')::bigint, 0)) {dir}, title COLLATE koi_natural ASC, id ASC"
        ),
        Some("createdAt" | "created_at") => format!("created_at {dir}, id {dir}"),
        _ => format!("title COLLATE koi_natural {dir}, id {dir}"),
    }
}

/// `GET /api/albums`
pub async fn list_albums(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Query(query): Query<AlbumListQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let pagination = query.pagination();

    let mut count_qb: QueryBuilder<'_, Postgres> =
        QueryBuilder::new("SELECT COUNT(*)::bigint FROM koi_album WHERE owner_id = ");
    count_qb.push_bind(&owner_id);

    let mut select_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
        "SELECT {ALBUM_SELECT_COLUMNS} FROM koi_album WHERE owner_id = "
    ));
    select_qb.push_bind(&owner_id);

    if let Some(ref parent_param) = query.parent {
        if parent_param.eq_ignore_ascii_case("null") || parent_param.is_empty() {
            count_qb.push(" AND parent_id IS NULL");
            select_qb.push(" AND parent_id IS NULL");
        } else {
            let pid = extract_id_from_iri(parent_param).to_string();
            count_qb.push(" AND parent_id = ");
            count_qb.push_bind(pid.clone());
            select_qb.push(" AND parent_id = ");
            select_qb.push_bind(pid);
        }
    }

    let order_by = album_order_clause(query.sort.as_deref(), query.direction.as_deref());
    select_qb.push(format!(" ORDER BY {order_by} LIMIT "));
    select_qb.push_bind(pagination.items_per_page() as i64);
    select_qb.push(" OFFSET ");
    select_qb.push_bind(pagination.offset() as i64);

    let total: i64 = count_qb
        .build_query_scalar()
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let rows: Vec<AlbumRow> = select_qb
        .build_query_as()
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos = rows.iter().map(AlbumRow::to_dto).collect();
    Ok(collection_response(
        format,
        "Album",
        "/api/albums",
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |a| album_iri(&a.id),
    ))
}

/// `POST /api/albums`
pub async fn create_album(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Json(payload): Json<AlbumCreateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let title = payload.title.trim().to_string();
    if title.is_empty() {
        return Err(ApiError::unprocessable(
            "title: This value should not be blank.",
            vec![ConstraintViolation {
                property_path: "title".to_string(),
                message: "This value should not be blank.".to_string(),
                code: None,
            }],
        ));
    }

    let visibility = payload.visibility.unwrap_or_else(|| "public".to_string());
    if Visibility::from_str(&visibility).is_err() {
        return Err(ApiError::unprocessable(
            "visibility: The value you selected is not a valid choice.",
            vec![ConstraintViolation {
                property_path: "visibility".to_string(),
                message: "The value you selected is not a valid choice.".to_string(),
                code: None,
            }],
        ));
    }

    let color = match payload.color.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(c) => ColorPicker::normalize_six_char_hex(c).map_err(|msg| {
            ApiError::unprocessable(
                msg.clone(),
                vec![ConstraintViolation {
                    property_path: "color".to_string(),
                    message: msg,
                    code: None,
                }],
            )
        })?,
        None => ColorPicker::pick_random_color().to_string(),
    };

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let (parent_id, parent_visibility) = match payload
        .parent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw_parent) => {
            let pid = extract_id_from_iri(raw_parent).to_string();
            let p_vis = validate_album_parent(&mut tx, &owner_id, None, &pid).await?;
            (Some(pid), Some(p_vis))
        }
        None => (None, None),
    };

    let final_visibility = compute_final_visibility(&visibility, parent_visibility.as_deref())
        .map_err(ApiError::bad_request)?;

    let children_dc = insert_display_configuration(&mut tx, &owner_id, None).await?;
    let photos_dc = insert_display_configuration(&mut tx, &owner_id, None).await?;

    let id = Uuid::now_v7().to_string();
    let normalized_title = SearchNormalizer::normalize(&title);
    let now = Utc::now().naive_utc();
    let empty_cv = empty_counter_cached_values("photos");

    let insert_sql = format!(
        "INSERT INTO koi_album ( \
            id, owner_id, parent_id, children_display_configuration_id, \
            photos_display_configuration_id, title, normalized_title, color, \
            seen_counter, cached_values, visibility, parent_visibility, \
            final_visibility, created_at \
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 0, $9, $10, $11, $12, $13) \
         RETURNING {ALBUM_SELECT_COLUMNS}"
    );

    let row = sqlx::query_as::<_, AlbumRow>(&insert_sql)
        .bind(&id)
        .bind(&owner_id)
        .bind(&parent_id)
        .bind(children_dc.id.trim())
        .bind(photos_dc.id.trim())
        .bind(&title)
        .bind(&normalized_title)
        .bind(&color)
        .bind(&empty_cv)
        .bind(&visibility)
        .bind(&parent_visibility)
        .bind(final_visibility)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to create album: {err}")))?;

    log_create(&mut tx, &owner_id, &id, &title, CLASS_ALBUM).await?;
    recompute_user_albums_cached_values(&mut tx, &owner_id).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    let dto = row.to_dto();
    let iri = album_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Album",
        &iri,
        &dto,
    ))
}

/// `GET /api/albums/{id}`
pub async fn get_album(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let sql = format!(
        "UPDATE koi_album \
         SET seen_counter = seen_counter + 1 \
         WHERE id = $1 AND owner_id = $2 \
         RETURNING {ALBUM_SELECT_COLUMNS}"
    );

    let row = sqlx::query_as::<_, AlbumRow>(&sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = album_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Album", &iri, &dto))
}

/// `PUT /api/albums/{id}` (merge semantics) & `PATCH /api/albums/{id}`
pub async fn update_album(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    MergePatchJson(payload): MergePatchJson<AlbumUpdateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let existing = sqlx::query_as::<_, AlbumRow>(&format!(
        "SELECT {ALBUM_SELECT_COLUMNS} FROM koi_album WHERE id = $1 AND owner_id = $2"
    ))
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let title = match payload.title {
        Some(t) => {
            let trimmed = t.trim().to_string();
            if trimmed.is_empty() {
                return Err(ApiError::unprocessable(
                    "title: This value should not be blank.",
                    vec![ConstraintViolation {
                        property_path: "title".to_string(),
                        message: "This value should not be blank.".to_string(),
                        code: None,
                    }],
                ));
            }
            trimmed
        }
        None => existing.title.clone(),
    };
    let normalized_title = SearchNormalizer::normalize(&title);

    let visibility = match payload.visibility {
        Some(v) => {
            if Visibility::from_str(&v).is_err() {
                return Err(ApiError::unprocessable(
                    "visibility: The value you selected is not a valid choice.",
                    vec![ConstraintViolation {
                        property_path: "visibility".to_string(),
                        message: "The value you selected is not a valid choice.".to_string(),
                        code: None,
                    }],
                ));
            }
            v
        }
        None => existing.visibility.clone(),
    };

    let color = match payload.color.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(c) => ColorPicker::normalize_six_char_hex(c).map_err(|msg| {
            ApiError::unprocessable(
                msg.clone(),
                vec![ConstraintViolation {
                    property_path: "color".to_string(),
                    message: msg,
                    code: None,
                }],
            )
        })?,
        None => existing.color.clone(),
    };

    let (new_parent_id, new_parent_visibility, parent_changed) = match payload.parent {
        Some(Some(raw_parent)) => {
            let pid = extract_id_from_iri(raw_parent.trim()).to_string();
            if pid.is_empty() {
                (None, None, existing.trimmed_parent_id().is_some())
            } else {
                let p_vis =
                    validate_album_parent(&mut tx, &owner_id, Some(&trimmed_id), &pid).await?;
                let changed = existing.trimmed_parent_id().as_deref() != Some(pid.as_str());
                (Some(pid), Some(p_vis), changed)
            }
        }
        Some(None) => (None, None, existing.trimmed_parent_id().is_some()),
        None => (
            existing.trimmed_parent_id(),
            existing.parent_visibility.clone(),
            false,
        ),
    };

    let final_visibility = compute_final_visibility(&visibility, new_parent_visibility.as_deref())
        .map_err(ApiError::bad_request)?;
    let visibility_changed = final_visibility != existing.final_visibility;

    let mut image_to_unlink: Option<String> = None;
    let new_image = if payload.delete_image == Some(true) {
        image_to_unlink = existing.image.clone();
        None
    } else {
        existing.image.clone()
    };

    let now = Utc::now().naive_utc();
    let update_sql = format!(
        "UPDATE koi_album \
         SET title = $1, normalized_title = $2, parent_id = $3, color = $4, \
             image = $5, visibility = $6, parent_visibility = $7, final_visibility = $8, \
             updated_at = $9 \
         WHERE id = $10 AND owner_id = $11 \
         RETURNING {ALBUM_SELECT_COLUMNS}"
    );

    let updated = sqlx::query_as::<_, AlbumRow>(&update_sql)
        .bind(&title)
        .bind(&normalized_title)
        .bind(&new_parent_id)
        .bind(&color)
        .bind(&new_image)
        .bind(&visibility)
        .bind(&new_parent_visibility)
        .bind(final_visibility)
        .bind(now)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to update album: {err}")))?;

    if visibility_changed || parent_changed {
        cascade_album_visibility(&mut tx, &owner_id, &trimmed_id, final_visibility).await?;
        recompute_user_albums_cached_values(&mut tx, &owner_id).await?;
    }

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    if let Some(old_img) = image_to_unlink {
        unlink_upload(&state.config.uploads_dir, Some(&old_img));
    }

    let dto = updated.to_dto();
    let iri = album_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Album", &iri, &dto))
}

/// `GET /api/albums/{id}/delete-impact` (SPA helper)
pub async fn get_album_delete_impact(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<AlbumDeleteImpactDto>, ApiError> {
    require_feature(&auth.user, Feature::Albums)?;
    let owner_id = auth.user.id.trim().to_string();
    let subtree_ids =
        fetch_owned_subtree(&state.pool, TreeTable::Album, &owner_id, id.trim()).await?;

    let photos: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM koi_photo WHERE album_id = ANY($1)")
        .bind(&subtree_ids)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok(Json(AlbumDeleteImpactDto {
        subalbums: subtree_ids.len() - 1,
        photos,
    }))
}

/// `DELETE /api/albums/{id}`
pub async fn delete_album(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let all_rows: Vec<AlbumRow> = sqlx::query_as(&format!(
        "SELECT {ALBUM_SELECT_COLUMNS} FROM koi_album WHERE owner_id = $1"
    ))
    .bind(&owner_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    // Parents come first (delete bottom-up in reverse)
    let subtree_ids = collect_subtree(
        all_rows
            .iter()
            .map(|row| (row.id.clone(), row.parent_id.clone())),
        &trimmed_id,
    )
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let by_id: HashMap<String, AlbumRow> = all_rows
        .into_iter()
        .map(|row| (row.trimmed_id(), row))
        .collect();

    let mut files_to_unlink: Vec<String> = Vec::new();
    let mut dc_ids_to_delete: Vec<String> = Vec::new();

    let photos: Vec<PhotoRow> = sqlx::query_as(&format!(
        "SELECT {PHOTO_SELECT_COLUMNS} FROM koi_photo WHERE album_id = ANY($1)"
    ))
    .bind(&subtree_ids)
    .fetch_all(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    for photo in &photos {
        if let Some(ref img) = photo.image {
            files_to_unlink.push(img.clone());
        }
        if let Some(ref thumb) = photo.image_small_thumbnail {
            files_to_unlink.push(thumb.clone());
        }
        log_delete(
            &mut tx,
            &owner_id,
            &photo.trimmed_id(),
            &photo.title,
            CLASS_PHOTO,
        )
        .await?;
    }

    if !photos.is_empty() {
        sqlx::query("DELETE FROM koi_photo WHERE album_id = ANY($1)")
            .bind(&subtree_ids)
            .execute(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Failed to delete photos: {err}")))?;
    }

    for aid in subtree_ids.iter().rev() {
        if let Some(row) = by_id.get(aid) {
            if let Some(ref img) = row.image {
                files_to_unlink.push(img.clone());
            }
            if let Some(ref dc_id) = row.children_display_configuration_id {
                dc_ids_to_delete.push(dc_id.trim().to_string());
            }
            if let Some(ref dc_id) = row.photos_display_configuration_id {
                dc_ids_to_delete.push(dc_id.trim().to_string());
            }
            log_delete(&mut tx, &owner_id, aid, &row.title, CLASS_ALBUM).await?;
        }
        sqlx::query("DELETE FROM koi_album WHERE id = $1 AND owner_id = $2")
            .bind(aid)
            .bind(&owner_id)
            .execute(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Failed to delete album: {err}")))?;
    }

    if !dc_ids_to_delete.is_empty() {
        sqlx::query("DELETE FROM koi_display_configuration WHERE id = ANY($1)")
            .bind(&dc_ids_to_delete)
            .execute(&mut *tx)
            .await
            .map_err(|err| {
                ApiError::internal(format!("Failed to delete display configurations: {err}"))
            })?;
    }

    recompute_user_albums_cached_values(&mut tx, &owner_id).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    for file_path in files_to_unlink {
        unlink_upload(&state.config.uploads_dir, Some(&file_path));
    }

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/albums/{id}/children`
pub async fn list_album_children(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Path(id): Path<String>,
    Query(query): Query<AlbumListQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();
    let pagination = query.pagination();
    let path_str = format!("/api/albums/{trimmed_id}/children");

    let owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM koi_album WHERE id = $1 AND owner_id = $2)",
    )
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if !owned {
        return Ok(empty_collection_response(
            format,
            "Album",
            &path_str,
            raw_query.as_deref(),
        ));
    }

    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM koi_album WHERE parent_id = $1 AND owner_id = $2",
    )
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let order_by = album_order_clause(query.sort.as_deref(), query.direction.as_deref());
    let sql = format!(
        "SELECT {ALBUM_SELECT_COLUMNS} FROM koi_album \
         WHERE parent_id = $1 AND owner_id = $2 \
         ORDER BY {order_by} LIMIT $3 OFFSET $4"
    );

    let rows: Vec<AlbumRow> = sqlx::query_as(&sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .bind(pagination.items_per_page() as i64)
        .bind(pagination.offset() as i64)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos = rows.iter().map(AlbumRow::to_dto).collect();
    Ok(collection_response(
        format,
        "Album",
        &path_str,
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |a| album_iri(&a.id),
    ))
}

/// `GET /api/albums/{id}/parent`
pub async fn get_album_parent(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let parent_id: Option<String> =
        sqlx::query_scalar("SELECT parent_id FROM koi_album WHERE id = $1 AND owner_id = $2")
            .bind(&trimmed_id)
            .bind(&owner_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();

    let Some(pid) = parent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(ApiError::not_found("Not Found"));
    };

    let row = sqlx::query_as::<_, AlbumRow>(&format!(
        "SELECT {ALBUM_SELECT_COLUMNS} FROM koi_album WHERE id = $1 AND owner_id = $2"
    ))
    .bind(pid)
    .bind(&owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = album_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Album", &iri, &dto))
}

/// `GET /api/albums/{id}/photos`
pub async fn list_album_photos(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Path(id): Path<String>,
    Query(pagination): Query<PaginationParams>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();
    let path_str = format!("/api/albums/{trimmed_id}/photos");

    let owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM koi_album WHERE id = $1 AND owner_id = $2)",
    )
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if !owned {
        return Ok(empty_collection_response(
            format,
            "Photo",
            &path_str,
            raw_query.as_deref(),
        ));
    }

    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM koi_photo WHERE album_id = $1 AND owner_id = $2",
    )
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let sql = format!(
        "SELECT {PHOTO_SELECT_COLUMNS} FROM koi_photo \
         WHERE album_id = $1 AND owner_id = $2 \
         ORDER BY taken_at DESC NULLS LAST, title COLLATE koi_natural ASC, id ASC \
         LIMIT $3 OFFSET $4"
    );

    let rows: Vec<PhotoRow> = sqlx::query_as(&sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .bind(pagination.items_per_page() as i64)
        .bind(pagination.offset() as i64)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos: Vec<PhotoDto> = rows.iter().map(PhotoRow::to_dto).collect();
    Ok(collection_response(
        format,
        "Photo",
        &path_str,
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |p| photo_iri(&p.id),
    ))
}

/// `POST /api/albums/{id}/image` (multipart field `file`, `200x200` crop)
pub async fn upload_album_image(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let existing = sqlx::query_as::<_, AlbumRow>(&format!(
        "SELECT {ALBUM_SELECT_COLUMNS} FROM koi_album WHERE id = $1 AND owner_id = $2"
    ))
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let mut uploaded: Option<(Vec<u8>, Option<String>, Option<String>)> = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|err| ApiError::bad_request(format!("Invalid multipart payload: {err}")))?
    {
        if field.name() == Some("file") {
            let filename = field.file_name().map(ToString::to_string);
            let content_type = field.content_type().map(ToString::to_string);
            let data = field.bytes().await.map_err(|err| {
                ApiError::bad_request(format!("Failed to read file field: {err}"))
            })?;
            uploaded = Some((data.to_vec(), filename, content_type));
            break;
        }
    }

    let Some((bytes, filename, content_type)) = uploaded else {
        return Err(ApiError::unprocessable(
            "file: This value should not be blank.",
            vec![ConstraintViolation {
                property_path: "file".to_string(),
                message: "This value should not be blank.".to_string(),
                code: None,
            }],
        ));
    };

    let rel_path = save_collection_image(
        &state.config.uploads_dir,
        &owner_id,
        auth.user.disk_space_allowed,
        &bytes,
        filename.as_deref(),
        content_type.as_deref(),
    )?;

    let now = Utc::now().naive_utc();
    let updated = sqlx::query_as::<_, AlbumRow>(&format!(
        "UPDATE koi_album SET image = $1, updated_at = $2 \
         WHERE id = $3 AND owner_id = $4 \
         RETURNING {ALBUM_SELECT_COLUMNS}"
    ))
    .bind(&rel_path)
    .bind(now)
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| {
        unlink_upload(&state.config.uploads_dir, Some(&rel_path));
        ApiError::internal(format!("Failed to update album image: {err}"))
    })?;

    if let Some(old_img) = existing.image {
        unlink_upload(&state.config.uploads_dir, Some(&old_img));
    }

    let dto = updated.to_dto();
    let iri = album_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Album",
        &iri,
        &dto,
    ))
}

/// `GET /api/albums/{id}/breadcrumbs`
pub async fn get_album_breadcrumbs(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<Vec<BreadcrumbItem>>, ApiError> {
    require_feature(&auth.user, Feature::Albums)?;
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let rows: Vec<(String, Option<String>, String)> =
        sqlx::query_as("SELECT id, parent_id, title FROM koi_album WHERE owner_id = $1")
            .bind(&owner_id)
            .fetch_all(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut map: HashMap<String, (Option<String>, String)> = HashMap::with_capacity(rows.len());
    for (rid, pid, title) in rows {
        let tpid = pid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        map.insert(rid.trim().to_string(), (tpid, title));
    }

    if !map.contains_key(&trimmed_id) {
        return Err(ApiError::not_found("Not Found"));
    }

    let mut chain = Vec::new();
    let mut visited = HashSet::new();
    let mut cursor = Some(trimmed_id);
    while let Some(curr) = cursor {
        if !visited.insert(curr.clone()) {
            break;
        }
        if let Some((parent, title)) = map.get(&curr) {
            chain.push(BreadcrumbItem {
                id: curr,
                title: title.clone(),
            });
            cursor = parent.clone();
        } else {
            break;
        }
    }

    chain.reverse();
    Ok(Json(chain))
}
