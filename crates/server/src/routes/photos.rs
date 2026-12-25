use std::str::FromStr;

use axum::extract::{Multipart, Path, Query, RawQuery, State};
use axum::response::Response;
use axum::Json;
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use http::StatusCode;
use koillection_shared::{
    album_iri, extract_id_from_iri, photo_iri, ConstraintViolation, PhotoCreateRequest,
    PhotoUpdateRequest, Visibility,
};
use uuid::Uuid;

use crate::api::content_negotiation::{
    collection_response, item_response, MergePatchJson, PageMeta, PaginationParams, ResponseFormat,
};
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::album::{AlbumRow, PhotoRow};
use crate::routes::albums::ALBUM_SELECT_COLUMNS;
use crate::services::cached_values::recompute_user_albums_cached_values;
use crate::services::logging::{log_create, log_delete, CLASS_PHOTO};
use crate::services::upload::{save_image_with_small_thumbnail, unlink_upload};
use crate::services::visibility::compute_final_visibility;
use crate::state::AppState;

pub const PHOTO_SELECT_COLUMNS: &str = "id, album_id, owner_id, title, comment, place, image, \
    image_small_thumbnail, taken_at, visibility, parent_visibility, final_visibility, \
    created_at, updated_at";

fn parse_taken_at(raw: &str) -> Result<NaiveDateTime, ApiError> {
    let trimmed = raw.trim();
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Ok(dt.naive_utc());
    }
    if let Ok(ndt) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S") {
        return Ok(ndt);
    }
    if let Ok(ndt) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S") {
        return Ok(ndt);
    }
    if let Ok(d) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        if let Some(ndt) = d.and_hms_opt(0, 0, 0) {
            return Ok(ndt);
        }
    }
    Err(ApiError::unprocessable(
        "takenAt: Invalid date/time format.",
        vec![ConstraintViolation {
            property_path: "takenAt".to_string(),
            message: "Invalid date/time format.".to_string(),
            code: None,
        }],
    ))
}

