use std::str::FromStr;

use axum::extract::{Multipart, Path, Query, RawQuery, State};
use axum::response::Response;
use axum::Json;
use chrono::Utc;
use http::StatusCode;
use koillection_shared::{
    choice_list_iri, collection_iri, datum_iri, extract_id_from_iri, item_iri, ConstraintViolation,
    DatumCreateRequest, DatumType, DatumUpdateRequest, Feature, SignatureDto, SuggestedFieldDto,
};
use serde::Deserialize;
use sqlx::{Postgres, QueryBuilder, Transaction};
use uuid::Uuid;

use crate::api::content_negotiation::{
    collection_response, empty_collection_response, item_response, MergePatchJson, PageMeta,
    PaginationParams, ResponseFormat,
};
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::collection::CollectionRow;
use crate::models::datum::DatumRow;
use crate::models::item::ItemRow;
use crate::routes::collections::{
    extract_multipart_file, hydrate_collection_dtos, COLLECTION_SELECT_COLUMNS,
};
use crate::routes::items::ITEM_SELECT_COLUMNS;
use crate::services::cached_values::recompute_user_collections_cached_values;
use crate::services::datum_validation::{
    compute_normalized_value, validate_datum, DatumValidationInput,
};
use crate::services::features::require_feature;
use crate::services::upload::{save_item_image, save_raw_file, unlink_upload, VIDEO_MIME_TYPES};
use crate::services::visibility::compute_final_visibility;
use crate::state::AppState;

pub const DATUM_SELECT_COLUMNS: &str = "id, item_id, collection_id, choice_list_id, owner_id, \
    type, label, value, normalized_value, position, currency, image, image_small_thumbnail, \
    image_large_thumbnail, file, video, original_filename, visibility, parent_visibility, \
    final_visibility, created_at, updated_at";

#[derive(Debug, Clone, Deserialize)]
pub struct DatumListQuery {
    pub page: Option<u64>,
    #[serde(alias = "itemsPerPage")]
    pub items_per_page: Option<u64>,
}

impl DatumListQuery {
    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            page: self.page,
            items_per_page: self.items_per_page,
        }
    }
}

fn format_violations_detail(violations: &[ConstraintViolation]) -> String {
    violations
        .iter()
        .map(|v| {
            if v.property_path.is_empty() {
                v.message.clone()
            } else {
                format!("{}: {}", v.property_path, v.message)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

async fn check_unique_label_on_parent(
    tx: &mut Transaction<'_, Postgres>,
    dtype: DatumType,
    label: Option<&str>,
    item_id: Option<&str>,
    collection_id: Option<&str>,
    exclude_datum_id: Option<&str>,
) -> Result<(), ApiError> {
    if dtype == DatumType::BlankLine {
        return Ok(());
    }
    let Some(lbl) = label.filter(|s| !s.is_empty()) else {
        return Ok(());
    };

    let exists: bool = if let Some(iid) = item_id {
        if let Some(excl) = exclude_datum_id {
            sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM koi_datum WHERE item_id = $1 AND label = $2 AND type != 'blank-line' AND id != $3)",
            )
            .bind(iid)
            .bind(lbl)
            .bind(excl)
            .fetch_one(&mut **tx)
            .await
        } else {
            sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM koi_datum WHERE item_id = $1 AND label = $2 AND type != 'blank-line')",
            )
            .bind(iid)
            .bind(lbl)
            .fetch_one(&mut **tx)
            .await
        }
    } else if let Some(cid) = collection_id {
        if let Some(excl) = exclude_datum_id {
            sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM koi_datum WHERE collection_id = $1 AND label = $2 AND type != 'blank-line' AND id != $3)",
            )
            .bind(cid)
            .bind(lbl)
            .bind(excl)
            .fetch_one(&mut **tx)
            .await
        } else {
            sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM koi_datum WHERE collection_id = $1 AND label = $2 AND type != 'blank-line')",
            )
            .bind(cid)
            .bind(lbl)
            .fetch_one(&mut **tx)
            .await
        }
    } else {
        Ok(false)
    }
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if exists {
        return Err(ApiError::unprocessable(
            format!("label: Label \"{lbl}\" already exists."),
            vec![ConstraintViolation {
                property_path: "label".to_string(),
                message: format!("Label \"{lbl}\" already exists."),
                code: None,
            }],
        ));
    }

    Ok(())
}

