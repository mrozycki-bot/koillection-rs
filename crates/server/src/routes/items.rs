use std::str::FromStr;

use axum::extract::{Multipart, Path, Query, State};
use axum::response::Response;
use chrono::Utc;
use http::StatusCode;
use koillection_shared::{
    collection_iri, extract_id_from_iri, item_iri, ConstraintViolation, ItemCreateRequest,
    ItemUpdateRequest, ReservedLabel, SearchNormalizer, SortingDirection, Visibility,
};
use serde::Deserialize;
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use crate::api::content_negotiation::{
    collection_response, item_response, MergePatchJson, PageMeta, PaginationParams, ResponseFormat,
};
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::collection::CollectionRow;
use crate::models::item::ItemRow;
use crate::routes::collections::{
    extract_multipart_file, hydrate_collection_dtos, COLLECTION_SELECT_COLUMNS,
};
use crate::services::cached_values::recompute_user_collections_cached_values;
use crate::services::logging::{log_create, log_delete, CLASS_ITEM};
use crate::services::upload::{save_item_image, unlink_upload};
use crate::services::visibility::{cascade_item_data_visibility, compute_final_visibility};
use crate::state::AppState;

pub const ITEM_SELECT_COLUMNS: &str = "id, collection_id, owner_id, name, normalized_name, \
    quantity, description, image, image_small_thumbnail, image_large_thumbnail, seen_counter, \
    visibility, parent_visibility, final_visibility, scraped_from_url, created_at, updated_at";

pub const ITEM_SELECT_COLUMNS_ALIASED: &str = "i.id, i.collection_id, i.owner_id, i.name, \
    i.normalized_name, i.quantity, i.description, i.image, i.image_small_thumbnail, \
    i.image_large_thumbnail, i.seen_counter, i.visibility, i.parent_visibility, \
    i.final_visibility, i.scraped_from_url, i.created_at, i.updated_at";

/// Appends item ordering to a `QueryBuilder` whose `koi_item` table is aliased as `i`.
/// Supports built-in columns (`name`, `createdAt`, `koi-quantity`) as well as arbitrary
/// custom `Datum` labels (sorting numerically for numeric/price/rating values and lexicographically otherwise).
pub fn push_item_order_clause(
    qb: &mut QueryBuilder<'_, Postgres>,
    sort: Option<&str>,
    direction: Option<&str>,
) {
    let dir = direction
        .and_then(|d| SortingDirection::from_str(d).ok())
        .unwrap_or(SortingDirection::Asc)
        .as_str();

    match sort.map(str::trim).filter(|s| !s.is_empty()) {
        Some(ReservedLabel::QUANTITY) => {
            qb.push(format!(" ORDER BY i.quantity {dir}, i.name ASC"));
        }
        Some("createdAt" | "created_at") => {
            qb.push(format!(" ORDER BY i.created_at {dir}, i.id {dir}"));
        }
        Some("name") | None => {
            qb.push(format!(" ORDER BY LOWER(i.name) {dir}, i.id {dir}"));
        }
        Some(custom_label) => {
            // Sort by matching datum value on the item (numeric when numeric/price/rating, else text)
            qb.push(
                " ORDER BY (SELECT CASE \
                    WHEN d.type IN ('number', 'price', 'rating') AND d.value ~ '^-?[0-9]+(\\.[0-9]+)?$' \
                    THEN LPAD(FLOOR(d.value::numeric + 1000000000)::text, 20, '0') || '.' || \
                         RPAD(COALESCE(SPLIT_PART(d.value, '.', 2), '0'), 6, '0') \
                    ELSE LOWER(COALESCE(d.value, '')) END \
                  FROM koi_datum d WHERE d.item_id = i.id AND d.label = ",
            );
            qb.push_bind(custom_label.to_string());
            qb.push(format!(
                " LIMIT 1) {dir} NULLS LAST, LOWER(i.name) ASC, i.id ASC"
            ));
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ItemListQuery {
    pub name: Option<String>,
    pub collection: Option<String>,
    pub sort: Option<String>,
    pub direction: Option<String>,
    pub page: Option<u64>,
    #[serde(alias = "itemsPerPage")]
    pub items_per_page: Option<u64>,
}

impl ItemListQuery {
    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            page: self.page,
            items_per_page: self.items_per_page,
        }
    }
}

/// `GET /api/items`
pub async fn list_items(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Query(query): Query<ItemListQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let pagination = query.pagination();
    let normalized_name = query
        .name
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(SearchNormalizer::normalize);

    let mut count_qb: QueryBuilder<'_, Postgres> =
        QueryBuilder::new("SELECT COUNT(*)::bigint FROM koi_item WHERE owner_id = ");
    count_qb.push_bind(&owner_id);

    let mut select_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
        "SELECT {ITEM_SELECT_COLUMNS_ALIASED} FROM koi_item i WHERE i.owner_id = "
    ));
    select_qb.push_bind(&owner_id);

    if let Some(ref norm) = normalized_name {
        let pattern = format!("%{norm}%");
        count_qb.push(" AND normalized_name LIKE ");
        count_qb.push_bind(pattern.clone());
        select_qb.push(" AND i.normalized_name LIKE ");
        select_qb.push_bind(pattern);
    }

    if let Some(ref col_param) = query.collection {
        let cid = extract_id_from_iri(col_param.trim()).to_string();
        if !cid.is_empty() {
            count_qb.push(" AND collection_id = ");
            count_qb.push_bind(cid.clone());
            select_qb.push(" AND i.collection_id = ");
            select_qb.push_bind(cid);
        }
    }

    push_item_order_clause(
        &mut select_qb,
        query.sort.as_deref(),
        query.direction.as_deref(),
    );
    select_qb.push(" LIMIT ");
    select_qb.push_bind(pagination.items_per_page() as i64);
    select_qb.push(" OFFSET ");
    select_qb.push_bind(pagination.offset() as i64);

    let total: i64 = count_qb
        .build_query_scalar()
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let rows: Vec<ItemRow> = select_qb
        .build_query_as()
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos: Vec<_> = rows.iter().map(ItemRow::to_dto).collect();

    Ok(collection_response(
        format,
        "Item",
        "/api/items",
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
        },
        |i| item_iri(&i.id),
    ))
}