/// `GET /api/photos`
pub async fn list_photos(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Query(pagination): Query<PaginationParams>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();

    let total: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM koi_photo WHERE owner_id = $1")
            .bind(&owner_id)
            .fetch_one(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let sql = format!(
        "SELECT {PHOTO_SELECT_COLUMNS} FROM koi_photo WHERE owner_id = $1 \
         ORDER BY taken_at DESC NULLS LAST, title COLLATE koi_natural ASC, id ASC LIMIT $2 OFFSET $3"
    );
    let rows: Vec<PhotoRow> = sqlx::query_as(&sql)
        .bind(&owner_id)
        .bind(pagination.items_per_page() as i64)
        .bind(pagination.offset() as i64)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos = rows.iter().map(PhotoRow::to_dto).collect();
    Ok(collection_response(
        format,
        "Photo",
        "/api/photos",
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

/// `POST /api/photos`
pub async fn create_photo(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Json(payload): Json<PhotoCreateRequest>,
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

    let album_id = extract_id_from_iri(payload.album.trim()).to_string();
    if album_id.is_empty() {
        return Err(ApiError::unprocessable(
            "album: This value should not be blank.",
            vec![ConstraintViolation {
                property_path: "album".to_string(),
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

    let taken_at = match payload
        .taken_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(parse_taken_at(raw)?),
        None => None,
    };

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let album_vis: Option<String> = sqlx::query_scalar(
        "SELECT final_visibility FROM koi_album WHERE id = $1 AND owner_id = $2",
    )
    .bind(&album_id)
    .bind(&owner_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let Some(parent_visibility) = album_vis else {
        return Err(ApiError::unprocessable(
            "album: Album not found.",
            vec![ConstraintViolation {
                property_path: "album".to_string(),
                message: "Album not found.".to_string(),
                code: None,
            }],
        ));
    };

    let final_visibility = compute_final_visibility(&visibility, Some(&parent_visibility))
        .map_err(ApiError::bad_request)?;

    let id = Uuid::now_v7().to_string();
    let now = Utc::now().naive_utc();
    let comment = payload.comment.filter(|s| !s.trim().is_empty());
    let place = payload.place.filter(|s| !s.trim().is_empty());

    let insert_sql = format!(
        "INSERT INTO koi_photo ( \
            id, album_id, owner_id, title, comment, place, taken_at, \
            visibility, parent_visibility, final_visibility, created_at \
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
         RETURNING {PHOTO_SELECT_COLUMNS}"
    );

    let row = sqlx::query_as::<_, PhotoRow>(&insert_sql)
        .bind(&id)
        .bind(&album_id)
        .bind(&owner_id)
        .bind(&title)
        .bind(&comment)
        .bind(&place)
        .bind(taken_at)
        .bind(&visibility)
        .bind(&parent_visibility)
        .bind(final_visibility)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to create photo: {err}")))?;

    log_create(&mut tx, &owner_id, &id, &title, CLASS_PHOTO).await?;
    recompute_user_albums_cached_values(&mut tx, &owner_id).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    let dto = row.to_dto();
    let iri = photo_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Photo",
        &iri,
        &dto,
    ))
}

/// `GET /api/photos/{id}`
pub async fn get_photo(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let row = sqlx::query_as::<_, PhotoRow>(&format!(
        "SELECT {PHOTO_SELECT_COLUMNS} FROM koi_photo WHERE id = $1 AND owner_id = $2"
    ))
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = photo_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Photo", &iri, &dto))
}

/// `PUT /api/photos/{id}` & `PATCH /api/photos/{id}`
pub async fn update_photo(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    MergePatchJson(payload): MergePatchJson<PhotoUpdateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let existing = sqlx::query_as::<_, PhotoRow>(&format!(
        "SELECT {PHOTO_SELECT_COLUMNS} FROM koi_photo WHERE id = $1 AND owner_id = $2"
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

    let (new_album_id, new_parent_vis, album_changed) = match payload.album {
        Some(raw_album) => {
            let aid = extract_id_from_iri(raw_album.trim()).to_string();
            let a_vis: Option<String> = sqlx::query_scalar(
                "SELECT final_visibility FROM koi_album WHERE id = $1 AND owner_id = $2",
            )
            .bind(&aid)
            .bind(&owner_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

            let Some(p_vis) = a_vis else {
                return Err(ApiError::unprocessable(
                    "album: Album not found.",
                    vec![ConstraintViolation {
                        property_path: "album".to_string(),
                        message: "Album not found.".to_string(),
                        code: None,
                    }],
                ));
            };
            let changed = existing.trimmed_album_id() != aid;
            (aid, Some(p_vis), changed)
        }
        None => (
            existing.trimmed_album_id(),
            existing.parent_visibility.clone(),
            false,
        ),
    };

    let comment = match payload.comment {
        Some(opt) => opt.filter(|s| !s.trim().is_empty()),
        None => existing.comment.clone(),
    };
    let place = match payload.place {
        Some(opt) => opt.filter(|s| !s.trim().is_empty()),
        None => existing.place.clone(),
    };
    let taken_at = match payload.taken_at {
        Some(Some(raw)) if !raw.trim().is_empty() => Some(parse_taken_at(&raw)?),
        Some(_) => None,
        None => existing.taken_at,
    };

    let final_visibility = compute_final_visibility(&visibility, new_parent_vis.as_deref())
        .map_err(ApiError::bad_request)?;
    let visibility_changed = final_visibility != existing.final_visibility;

    let now = Utc::now().naive_utc();
    let update_sql = format!(
        "UPDATE koi_photo \
         SET album_id = $1, title = $2, comment = $3, place = $4, taken_at = $5, \
             visibility = $6, parent_visibility = $7, final_visibility = $8, updated_at = $9 \
         WHERE id = $10 AND owner_id = $11 \
         RETURNING {PHOTO_SELECT_COLUMNS}"
    );

    let updated = sqlx::query_as::<_, PhotoRow>(&update_sql)
        .bind(&new_album_id)
        .bind(&title)
        .bind(&comment)
        .bind(&place)
        .bind(taken_at)
        .bind(&visibility)
        .bind(&new_parent_vis)
        .bind(final_visibility)
        .bind(now)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to update photo: {err}")))?;

    if visibility_changed || album_changed {
        recompute_user_albums_cached_values(&mut tx, &owner_id).await?;
    }

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    let dto = updated.to_dto();
    let iri = photo_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Photo", &iri, &dto))
}

/// `DELETE /api/photos/{id}`
pub async fn delete_photo(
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

    let existing = sqlx::query_as::<_, PhotoRow>(&format!(
        "SELECT {PHOTO_SELECT_COLUMNS} FROM koi_photo WHERE id = $1 AND owner_id = $2"
    ))
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    sqlx::query("DELETE FROM koi_photo WHERE id = $1 AND owner_id = $2")
        .bind(&trimmed_id)
        .bind(&owner_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to delete photo: {err}")))?;

    log_delete(
        &mut tx,
        &owner_id,
        &trimmed_id,
        &existing.title,
        CLASS_PHOTO,
    )
    .await?;
    recompute_user_albums_cached_values(&mut tx, &owner_id).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    unlink_upload(&state.config.uploads_dir, existing.image.as_deref());
    unlink_upload(
        &state.config.uploads_dir,
        existing.image_small_thumbnail.as_deref(),
    );

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/photos/{id}/album`
pub async fn get_photo_album(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let album_id: Option<String> =
        sqlx::query_scalar("SELECT album_id FROM koi_photo WHERE id = $1 AND owner_id = $2")
            .bind(&trimmed_id)
            .bind(&owner_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();

    let Some(aid) = album_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(ApiError::not_found("Not Found"));
    };

    let row = sqlx::query_as::<_, AlbumRow>(&format!(
        "SELECT {ALBUM_SELECT_COLUMNS} FROM koi_album WHERE id = $1 AND owner_id = $2"
    ))
    .bind(aid)
    .bind(&owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = album_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Album", &iri, &dto))
}

/// `POST /api/photos/{id}/image` (multipart field `file`)
pub async fn upload_photo_image(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let existing = sqlx::query_as::<_, PhotoRow>(&format!(
        "SELECT {PHOTO_SELECT_COLUMNS} FROM koi_photo WHERE id = $1 AND owner_id = $2"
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

    let thumb_format: Option<String> =
        sqlx::query_scalar("SELECT value FROM koi_configuration WHERE label = 'thumbnails-format'")
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();

    let paths = save_image_with_small_thumbnail(
        &state.config.uploads_dir,
        &owner_id,
        auth.user.disk_space_allowed,
        &bytes,
        filename.as_deref(),
        content_type.as_deref(),
        thumb_format.as_deref(),
    )?;

    let now = Utc::now().naive_utc();
    let updated = sqlx::query_as::<_, PhotoRow>(&format!(
        "UPDATE koi_photo SET image = $1, image_small_thumbnail = $2, updated_at = $3 \
         WHERE id = $4 AND owner_id = $5 \
         RETURNING {PHOTO_SELECT_COLUMNS}"
    ))
    .bind(&paths.image)
    .bind(&paths.small_thumbnail)
    .bind(now)
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| {
        unlink_upload(&state.config.uploads_dir, Some(&paths.image));
        unlink_upload(&state.config.uploads_dir, paths.small_thumbnail.as_deref());
        ApiError::internal(format!("Failed to update photo image: {err}"))
    })?;

    unlink_upload(&state.config.uploads_dir, existing.image.as_deref());
    unlink_upload(
        &state.config.uploads_dir,
        existing.image_small_thumbnail.as_deref(),
    );

    let dto = updated.to_dto();
    let iri = photo_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Photo",
        &iri,
        &dto,
    ))
}