async fn resolve_parent_visibility(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
    item_id: Option<&str>,
    collection_id: Option<&str>,
) -> Result<String, ApiError> {
    if let Some(iid) = item_id {
        let vis: Option<String> = sqlx::query_scalar(
            "SELECT final_visibility FROM koi_item WHERE id = $1 AND owner_id = $2",
        )
        .bind(iid)
        .bind(owner_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

        vis.ok_or_else(|| {
            ApiError::unprocessable(
                "item: Item not found.",
                vec![ConstraintViolation {
                    property_path: "item".to_string(),
                    message: "Item not found.".to_string(),
                    code: None,
                }],
            )
        })
    } else if let Some(cid) = collection_id {
        let vis: Option<String> = sqlx::query_scalar(
            "SELECT final_visibility FROM koi_collection WHERE id = $1 AND owner_id = $2",
        )
        .bind(cid)
        .bind(owner_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

        vis.ok_or_else(|| {
            ApiError::unprocessable(
                "collection: Collection not found.",
                vec![ConstraintViolation {
                    property_path: "collection".to_string(),
                    message: "Collection not found.".to_string(),
                    code: None,
                }],
            )
        })
    } else {
        Err(ApiError::unprocessable(
            "error.datum.must_provide_collection_or_item",
            vec![ConstraintViolation {
                property_path: String::new(),
                message: "error.datum.must_provide_collection_or_item".to_string(),
                code: None,
            }],
        ))
    }
}

async fn validate_choice_list_ownership(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
    choice_list_id: Option<&str>,
) -> Result<(), ApiError> {
    let Some(cl_id) = choice_list_id else {
        return Ok(());
    };
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM koi_choice_list WHERE id = $1 AND owner_id = $2)",
    )
    .bind(cl_id)
    .bind(owner_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if !exists {
        return Err(ApiError::unprocessable(
            "choiceList: Choice list not found.",
            vec![ConstraintViolation {
                property_path: "choiceList".to_string(),
                message: "Choice list not found.".to_string(),
                code: None,
            }],
        ));
    }
    Ok(())
}

/// `GET /api/data`
pub async fn list_data(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Query(query): Query<DatumListQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let pagination = query.pagination();

    let total: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM koi_datum WHERE owner_id = $1")
            .bind(&owner_id)
            .fetch_one(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut select_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
        "SELECT {DATUM_SELECT_COLUMNS} FROM koi_datum WHERE owner_id = "
    ));
    select_qb.push_bind(&owner_id);
    select_qb.push(" ORDER BY position ASC NULLS LAST, created_at ASC, id ASC LIMIT ");
    select_qb.push_bind(pagination.items_per_page() as i64);
    select_qb.push(" OFFSET ");
    select_qb.push_bind(pagination.offset() as i64);

    let rows: Vec<DatumRow> = select_qb
        .build_query_as()
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos: Vec<_> = rows.iter().map(DatumRow::to_dto).collect();

    Ok(collection_response(
        format,
        "Datum",
        "/api/data",
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |d| datum_iri(&d.id),
    ))
}