/// `POST /api/items`
pub async fn create_item(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    MergePatchJson(payload): MergePatchJson<ItemCreateRequest>,
) -> Result<Response, ApiError> {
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

    let quantity = payload.quantity.unwrap_or(1);
    if quantity < 1 {
        return Err(ApiError::unprocessable(
            "quantity: This value should be greater than or equal to 1.",
            vec![ConstraintViolation {
                property_path: "quantity".to_string(),
                message: "This value should be greater than or equal to 1.".to_string(),
                code: None,
            }],
        ));
    }

    let visibility = payload
        .visibility
        .as_deref()
        .unwrap_or("public")
        .to_string();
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

    let owner_id = auth.user.id.trim().to_string();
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

    let parent_final_visibility: Option<String> = sqlx::query_scalar(
        "SELECT final_visibility FROM koi_collection WHERE id = $1 AND owner_id = $2",
    )
    .bind(&collection_id)
    .bind(&owner_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let Some(parent_vis) = parent_final_visibility else {
        return Err(ApiError::unprocessable(
            "collection: Collection not found.",
            vec![ConstraintViolation {
                property_path: "collection".to_string(),
                message: "Collection not found.".to_string(),
                code: None,
            }],
        ));
    };

    let final_visibility =
        compute_final_visibility(&visibility, Some(&parent_vis)).map_err(ApiError::bad_request)?;

    let id = Uuid::now_v7().to_string();
    let normalized_name = SearchNormalizer::normalize(&name);
    let now = Utc::now().naive_utc();

    let insert_sql = format!(
        "INSERT INTO koi_item ( \
            id, collection_id, owner_id, name, normalized_name, quantity, description, \
            image, image_small_thumbnail, image_large_thumbnail, seen_counter, \
            visibility, parent_visibility, final_visibility, created_at \
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, NULL, NULL, NULL, 0, $8, $9, $10, $11) \
         RETURNING {ITEM_SELECT_COLUMNS}"
    );

    let row = sqlx::query_as::<_, ItemRow>(&insert_sql)
        .bind(&id)
        .bind(&collection_id)
        .bind(&owner_id)
        .bind(&name)
        .bind(&normalized_name)
        .bind(quantity)
        .bind(&payload.description)
        .bind(&visibility)
        .bind(&parent_vis)
        .bind(final_visibility)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to create item: {err}")))?;

    log_create(&mut tx, &owner_id, &id, &name, CLASS_ITEM).await?;
    recompute_user_collections_cached_values(&mut tx, &owner_id).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    let dto = row.to_dto();
    let iri = item_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Item",
        &iri,
        &dto,
    ))
}

