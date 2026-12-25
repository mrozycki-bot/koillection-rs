use std::str::FromStr;

use axum::extract::{Multipart, Path, Query, RawQuery, State};
use axum::response::Response;
use axum::Json;
use chrono::Utc;
use http::StatusCode;
use koillection_shared::{
    extract_id_from_iri, has_unsafe_scheme, item_iri, wish_iri, wishlist_iri, ConstraintViolation,
    Feature, SearchNormalizer, TransferWishRequest, Visibility, WishCreateRequest,
    WishUpdateRequest,
};
use uuid::Uuid;

use crate::api::content_negotiation::{
    collection_response, item_response, MergePatchJson, PageMeta, PaginationParams, ResponseFormat,
};
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::item::ItemRow;
use crate::models::wishlist::{WishRow, WishlistRow};
use crate::routes::items::ITEM_SELECT_COLUMNS;
use crate::routes::wishlists::WISHLIST_SELECT_COLUMNS;
use crate::services::cached_values::{
    recompute_user_collections_cached_values, recompute_user_wishlists_cached_values,
};
use crate::services::features::require_feature;
use crate::services::logging::{log_create, log_delete, CLASS_ITEM, CLASS_WISH};
use crate::services::source_address::{new_source_address, updated_source_address};
use crate::services::upload::{save_image_with_small_thumbnail, unlink_upload};
use crate::services::visibility::compute_final_visibility;
use crate::state::AppState;

pub const WISH_SELECT_COLUMNS: &str = "id, wishlist_id, owner_id, name, url, price, currency, \
    comment, image, image_small_thumbnail, visibility, parent_visibility, final_visibility, \
    scraped_from_url, position, created_at, updated_at";

/// Pure plan for transferring a Wish into an Item (testable without a database).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WishTransferPlan {
    pub item_name: String,
    pub item_normalized_name: String,
    pub item_visibility: String,
    pub item_final_visibility: String,
    pub reused_image: Option<String>,
    pub reused_small_thumbnail: Option<String>,
    pub price_datum: Option<(String, Option<String>)>,
}

/// Computes the Item fields and optional Price datum to create when transferring a Wish
/// into a target Collection with `target_collection_final_visibility`.
pub fn build_wish_transfer_plan(
    wish_name: &str,
    wish_visibility: &str,
    wish_image: Option<&str>,
    wish_small_thumbnail: Option<&str>,
    wish_price: Option<&str>,
    wish_currency: Option<&str>,
    target_collection_final_visibility: &str,
) -> WishTransferPlan {
    let item_final_visibility =
        compute_final_visibility(wish_visibility, Some(target_collection_final_visibility))
            .unwrap_or("private")
            .to_string();

    let price_datum = wish_price
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| {
            let cur = wish_currency
                .map(str::trim)
                .filter(|c| !c.is_empty() && c.len() <= 3)
                .map(str::to_ascii_uppercase);
            (p.to_string(), cur)
        });

    WishTransferPlan {
        item_name: wish_name.to_string(),
        item_normalized_name: SearchNormalizer::normalize(wish_name),
        item_visibility: wish_visibility.to_string(),
        item_final_visibility,
        reused_image: wish_image.map(ToString::to_string),
        reused_small_thumbnail: wish_small_thumbnail.map(ToString::to_string),
        price_datum,
    }
}