/// `POST /api/data`
pub async fn create_datum(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    MergePatchJson(payload): MergePatchJson<DatumCreateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();

    let item_id = payload
        .item
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| extract_id_from_iri(s).to_string());
    let collection_id = payload
        .collection
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| extract_id_from_iri(s).to_string());
    let choice_list_id = payload
        .choice_list
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| extract_id_from_iri(s).to_string());
    let visibility = payload
        .visibility
        .as_deref()
        .unwrap_or("public")
        .to_string();
    let label = payload.label.as_deref().map(|s| s.trim().to_string());
    let currency = payload
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let dtype = validate_datum(&DatumValidationInput {
        item_id: item_id.as_deref(),
        collection_id: collection_id.as_deref(),
        datum_type: payload.datum_type.trim(),
        label: label.as_deref(),
        value: payload.value.as_deref(),
        currency: currency.as_deref(),
        choice_list_id: choice_list_id.as_deref(),
        visibility: &visibility,
    })
    .map_err(|violations| {
        ApiError::unprocessable(format_violations_detail(&violations), violations)
    })?;

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let parent_vis = resolve_parent_visibility(
        &mut tx,
        &owner_id,
        item_id.as_deref(),
        collection_id.as_deref(),
    )
    .await?;

    validate_choice_list_ownership(&mut tx, &owner_id, choice_list_id.as_deref()).await?;
    check_unique_label_on_parent(
        &mut tx,
        dtype,
        label.as_deref(),
        item_id.as_deref(),
        collection_id.as_deref(),
        None,
    )
    .await?;

    let final_visibility =
        compute_final_visibility(&visibility, Some(&parent_vis)).map_err(ApiError::bad_request)?;
    let normalized_value = compute_normalized_value(dtype, payload.value.as_deref());
    let id = Uuid::now_v7().to_string();
    let now = Utc::now().naive_utc();

    let insert_sql = format!(
        "INSERT INTO koi_datum ( \
            id, item_id, collection_id, choice_list_id, owner_id, type, label, value, \
            normalized_value, position, currency, visibility, parent_visibility, \
            final_visibility, created_at \
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) \
         RETURNING {DATUM_SELECT_COLUMNS}"
    );

    let row = sqlx::query_as::<_, DatumRow>(&insert_sql)
        .bind(&id)
        .bind(&item_id)
        .bind(&collection_id)
        .bind(&choice_list_id)
        .bind(&owner_id)
        .bind(dtype.as_str())
        .bind(&label)
        .bind(&payload.value)
        .bind(&normalized_value)
        .bind(payload.position)
        .bind(&currency)
        .bind(&visibility)
        .bind(&parent_vis)
        .bind(final_visibility)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to create datum: {err}")))?;

    if dtype == DatumType::Price && item_id.is_some() {
        recompute_user_collections_cached_values(&mut tx, &owner_id).await?;
    }

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    let dto = row.to_dto();
    let iri = datum_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Datum",
        &iri,
        &dto,
    ))
}