/// `GET /api/items/{id}`
pub async fn get_item(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let sql = format!(
        "UPDATE koi_item \
         SET seen_counter = seen_counter + 1 \
         WHERE id = $1 AND owner_id = $2 \
         RETURNING {ITEM_SELECT_COLUMNS}"
    );

    let row = sqlx::query_as::<_, ItemRow>(&sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = item_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Item", &iri, &dto))
}

/// `PUT /api/items/{id}` (merge semantics) & `PATCH /api/items/{id}`
pub async fn update_item(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    MergePatchJson(payload): MergePatchJson<ItemUpdateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let select_sql =
        format!("SELECT {ITEM_SELECT_COLUMNS} FROM koi_item WHERE id = $1 AND owner_id = $2");
    let existing = sqlx::query_as::<_, ItemRow>(&select_sql)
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
    let normalized_name = SearchNormalizer::normalize(&name);

    let quantity = match payload.quantity {
        Some(q) => {
            if q < 1 {
                return Err(ApiError::unprocessable(
                    "quantity: This value should be greater than or equal to 1.",
                    vec![ConstraintViolation {
                        property_path: "quantity".to_string(),
                        message: "This value should be greater than or equal to 1.".to_string(),
                        code: None,
                    }],
                ));
            }
            q
        }
        None => existing.quantity,
    };

    let description = match payload.description {
        Some(opt) => opt,
        None => existing.description.clone(),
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

    let (new_collection_id, new_parent_vis, collection_changed) = match payload.collection {
        Some(raw_col) => {
            let cid = extract_id_from_iri(raw_col.trim()).to_string();
            let col_vis: Option<String> = sqlx::query_scalar(
                "SELECT final_visibility FROM koi_collection WHERE id = $1 AND owner_id = $2",
            )
            .bind(&cid)
            .bind(&owner_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

            let Some(p_vis) = col_vis else {
                return Err(ApiError::unprocessable(
                    "collection: Collection not found.",
                    vec![ConstraintViolation {
                        property_path: "collection".to_string(),
                        message: "Collection not found.".to_string(),
                        code: None,
                    }],
                ));
            };

            let changed = existing.trimmed_collection_id() != cid;
            (cid, Some(p_vis), changed)
        }
        None => (
            existing.trimmed_collection_id(),
            existing.parent_visibility.clone(),
            false,
        ),
    };

    let final_visibility = compute_final_visibility(&visibility, new_parent_vis.as_deref())
        .map_err(ApiError::bad_request)?;
    let visibility_changed = final_visibility != existing.final_visibility;

    let mut files_to_unlink: Vec<String> = Vec::new();
    let (new_image, new_small, new_large) = if payload.delete_image == Some(true) {
        if let Some(p) = existing.image.clone() {
            files_to_unlink.push(p);
        }
        if let Some(p) = existing.image_small_thumbnail.clone() {
            files_to_unlink.push(p);
        }
        if let Some(p) = existing.image_large_thumbnail.clone() {
            files_to_unlink.push(p);
        }
        (None, None, None)
    } else {
        (
            existing.image.clone(),
            existing.image_small_thumbnail.clone(),
            existing.image_large_thumbnail.clone(),
        )
    };

    let now = Utc::now().naive_utc();
    let update_sql = format!(
        "UPDATE koi_item \
         SET name = $1, normalized_name = $2, quantity = $3, description = $4, \
             collection_id = $5, image = $6, image_small_thumbnail = $7, \
             image_large_thumbnail = $8, visibility = $9, parent_visibility = $10, \
             final_visibility = $11, updated_at = $12 \
         WHERE id = $13 AND owner_id = $14 \
         RETURNING {ITEM_SELECT_COLUMNS}"
    );

    let updated = sqlx::query_as::<_, ItemRow>(&update_sql)
        .bind(&name)
        .bind(&normalized_name)
        .bind(quantity)
        .bind(&description)
        .bind(&new_collection_id)
        .bind(&new_image)
        .bind(&new_small)
        .bind(&new_large)
        .bind(&visibility)
        .bind(&new_parent_vis)
        .bind(final_visibility)
        .bind(now)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to update item: {err}")))?;

    if visibility_changed {
        cascade_item_data_visibility(&mut tx, &trimmed_id, final_visibility).await?;
    }
    if visibility_changed || collection_changed {
        recompute_user_collections_cached_values(&mut tx, &owner_id).await?;
    }

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    for p in files_to_unlink {
        unlink_upload(&state.config.uploads_dir, Some(&p));
    }

    let dto = updated.to_dto();
    let iri = item_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Item", &iri, &dto))
}

/// `DELETE /api/items/{id}`
pub async fn delete_item(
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

    let select_sql =
        format!("SELECT {ITEM_SELECT_COLUMNS} FROM koi_item WHERE id = $1 AND owner_id = $2");
    let existing = sqlx::query_as::<_, ItemRow>(&select_sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let mut files_to_unlink: Vec<String> = Vec::new();
    for p in [
        existing.image.clone(),
        existing.image_small_thumbnail.clone(),
        existing.image_large_thumbnail.clone(),
    ]
    .into_iter()
    .flatten()
    {
        files_to_unlink.push(p);
    }

    #[derive(sqlx::FromRow)]
    struct DatumMediaRow {
        image: Option<String>,
        image_small_thumbnail: Option<String>,
        image_large_thumbnail: Option<String>,
        file: Option<String>,
        video: Option<String>,
    }

    let datum_files = sqlx::query_as::<_, DatumMediaRow>(
        "SELECT image, image_small_thumbnail, image_large_thumbnail, file, video \
         FROM koi_datum WHERE item_id = $1",
    )
    .bind(&trimmed_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    for dm in datum_files {
        for p in [
            dm.image,
            dm.image_small_thumbnail,
            dm.image_large_thumbnail,
            dm.file,
            dm.video,
        ]
        .into_iter()
        .flatten()
        {
            files_to_unlink.push(p);
        }
    }

    sqlx::query("DELETE FROM koi_datum WHERE item_id = $1")
        .bind(&trimmed_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query("DELETE FROM koi_loan WHERE item_id = $1")
        .bind(&trimmed_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query("DELETE FROM koi_item WHERE id = $1 AND owner_id = $2")
        .bind(&trimmed_id)
        .bind(&owner_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    log_delete(&mut tx, &owner_id, &trimmed_id, &existing.name, CLASS_ITEM).await?;
    recompute_user_collections_cached_values(&mut tx, &owner_id).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    for p in files_to_unlink {
        unlink_upload(&state.config.uploads_dir, Some(&p));
    }

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/items/{id}/collection`
pub async fn get_item_collection(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let collection_id: Option<String> =
        sqlx::query_scalar("SELECT collection_id FROM koi_item WHERE id = $1 AND owner_id = $2")
            .bind(&trimmed_id)
            .bind(&owner_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();

    let Some(cid) = collection_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(ApiError::not_found("Not Found"));
    };

    let sql = format!(
        "SELECT {COLLECTION_SELECT_COLUMNS} FROM koi_collection WHERE id = $1 AND owner_id = $2"
    );
    let col_row = sqlx::query_as::<_, CollectionRow>(&sql)
        .bind(cid)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = hydrate_collection_dtos(&state.pool, &[col_row])
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| ApiError::internal("Failed to hydrate collection"))?;

    let iri = collection_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::OK,
        "Collection",
        &iri,
        &dto,
    ))
}

/// `POST /api/items/{id}/image` (multipart field `file`, returns `201 Created`)
pub async fn upload_item_image(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let select_sql =
        format!("SELECT {ITEM_SELECT_COLUMNS} FROM koi_item WHERE id = $1 AND owner_id = $2");
    let existing = sqlx::query_as::<_, ItemRow>(&select_sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let (bytes, filename, content_type) = extract_multipart_file(&mut multipart, "file").await?;

    let configured_format: Option<String> =
        sqlx::query_scalar("SELECT value FROM koi_configuration WHERE label = 'thumbnails-format'")
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();

    let paths = save_item_image(
        &state.config.uploads_dir,
        &owner_id,
        auth.user.disk_space_allowed,
        &bytes,
        filename.as_deref(),
        content_type.as_deref(),
        configured_format.as_deref(),
    )?;

    let now = Utc::now().naive_utc();
    let update_sql = format!(
        "UPDATE koi_item \
         SET image = $1, image_small_thumbnail = $2, image_large_thumbnail = $3, updated_at = $4 \
         WHERE id = $5 AND owner_id = $6 \
         RETURNING {ITEM_SELECT_COLUMNS}"
    );

    let updated = sqlx::query_as::<_, ItemRow>(&update_sql)
        .bind(&paths.image)
        .bind(&paths.small_thumbnail)
        .bind(&paths.large_thumbnail)
        .bind(now)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| {
            unlink_upload(&state.config.uploads_dir, Some(&paths.image));
            unlink_upload(&state.config.uploads_dir, paths.small_thumbnail.as_deref());
            unlink_upload(&state.config.uploads_dir, paths.large_thumbnail.as_deref());
            ApiError::internal(format!("Failed to save item image: {err}"))
        })?;

    for old in [
        existing.image.as_deref(),
        existing.image_small_thumbnail.as_deref(),
        existing.image_large_thumbnail.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if old != paths.image
            && Some(old) != paths.small_thumbnail.as_deref()
            && Some(old) != paths.large_thumbnail.as_deref()
        {
            unlink_upload(&state.config.uploads_dir, Some(old));
        }
    }

    let dto = updated.to_dto();
    let iri = item_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Item",
        &iri,
        &dto,
    ))
}