/// `GET /api/wishes`
pub async fn list_wishes(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Query(pagination): Query<PaginationParams>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();

    let total: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM koi_wish WHERE owner_id = $1")
            .bind(&owner_id)
            .fetch_one(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let sql = format!(
        "SELECT {WISH_SELECT_COLUMNS} FROM koi_wish WHERE owner_id = $1 \
         ORDER BY position ASC, name COLLATE koi_natural ASC, id ASC LIMIT $2 OFFSET $3"
    );
    let rows: Vec<WishRow> = sqlx::query_as(&sql)
        .bind(&owner_id)
        .bind(pagination.items_per_page() as i64)
        .bind(pagination.offset() as i64)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos = rows.iter().map(WishRow::to_dto).collect();
    Ok(collection_response(
        format,
        "Wish",
        "/api/wishes",
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |w| wish_iri(&w.id),
    ))
}

/// Address for a new wish, kept as typed. A blank one counts as missing.
fn new_url(url: Option<String>) -> Result<Option<String>, ApiError> {
    let url = url.filter(|url| !url.trim().is_empty());
    if url.as_deref().is_some_and(has_unsafe_scheme) {
        let message = "Only http and https addresses are allowed.";
        return Err(ApiError::unprocessable(
            format!("url: {message}"),
            vec![ConstraintViolation {
                property_path: "url".to_string(),
                message: message.to_string(),
                code: None,
            }],
        ));
    }
    Ok(url)
}

/// Address after an update. Clients may send back an unsafe address that was saved by Legacy PHP, so
/// that the rest of the wish can be edited.
fn updated_url(
    change: Option<Option<String>>,
    saved: Option<String>,
) -> Result<Option<String>, ApiError> {
    match change {
        Some(url) if url != saved => new_url(url),
        _ => Ok(saved),
    }
}

/// `POST /api/wishes`
pub async fn create_wish(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Json(payload): Json<WishCreateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::unprocessable(
            "name: This value should not be blank.",
            vec![ConstraintViolation {
                property_path: "name".to_string(),
                message: "This value should not be blank.".to_string(),
                code: None,
            }],
        ));
    }

    let wishlist_id = extract_id_from_iri(payload.wishlist.trim()).to_string();
    if wishlist_id.is_empty() {
        return Err(ApiError::unprocessable(
            "wishlist: This value should not be blank.",
            vec![ConstraintViolation {
                property_path: "wishlist".to_string(),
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

    let currency = payload
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_uppercase);
    if let Some(ref cur) = currency {
        if cur.len() > 6 {
            return Err(ApiError::unprocessable(
                "currency: This value is not a valid currency.",
                vec![ConstraintViolation {
                    property_path: "currency".to_string(),
                    message: "This value is not a valid currency.".to_string(),
                    code: None,
                }],
            ));
        }
    }

    let url = new_url(payload.url)?;
    let scraped_from_url = new_source_address(payload.scraped_from_url)?;

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let wl_vis: Option<String> = sqlx::query_scalar(
        "SELECT final_visibility FROM koi_wishlist WHERE id = $1 AND owner_id = $2",
    )
    .bind(&wishlist_id)
    .bind(&owner_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let Some(parent_visibility) = wl_vis else {
        return Err(ApiError::unprocessable(
            "wishlist: Wishlist not found.",
            vec![ConstraintViolation {
                property_path: "wishlist".to_string(),
                message: "Wishlist not found.".to_string(),
                code: None,
            }],
        ));
    };

    let position = match payload.position {
        Some(p) => p,
        None => {
            let max_pos: Option<i32> = sqlx::query_scalar(
                "SELECT MAX(position) FROM koi_wish WHERE wishlist_id = $1 AND owner_id = $2",
            )
            .bind(&wishlist_id)
            .bind(&owner_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
            max_pos.map_or(0, |m| m + 1)
        }
    };

    let final_visibility = compute_final_visibility(&visibility, Some(&parent_visibility))
        .map_err(ApiError::bad_request)?;

    let id = Uuid::now_v7().to_string();
    let now = Utc::now().naive_utc();
    let price = payload.price.filter(|s| !s.trim().is_empty());
    let comment = payload.comment.filter(|s| !s.trim().is_empty());

    let insert_sql = format!(
        "INSERT INTO koi_wish ( \
            id, wishlist_id, owner_id, name, url, price, currency, comment, \
            visibility, parent_visibility, final_visibility, position, created_at, \
            scraped_from_url \
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) \
         RETURNING {WISH_SELECT_COLUMNS}"
    );

    let row = sqlx::query_as::<_, WishRow>(&insert_sql)
        .bind(&id)
        .bind(&wishlist_id)
        .bind(&owner_id)
        .bind(&name)
        .bind(&url)
        .bind(&price)
        .bind(&currency)
        .bind(&comment)
        .bind(&visibility)
        .bind(&parent_visibility)
        .bind(final_visibility)
        .bind(position)
        .bind(now)
        .bind(&scraped_from_url)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to create wish: {err}")))?;

    log_create(&mut tx, &owner_id, &id, &name, CLASS_WISH).await?;
    recompute_user_wishlists_cached_values(&mut tx, &owner_id).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    let dto = row.to_dto();
    let iri = wish_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Wish",
        &iri,
        &dto,
    ))
}

/// `GET /api/wishes/{id}`
pub async fn get_wish(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let sql = format!("SELECT {WISH_SELECT_COLUMNS} FROM koi_wish WHERE id = $1 AND owner_id = $2");
    let row = sqlx::query_as::<_, WishRow>(&sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = wish_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Wish", &iri, &dto))
}

/// `PUT /api/wishes/{id}` & `PATCH /api/wishes/{id}`
pub async fn update_wish(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    MergePatchJson(payload): MergePatchJson<WishUpdateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let existing = sqlx::query_as::<_, WishRow>(&format!(
        "SELECT {WISH_SELECT_COLUMNS} FROM koi_wish WHERE id = $1 AND owner_id = $2"
    ))
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let name = match payload.name {
        Some(n) => {
            let trimmed = n.trim().to_string();
            if trimmed.is_empty() {
                return Err(ApiError::unprocessable(
                    "name: This value should not be blank.",
                    vec![ConstraintViolation {
                        property_path: "name".to_string(),
                        message: "This value should not be blank.".to_string(),
                        code: None,
                    }],
                ));
            }
            trimmed
        }
        None => existing.name.clone(),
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

    let (new_wishlist_id, new_parent_vis, wishlist_changed) = match payload.wishlist {
        Some(raw_wl) => {
            let wid = extract_id_from_iri(raw_wl.trim()).to_string();
            let wl_vis: Option<String> = sqlx::query_scalar(
                "SELECT final_visibility FROM koi_wishlist WHERE id = $1 AND owner_id = $2",
            )
            .bind(&wid)
            .bind(&owner_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

            let Some(p_vis) = wl_vis else {
                return Err(ApiError::unprocessable(
                    "wishlist: Wishlist not found.",
                    vec![ConstraintViolation {
                        property_path: "wishlist".to_string(),
                        message: "Wishlist not found.".to_string(),
                        code: None,
                    }],
                ));
            };
            let changed = existing.trimmed_wishlist_id() != wid;
            (wid, Some(p_vis), changed)
        }
        None => (
            existing.trimmed_wishlist_id(),
            existing.parent_visibility.clone(),
            false,
        ),
    };

    let url = updated_url(payload.url, existing.url.clone())?;
    let price = match payload.price {
        Some(opt) => opt.filter(|s| !s.trim().is_empty()),
        None => existing.price.clone(),
    };
    let currency = match payload.currency {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_uppercase),
        None => existing.currency.clone(),
    };
    let comment = match payload.comment {
        Some(opt) => opt.filter(|s| !s.trim().is_empty()),
        None => existing.comment.clone(),
    };
    let scraped_from_url =
        updated_source_address(payload.scraped_from_url, existing.scraped_from_url.clone())?;
    let position = payload.position.unwrap_or(existing.position);

    let final_visibility = compute_final_visibility(&visibility, new_parent_vis.as_deref())
        .map_err(ApiError::bad_request)?;
    let visibility_changed = final_visibility != existing.final_visibility;

    let mut files_to_unlink: Vec<String> = Vec::new();
    let (new_image, new_small_thumb) = if payload.delete_image == Some(true) {
        if let Some(ref img) = existing.image {
            files_to_unlink.push(img.clone());
        }
        if let Some(ref thumb) = existing.image_small_thumbnail {
            files_to_unlink.push(thumb.clone());
        }
        (None, None)
    } else {
        (
            existing.image.clone(),
            existing.image_small_thumbnail.clone(),
        )
    };

    let now = Utc::now().naive_utc();
    let update_sql = format!(
        "UPDATE koi_wish \
         SET wishlist_id = $1, name = $2, url = $3, price = $4, currency = $5, \
             comment = $6, image = $7, image_small_thumbnail = $8, visibility = $9, \
             parent_visibility = $10, final_visibility = $11, position = $12, updated_at = $13, \
             scraped_from_url = $14 \
         WHERE id = $15 AND owner_id = $16 \
         RETURNING {WISH_SELECT_COLUMNS}"
    );

    let updated = sqlx::query_as::<_, WishRow>(&update_sql)
        .bind(&new_wishlist_id)
        .bind(&name)
        .bind(&url)
        .bind(&price)
        .bind(&currency)
        .bind(&comment)
        .bind(&new_image)
        .bind(&new_small_thumb)
        .bind(&visibility)
        .bind(&new_parent_vis)
        .bind(final_visibility)
        .bind(position)
        .bind(now)
        .bind(&scraped_from_url)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to update wish: {err}")))?;

    if visibility_changed || wishlist_changed {
        recompute_user_wishlists_cached_values(&mut tx, &owner_id).await?;
    }

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    for f in files_to_unlink {
        unlink_upload(&state.config.uploads_dir, Some(&f));
    }

    let dto = updated.to_dto();
    let iri = wish_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Wish", &iri, &dto))
}

/// `DELETE /api/wishes/{id}`
pub async fn delete_wish(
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

    let existing = sqlx::query_as::<_, WishRow>(&format!(
        "SELECT {WISH_SELECT_COLUMNS} FROM koi_wish WHERE id = $1 AND owner_id = $2"
    ))
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    sqlx::query("DELETE FROM koi_wish WHERE id = $1 AND owner_id = $2")
        .bind(&trimmed_id)
        .bind(&owner_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to delete wish: {err}")))?;

    log_delete(&mut tx, &owner_id, &trimmed_id, &existing.name, CLASS_WISH).await?;
    recompute_user_wishlists_cached_values(&mut tx, &owner_id).await?;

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

/// `GET /api/wishes/{id}/wishlist`
pub async fn get_wish_wishlist(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let wishlist_id: Option<String> =
        sqlx::query_scalar("SELECT wishlist_id FROM koi_wish WHERE id = $1 AND owner_id = $2")
            .bind(&trimmed_id)
            .bind(&owner_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();

    let Some(wid) = wishlist_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(ApiError::not_found("Not Found"));
    };

    let row = sqlx::query_as::<_, WishlistRow>(&format!(
        "SELECT {WISHLIST_SELECT_COLUMNS} FROM koi_wishlist WHERE id = $1 AND owner_id = $2"
    ))
    .bind(wid)
    .bind(&owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = wishlist_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::OK,
        "Wishlist",
        &iri,
        &dto,
    ))
}

/// `POST /api/wishes/{id}/image` (multipart field `file`)
pub async fn upload_wish_image(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let existing = sqlx::query_as::<_, WishRow>(&format!(
        "SELECT {WISH_SELECT_COLUMNS} FROM koi_wish WHERE id = $1 AND owner_id = $2"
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
    let updated = sqlx::query_as::<_, WishRow>(&format!(
        "UPDATE koi_wish SET image = $1, image_small_thumbnail = $2, updated_at = $3 \
         WHERE id = $4 AND owner_id = $5 \
         RETURNING {WISH_SELECT_COLUMNS}"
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
        ApiError::internal(format!("Failed to update wish image: {err}"))
    })?;

    unlink_upload(&state.config.uploads_dir, existing.image.as_deref());
    unlink_upload(
        &state.config.uploads_dir,
        existing.image_small_thumbnail.as_deref(),
    );

    let dto = updated.to_dto();
    let iri = wish_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Wish",
        &iri,
        &dto,
    ))
}

/// `POST /api/wishes/{id}/transfer`
/// Transfers a Wish to a target Collection as a new Item, reusing `image` and `image_small_thumbnail`
/// by nulling them on the Wish BEFORE deleting the Wish (preventing file unlinking and UNIQUE conflicts).
pub async fn transfer_wish(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    Json(payload): Json<TransferWishRequest>,
) -> Result<Response, ApiError> {
    require_feature(&auth.user, Feature::Wishlists)?;
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();
    let collection_id = extract_id_from_iri(payload.collection.trim()).to_string();

    if collection_id.is_empty() {
        return Err(ApiError::unprocessable(
            "collection: This value should not be blank.",
            vec![ConstraintViolation {
                property_path: "collection".to_string(),
                message: "This value should not be blank.".to_string(),
                code: None,
            }],
        ));
    }

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let wish = sqlx::query_as::<_, WishRow>(&format!(
        "SELECT {WISH_SELECT_COLUMNS} FROM koi_wish WHERE id = $1 AND owner_id = $2"
    ))
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let col_final_vis: Option<String> = sqlx::query_scalar(
        "SELECT final_visibility FROM koi_collection WHERE id = $1 AND owner_id = $2",
    )
    .bind(&collection_id)
    .bind(&owner_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let Some(target_col_vis) = col_final_vis else {
        return Err(ApiError::unprocessable(
            "collection: Collection not found.",
            vec![ConstraintViolation {
                property_path: "collection".to_string(),
                message: "Collection not found.".to_string(),
                code: None,
            }],
        ));
    };

    let plan = build_wish_transfer_plan(
        &wish.name,
        &wish.visibility,
        wish.image.as_deref(),
        wish.image_small_thumbnail.as_deref(),
        wish.price.as_deref(),
        wish.currency.as_deref(),
        &target_col_vis,
    );

    // CRITICAL: Null image and image_small_thumbnail on koi_wish BEFORE inserting the Item
    // and deleting the Wish, so UNIQUE constraints are satisfied and files stay on disk.
    sqlx::query(
        "UPDATE koi_wish SET image = NULL, image_small_thumbnail = NULL \
         WHERE id = $1 AND owner_id = $2",
    )
    .bind(&trimmed_id)
    .bind(&owner_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Failed to detach wish image: {err}")))?;

    let item_id = Uuid::now_v7().to_string();
    let now = Utc::now().naive_utc();
    let insert_item_sql = format!(
        "INSERT INTO koi_item ( \
            id, collection_id, owner_id, name, normalized_name, quantity, description, \
            image, image_small_thumbnail, seen_counter, visibility, parent_visibility, \
            final_visibility, created_at \
         ) VALUES ($1, $2, $3, $4, $5, 1, $6, $7, $8, 0, $9, $10, $11, $12) \
         RETURNING {ITEM_SELECT_COLUMNS}"
    );

    let item_row = sqlx::query_as::<_, ItemRow>(&insert_item_sql)
        .bind(&item_id)
        .bind(&collection_id)
        .bind(&owner_id)
        .bind(&plan.item_name)
        .bind(&plan.item_normalized_name)
        .bind(&wish.comment)
        .bind(&plan.reused_image)
        .bind(&plan.reused_small_thumbnail)
        .bind(&plan.item_visibility)
        .bind(&target_col_vis)
        .bind(&plan.item_final_visibility)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to create transferred item: {err}")))?;

    if let Some((price_val, price_currency)) = plan.price_datum {
        let datum_id = Uuid::now_v7().to_string();
        let datum_norm = SearchNormalizer::normalize(&price_val);
        sqlx::query(
            "INSERT INTO koi_datum ( \
                id, item_id, owner_id, type, label, value, normalized_value, \
                position, currency, visibility, parent_visibility, final_visibility, created_at \
             ) VALUES ($1, $2, $3, 'price', 'Price', $4, $5, 0, $6, $7, $8, $9, $10)",
        )
        .bind(&datum_id)
        .bind(&item_id)
        .bind(&owner_id)
        .bind(&price_val)
        .bind(&datum_norm)
        .bind(&price_currency)
        .bind(&plan.item_visibility)
        .bind(&plan.item_final_visibility)
        .bind(&plan.item_final_visibility)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to create price datum: {err}")))?;
    }

    // Delete the wish (images already detached, so nothing to unlink from disk)
    sqlx::query("DELETE FROM koi_wish WHERE id = $1 AND owner_id = $2")
        .bind(&trimmed_id)
        .bind(&owner_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to delete transferred wish: {err}")))?;

    log_create(&mut tx, &owner_id, &item_id, &plan.item_name, CLASS_ITEM).await?;
    log_delete(&mut tx, &owner_id, &trimmed_id, &wish.name, CLASS_WISH).await?;

    recompute_user_wishlists_cached_values(&mut tx, &owner_id).await?;
    recompute_user_collections_cached_values(&mut tx, &owner_id).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    let dto = item_row.to_dto();
    let iri = item_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Item",
        &iri,
        &dto,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_transfer_plan_reusing_image_and_price_datum() {
        let plan = build_wish_transfer_plan(
            "Rare LP",
            "public",
            Some("uploads/u1/abc.png"),
            Some("uploads/u1/abc_small.png"),
            Some("55.00"),
            Some("eur"),
            "internal",
        );

        assert_eq!(plan.item_name, "Rare LP");
        assert_eq!(plan.item_normalized_name, "rare lp");
        assert_eq!(plan.item_visibility, "public");
        assert_eq!(plan.item_final_visibility, "internal");
        assert_eq!(plan.reused_image.as_deref(), Some("uploads/u1/abc.png"));
        assert_eq!(
            plan.reused_small_thumbnail.as_deref(),
            Some("uploads/u1/abc_small.png")
        );
        assert_eq!(
            plan.price_datum,
            Some(("55.00".to_string(), Some("EUR".to_string())))
        );
    }

    #[test]
    fn transfer_plan_skips_blank_price() {
        let plan =
            build_wish_transfer_plan("Comic", "private", None, None, Some("   "), None, "public");
        assert_eq!(plan.item_final_visibility, "private");
        assert!(plan.price_datum.is_none());
    }
}