/// `GET /api/data/{id}`
pub async fn get_datum(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let sql =
        format!("SELECT {DATUM_SELECT_COLUMNS} FROM koi_datum WHERE id = $1 AND owner_id = $2");
    let row = sqlx::query_as::<_, DatumRow>(&sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = datum_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Datum", &iri, &dto))
}

/// `PUT /api/data/{id}` (merge semantics) & `PATCH /api/data/{id}`
pub async fn update_datum(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    MergePatchJson(payload): MergePatchJson<DatumUpdateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let select_sql =
        format!("SELECT {DATUM_SELECT_COLUMNS} FROM koi_datum WHERE id = $1 AND owner_id = $2");
    let existing = sqlx::query_as::<_, DatumRow>(&select_sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let new_item_id = match payload.item {
        Some(Some(raw)) => {
            let id_str = extract_id_from_iri(raw.trim()).to_string();
            if id_str.is_empty() {
                None
            } else {
                Some(id_str)
            }
        }
        Some(None) => None,
        None => existing.trimmed_item_id(),
    };

    let new_collection_id = match payload.collection {
        Some(Some(raw)) => {
            let id_str = extract_id_from_iri(raw.trim()).to_string();
            if id_str.is_empty() {
                None
            } else {
                Some(id_str)
            }
        }
        Some(None) => None,
        None => existing.trimmed_collection_id(),
    };

    let new_type_str = payload
        .datum_type
        .as_deref()
        .map(str::trim)
        .unwrap_or(&existing.datum_type)
        .to_string();

    let new_label = match payload.label {
        Some(Some(l)) => Some(l.trim().to_string()),
        Some(None) => None,
        None => existing.label.clone(),
    };

    let new_value = match payload.value {
        Some(v) => v,
        None => existing.value.clone(),
    };

    let new_position = match payload.position {
        Some(p) => p,
        None => existing.position,
    };

    let new_currency = match payload.currency {
        Some(Some(c)) => {
            let trimmed = c.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        }
        Some(None) => None,
        None => existing.currency.clone(),
    };

    let new_choice_list_id = match payload.choice_list {
        Some(Some(raw)) => {
            let id_str = extract_id_from_iri(raw.trim()).to_string();
            if id_str.is_empty() {
                None
            } else {
                Some(id_str)
            }
        }
        Some(None) => None,
        None => existing.trimmed_choice_list_id(),
    };

    let new_visibility = payload
        .visibility
        .unwrap_or_else(|| existing.visibility.clone());

    let dtype = validate_datum(&DatumValidationInput {
        item_id: new_item_id.as_deref(),
        collection_id: new_collection_id.as_deref(),
        datum_type: &new_type_str,
        label: new_label.as_deref(),
        value: new_value.as_deref(),
        currency: new_currency.as_deref(),
        choice_list_id: new_choice_list_id.as_deref(),
        visibility: &new_visibility,
    })
    .map_err(|violations| {
        ApiError::unprocessable(format_violations_detail(&violations), violations)
    })?;

    let parent_vis = resolve_parent_visibility(
        &mut tx,
        &owner_id,
        new_item_id.as_deref(),
        new_collection_id.as_deref(),
    )
    .await?;

    validate_choice_list_ownership(&mut tx, &owner_id, new_choice_list_id.as_deref()).await?;
    check_unique_label_on_parent(
        &mut tx,
        dtype,
        new_label.as_deref(),
        new_item_id.as_deref(),
        new_collection_id.as_deref(),
        Some(&trimmed_id),
    )
    .await?;

    let final_visibility = compute_final_visibility(&new_visibility, Some(&parent_vis))
        .map_err(ApiError::bad_request)?;
    let normalized_value = compute_normalized_value(dtype, new_value.as_deref());
    let now = Utc::now().naive_utc();

    let update_sql = format!(
        "UPDATE koi_datum \
         SET item_id = $1, collection_id = $2, choice_list_id = $3, type = $4, label = $5, \
             value = $6, normalized_value = $7, position = $8, currency = $9, visibility = $10, \
             parent_visibility = $11, final_visibility = $12, updated_at = $13 \
         WHERE id = $14 AND owner_id = $15 \
         RETURNING {DATUM_SELECT_COLUMNS}"
    );

    let updated = sqlx::query_as::<_, DatumRow>(&update_sql)
        .bind(&new_item_id)
        .bind(&new_collection_id)
        .bind(&new_choice_list_id)
        .bind(dtype.as_str())
        .bind(&new_label)
        .bind(&new_value)
        .bind(&normalized_value)
        .bind(new_position)
        .bind(&new_currency)
        .bind(&new_visibility)
        .bind(&parent_vis)
        .bind(final_visibility)
        .bind(now)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to update datum: {err}")))?;

    let was_price = DatumType::from_str(&existing.datum_type).ok() == Some(DatumType::Price);
    if was_price || dtype == DatumType::Price {
        recompute_user_collections_cached_values(&mut tx, &owner_id).await?;
    }

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    let dto = updated.to_dto();
    let iri = datum_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Datum", &iri, &dto))
}

/// `DELETE /api/data/{id}`
pub async fn delete_datum(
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
        format!("SELECT {DATUM_SELECT_COLUMNS} FROM koi_datum WHERE id = $1 AND owner_id = $2");
    let existing = sqlx::query_as::<_, DatumRow>(&select_sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    sqlx::query("DELETE FROM koi_datum WHERE id = $1 AND owner_id = $2")
        .bind(&trimmed_id)
        .bind(&owner_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to delete datum: {err}")))?;

    if existing.datum_type == DatumType::Price.as_str() && existing.trimmed_item_id().is_some() {
        recompute_user_collections_cached_values(&mut tx, &owner_id).await?;
    }

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    for path in [
        existing.image.as_deref(),
        existing.image_small_thumbnail.as_deref(),
        existing.image_large_thumbnail.as_deref(),
        existing.file.as_deref(),
        existing.video.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        unlink_upload(&state.config.uploads_dir, Some(path));
    }

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/collections/{id}/data`
/// Cross-user returns `200 OK` with `totalItems: 0, member: []`.
pub async fn list_collection_data(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Path(id): Path<String>,
    Query(query): Query<DatumListQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let collection_id = id.trim().to_string();
    let iri = format!("/api/collections/{collection_id}/data");

    let owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM koi_collection WHERE id = $1 AND owner_id = $2)",
    )
    .bind(&collection_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if !owned {
        return Ok(empty_collection_response(
            format,
            "Datum",
            &iri,
            raw_query.as_deref(),
        ));
    }

    let pagination = query.pagination();
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM koi_datum WHERE collection_id = $1 AND owner_id = $2",
    )
    .bind(&collection_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let sql = format!(
        "SELECT {DATUM_SELECT_COLUMNS} FROM koi_datum \
         WHERE collection_id = $1 AND owner_id = $2 \
         ORDER BY position ASC NULLS LAST, created_at ASC, id ASC \
         LIMIT $3 OFFSET $4"
    );
    let rows = sqlx::query_as::<_, DatumRow>(&sql)
        .bind(&collection_id)
        .bind(&owner_id)
        .bind(pagination.items_per_page() as i64)
        .bind(pagination.offset() as i64)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos: Vec<_> = rows.iter().map(DatumRow::to_dto).collect();
    Ok(collection_response(
        format,
        "Datum",
        &iri,
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |d| datum_iri(&d.id),
    ))
}

/// `GET /api/items/{id}/data`
/// Cross-user returns `200 OK` with `totalItems: 0, member: []`.
pub async fn list_item_data(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Path(id): Path<String>,
    Query(query): Query<DatumListQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let item_id = id.trim().to_string();
    let iri = format!("/api/items/{item_id}/data");

    let owned: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM koi_item WHERE id = $1 AND owner_id = $2)")
            .bind(&item_id)
            .bind(&owner_id)
            .fetch_one(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if !owned {
        return Ok(empty_collection_response(
            format,
            "Datum",
            &iri,
            raw_query.as_deref(),
        ));
    }

    let pagination = query.pagination();
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM koi_datum WHERE item_id = $1 AND owner_id = $2",
    )
    .bind(&item_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let sql = format!(
        "SELECT {DATUM_SELECT_COLUMNS} FROM koi_datum \
         WHERE item_id = $1 AND owner_id = $2 \
         ORDER BY position ASC NULLS LAST, created_at ASC, id ASC \
         LIMIT $3 OFFSET $4"
    );
    let rows = sqlx::query_as::<_, DatumRow>(&sql)
        .bind(&item_id)
        .bind(&owner_id)
        .bind(pagination.items_per_page() as i64)
        .bind(pagination.offset() as i64)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos: Vec<_> = rows.iter().map(DatumRow::to_dto).collect();
    Ok(collection_response(
        format,
        "Datum",
        &iri,
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |d| datum_iri(&d.id),
    ))
}

/// `GET /api/data/{id}/collection`
pub async fn get_datum_collection(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let collection_id: Option<String> =
        sqlx::query_scalar("SELECT collection_id FROM koi_datum WHERE id = $1 AND owner_id = $2")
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

/// `GET /api/data/{id}/item`
pub async fn get_datum_item(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let item_id: Option<String> =
        sqlx::query_scalar("SELECT item_id FROM koi_datum WHERE id = $1 AND owner_id = $2")
            .bind(&trimmed_id)
            .bind(&owner_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();

    let Some(iid) = item_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(ApiError::not_found("Not Found"));
    };

    let sql = format!("SELECT {ITEM_SELECT_COLUMNS} FROM koi_item WHERE id = $1 AND owner_id = $2");
    let item_row = sqlx::query_as::<_, ItemRow>(&sql)
        .bind(iid)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = item_row.to_dto();
    let iri = item_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Item", &iri, &dto))
}

/// `POST /api/data/{id}/image` (multipart field `fileImage`, returns `201 Created`)
pub async fn upload_datum_image(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let select_sql =
        format!("SELECT {DATUM_SELECT_COLUMNS} FROM koi_datum WHERE id = $1 AND owner_id = $2");
    let existing = sqlx::query_as::<_, DatumRow>(&select_sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let (bytes, filename, content_type) =
        extract_multipart_file(&mut multipart, "fileImage").await?;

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
        "UPDATE koi_datum \
         SET image = $1, image_small_thumbnail = $2, image_large_thumbnail = $3, updated_at = $4 \
         WHERE id = $5 AND owner_id = $6 \
         RETURNING {DATUM_SELECT_COLUMNS}"
    );

    let updated = sqlx::query_as::<_, DatumRow>(&update_sql)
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
            ApiError::internal(format!("Failed to save datum image: {err}"))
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
    let iri = datum_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Datum",
        &iri,
        &dto,
    ))
}

/// `POST /api/data/{id}/file` (multipart field `fileFile`, preserves `originalFilename`, returns `201 Created`)
pub async fn upload_datum_file(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let select_sql =
        format!("SELECT {DATUM_SELECT_COLUMNS} FROM koi_datum WHERE id = $1 AND owner_id = $2");
    let existing = sqlx::query_as::<_, DatumRow>(&select_sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let (bytes, filename, content_type) =
        extract_multipart_file(&mut multipart, "fileFile").await?;

    let saved_path = save_raw_file(
        &state.config.uploads_dir,
        &owner_id,
        auth.user.disk_space_allowed,
        &bytes,
        filename.as_deref(),
        content_type.as_deref(),
    )?;

    let original_filename = filename.filter(|f| !f.is_empty());
    let now = Utc::now().naive_utc();
    let update_sql = format!(
        "UPDATE koi_datum \
         SET file = $1, original_filename = $2, updated_at = $3 \
         WHERE id = $4 AND owner_id = $5 \
         RETURNING {DATUM_SELECT_COLUMNS}"
    );

    let updated = sqlx::query_as::<_, DatumRow>(&update_sql)
        .bind(&saved_path)
        .bind(&original_filename)
        .bind(now)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| {
            unlink_upload(&state.config.uploads_dir, Some(&saved_path));
            ApiError::internal(format!("Failed to save datum file: {err}"))
        })?;

    if let Some(ref old_file) = existing.file {
        if old_file != &saved_path {
            unlink_upload(&state.config.uploads_dir, Some(old_file));
        }
    }

    let dto = updated.to_dto();
    let iri = datum_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Datum",
        &iri,
        &dto,
    ))
}

/// `POST /api/data/{id}/video` (multipart field `fileVideo`, returns `201 Created`)
pub async fn upload_datum_video(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let select_sql =
        format!("SELECT {DATUM_SELECT_COLUMNS} FROM koi_datum WHERE id = $1 AND owner_id = $2");
    let existing = sqlx::query_as::<_, DatumRow>(&select_sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let (bytes, filename, content_type) =
        extract_multipart_file(&mut multipart, "fileVideo").await?;

    let mime_ok = content_type
        .as_deref()
        .map(|ct| VIDEO_MIME_TYPES.contains(&ct.to_ascii_lowercase().as_str()))
        .unwrap_or(false);
    let ext_ok = filename
        .as_deref()
        .and_then(|n| std::path::Path::new(n).extension().and_then(|e| e.to_str()))
        .map(|e| matches!(e.to_ascii_lowercase().as_str(), "mp4" | "webm"))
        .unwrap_or(false);
    if !mime_ok && !ext_ok {
        return Err(ApiError::unprocessable(
            "fileVideo: Only MP4 and WebM videos are supported.",
            vec![ConstraintViolation {
                property_path: "fileVideo".to_string(),
                message: "Only MP4 and WebM videos are supported.".to_string(),
                code: None,
            }],
        ));
    }

    let saved_path = save_raw_file(
        &state.config.uploads_dir,
        &owner_id,
        auth.user.disk_space_allowed,
        &bytes,
        filename.as_deref(),
        content_type.as_deref(),
    )?;

    let now = Utc::now().naive_utc();
    let update_sql = format!(
        "UPDATE koi_datum \
         SET video = $1, updated_at = $2 \
         WHERE id = $3 AND owner_id = $4 \
         RETURNING {DATUM_SELECT_COLUMNS}"
    );

    let updated = sqlx::query_as::<_, DatumRow>(&update_sql)
        .bind(&saved_path)
        .bind(now)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| {
            unlink_upload(&state.config.uploads_dir, Some(&saved_path));
            ApiError::internal(format!("Failed to save datum video: {err}"))
        })?;

    if let Some(ref old_video) = existing.video {
        if old_video != &saved_path {
            unlink_upload(&state.config.uploads_dir, Some(old_video));
        }
    }

    let dto = updated.to_dto();
    let iri = datum_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Datum",
        &iri,
        &dto,
    ))
}

/// `GET /api/signatures` (SPA gallery endpoint returning all `sign` data with item info)
pub async fn list_signatures(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Vec<SignatureDto>>, ApiError> {
    require_feature(&auth.user, Feature::Signs)?;
    let owner_id = auth.user.id.trim().to_string();

    #[derive(sqlx::FromRow)]
    struct SignatureRow {
        id: String,
        label: Option<String>,
        image: Option<String>,
        image_small_thumbnail: Option<String>,
        image_large_thumbnail: Option<String>,
        item_id: String,
        item_name: String,
        visibility: String,
        final_visibility: String,
    }

    let rows = sqlx::query_as::<_, SignatureRow>(
        "SELECT d.id, d.label, d.image, d.image_small_thumbnail, d.image_large_thumbnail, \
                i.id AS item_id, i.name AS item_name, d.visibility, d.final_visibility \
         FROM koi_datum d \
         INNER JOIN koi_item i ON d.item_id = i.id \
         WHERE d.owner_id = $1 AND d.type = 'sign' \
         ORDER BY i.name COLLATE koi_natural ASC, d.created_at DESC, d.id DESC",
    )
    .bind(&owner_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos = rows
        .into_iter()
        .map(|r| {
            let small = r
                .image_small_thumbnail
                .clone()
                .or_else(|| r.image_large_thumbnail.clone())
                .or_else(|| r.image.clone());
            let large = r.image_large_thumbnail.clone().or_else(|| r.image.clone());
            SignatureDto {
                id: r.id.trim().to_string(),
                label: r.label,
                image: r.image,
                image_small_thumbnail: small,
                image_large_thumbnail: large,
                item_id: r.item_id.trim().to_string(),
                item_name: r.item_name,
                visibility: r.visibility,
                final_visibility: r.final_visibility,
            }
        })
        .collect();

    Ok(Json(dtos))
}

/// `GET /api/collections/{id}/common-fields` (SPA helper: datum fields that all items in
/// the collection have, as `DatumController::loadCommonFields` of Legacy PHP)
///
/// Only types with a text count. Items without any such field are ignored, and in the other ones a
/// field with the same label is enough. The type, choice list, visibility and order are those of the
/// oldest item.
pub async fn list_collection_common_fields(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<Vec<SuggestedFieldDto>>, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let collection_id = id.trim().to_string();

    let owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM koi_collection WHERE id = $1 AND owner_id = $2)",
    )
    .bind(&collection_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if !owned {
        return Err(ApiError::not_found("Not Found"));
    }

    #[derive(sqlx::FromRow)]
    struct CommonFieldRow {
        label: String,
        #[sqlx(rename = "type")]
        datum_type: String,
        choice_list_id: Option<String>,
        visibility: String,
    }

    let rows = sqlx::query_as::<_, CommonFieldRow>(
        "WITH data AS ( \
             SELECT d.id, d.item_id, d.label, d.type, d.choice_list_id, d.visibility, d.position, \
                    i.created_at, d.type = ANY($3) AS is_text \
             FROM koi_datum d \
             INNER JOIN koi_item i ON d.item_id = i.id \
             WHERE i.collection_id = $1 AND d.owner_id = $2 \
         ), items AS ( \
             SELECT DISTINCT item_id, created_at FROM data WHERE is_text \
         ), common AS ( \
             SELECT label FROM data \
             WHERE label != '' AND item_id IN (SELECT item_id FROM items) \
             GROUP BY label \
             HAVING COUNT(DISTINCT item_id) = (SELECT COUNT(*) FROM items) \
         ), fields AS ( \
             SELECT DISTINCT ON (label) label, type, choice_list_id, visibility, position \
             FROM data \
             WHERE is_text AND label IN (SELECT label FROM common) \
               AND item_id = (SELECT item_id FROM items ORDER BY created_at, item_id LIMIT 1) \
             ORDER BY label, position DESC NULLS LAST, id DESC \
         ) \
         SELECT label, type, choice_list_id, visibility FROM fields ORDER BY position, label",
    )
    .bind(&collection_id)
    .bind(&owner_id)
    .bind(DatumType::AVAILABLE_AS_COLUMN.as_slice())
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos = rows
        .into_iter()
        .map(|r| SuggestedFieldDto {
            label: r.label,
            datum_type: r.datum_type,
            choice_list: r
                .choice_list_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(choice_list_iri),
            visibility: r.visibility,
        })
        .collect();

    Ok(Json(dtos))
}

/// `GET /api/collections/{id}/collection-fields` (SPA helper: datum fields on the collection itself)
pub async fn list_collection_fields(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<Vec<SuggestedFieldDto>>, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let collection_id = id.trim().to_string();

    let owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM koi_collection WHERE id = $1 AND owner_id = $2)",
    )
    .bind(&collection_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if !owned {
        return Err(ApiError::not_found("Not Found"));
    }

    #[derive(sqlx::FromRow)]
    struct CollectionFieldRow {
        label: Option<String>,
        #[sqlx(rename = "type")]
        datum_type: String,
        choice_list_id: Option<String>,
        visibility: String,
    }

    let rows = sqlx::query_as::<_, CollectionFieldRow>(
        "SELECT label, type, choice_list_id, visibility \
         FROM koi_datum \
         WHERE collection_id = $1 AND owner_id = $2 \
         ORDER BY position ASC NULLS LAST, created_at ASC, id ASC",
    )
    .bind(&collection_id)
    .bind(&owner_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos = rows
        .into_iter()
        .map(|r| SuggestedFieldDto {
            label: r.label.unwrap_or_default(),
            datum_type: r.datum_type,
            choice_list: r
                .choice_list_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(choice_list_iri),
            visibility: r.visibility,
        })
        .collect();

    Ok(Json(dtos))
}
