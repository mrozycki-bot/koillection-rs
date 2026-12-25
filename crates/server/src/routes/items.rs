use std::collections::HashSet;
use std::str::FromStr;

use axum::extract::{Multipart, Path, Query, RawQuery, State};
use axum::response::Response;
use axum::Json;
use chrono::Utc;
use http::StatusCode;
use koillection_shared::{
    collection_iri, extract_id_from_iri, item_iri, tag_iri, ConstraintViolation,
    ItemAutocompleteItem, ItemCreateRequest, ItemNeighboursDto, ItemUpdateRequest, ReservedLabel,
    SearchNormalizer, SortingDirection, Visibility,
};
use serde::Deserialize;
use sqlx::{Postgres, QueryBuilder, Transaction};
use uuid::Uuid;

use crate::api::content_negotiation::{
    collection_response, item_response, MergePatchJson, PageMeta, PaginationParams, ResponseFormat,
};
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::collection::CollectionRow;
use crate::models::item::ItemRow;
use crate::models::tag::TagRow;
use crate::routes::collections::{
    extract_multipart_file, hydrate_collection_dtos, COLLECTION_SELECT_COLUMNS,
};
use crate::routes::tags::{AutocompleteQuery, TAG_SELECT_COLUMNS_ALIASED};
use crate::services::advanced_search::NUMBER_PATTERN;
use crate::services::cached_values::recompute_user_collections_cached_values;
use crate::services::item_list::{item_neighbours, ItemList};
use crate::services::like_pattern::contains_pattern;
use crate::services::logging::{log_create, log_delete, CLASS_ITEM};
use crate::services::source_address::{new_source_address, updated_source_address};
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

/// The name of the field that a sort setting stands for, unless it stands for a built-in column.
pub fn sort_field(sort: Option<&str>) -> Option<&str> {
    sort.map(str::trim).filter(|name| {
        !matches!(
            *name,
            "" | "name" | "createdAt" | "created_at" | ReservedLabel::QUANTITY
        )
    })
}

/// The value of a field `d` for sorting, as the columns `number` and `text`. One of them is NULL.
///
/// PostgreSQL cannot convert numbers with more than 16383 decimal places. The first digits of such a
/// long number are enough.
pub fn sort_value_columns() -> String {
    let is_number =
        format!("d.type IN ('number', 'price', 'rating') AND d.value ~ '{NUMBER_PATTERN}'");
    format!(
        "CASE WHEN {is_number} THEN LEFT(d.value, 16000)::numeric END AS number, \
         CASE WHEN {is_number} THEN NULL ELSE COALESCE(d.value, '') END COLLATE koi_natural AS text"
    )
}

/// Joins the value that `push_item_order_clause` needs. It belongs directly after `koi_item i`,
/// with the same `sort`.
///
/// `visibilities` limits the fields to those that a visitor may see, so that the order does not
/// tell anything about other values; `None` is for the owner.
pub fn push_item_sort_join(
    qb: &mut QueryBuilder<'_, Postgres>,
    sort: Option<&str>,
    visibilities: Option<&[String]>,
) {
    let Some(label) = sort_field(sort) else {
        return;
    };
    let columns = sort_value_columns();
    // `OFFSET 0` makes PostgreSQL look up the fields by item. Without statistics, for example after
    // an import, it could read all fields with this label or visibility for every item.
    qb.push(format!(
        " LEFT JOIN LATERAL (SELECT {columns} \
          FROM (SELECT * FROM koi_datum WHERE item_id = i.id OFFSET 0) d WHERE d.label = "
    ));
    qb.push_bind(label.to_string());
    if let Some(visibilities) = visibilities {
        qb.push(" AND d.final_visibility = ANY(");
        qb.push_bind(visibilities.to_vec()).push(")");
    }
    qb.push(" ORDER BY d.position ASC NULLS LAST, d.id ASC LIMIT 1) sort_field ON TRUE");
}

/// Appends item ordering to a `QueryBuilder` whose `koi_item` table is aliased as `i`, followed by
/// `push_item_sort_join`. Supports built-in columns (`name`, `createdAt`, `koi-quantity`) as well as
/// arbitrary custom `Datum` labels: first numbers by value, then texts, then items without the field.
///
/// The order never leaves two items equal, because the links between items depend on it.
pub fn push_item_order_clause(
    qb: &mut QueryBuilder<'_, Postgres>,
    sort: Option<&str>,
    direction: Option<&str>,
) {
    let dir = direction
        .and_then(|d| SortingDirection::from_str(d).ok())
        .unwrap_or(SortingDirection::Asc)
        .as_str();

    qb.push(" ORDER BY ");
    if sort_field(sort).is_some() {
        qb.push(format!(
            "sort_field.number {dir} NULLS LAST, sort_field.text {dir} NULLS LAST, \
             i.name COLLATE koi_natural ASC, i.id ASC"
        ));
        return;
    }
    qb.push(match sort.map(str::trim) {
        Some(ReservedLabel::QUANTITY) => {
            format!("i.quantity {dir}, i.name COLLATE koi_natural ASC, i.id ASC")
        }
        Some("createdAt" | "created_at") => format!("i.created_at {dir}, i.id {dir}"),
        _ => format!("i.name COLLATE koi_natural {dir}, i.id {dir}"),
    });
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
    RawQuery(raw_query): RawQuery,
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
        "SELECT {ITEM_SELECT_COLUMNS_ALIASED} FROM koi_item i"
    ));
    push_item_sort_join(&mut select_qb, query.sort.as_deref(), None);
    select_qb.push(" WHERE i.owner_id = ");
    select_qb.push_bind(&owner_id);

    if let Some(ref norm) = normalized_name {
        let pattern = contains_pattern(norm);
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
            query: raw_query.as_deref(),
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

    let scraped_from_url = new_source_address(payload.scraped_from_url)?;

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
            visibility, parent_visibility, final_visibility, created_at, scraped_from_url \
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, NULL, NULL, NULL, 0, $8, $9, $10, $11, $12) \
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
        .bind(&scraped_from_url)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to create item: {err}")))?;

    log_create(&mut tx, &owner_id, &id, &name, CLASS_ITEM).await?;

    if let Some(ref tag_iris) = payload.tags {
        sync_item_tags(&mut tx, &owner_id, &id, tag_iris).await?;
    }
    if let Some(ref related_iris) = payload.related_items {
        sync_item_related_items(&mut tx, &owner_id, &id, related_iris).await?;
    }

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

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ItemGetQuery {
    pub include: Option<String>,
}

/// `GET /api/items/{id}`
pub async fn get_item(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    Query(query): Query<ItemGetQuery>,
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

    let mut dto = row.to_dto();
    let wants_all_related = query
        .include
        .as_deref()
        .is_some_and(|inc| inc.split(',').any(|p| p.trim() == "all_related_items"));
    if wants_all_related {
        let rel_sql = format!(
            "SELECT {ITEM_SELECT_COLUMNS_ALIASED} FROM koi_item i \
             WHERE i.owner_id = $2 AND i.id <> $1 \
               AND EXISTS ( \
                 SELECT 1 FROM koi_item_related_item r \
                 WHERE (r.item_id = $1 AND r.related_item_id = i.id) \
                    OR (r.related_item_id = $1 AND r.item_id = i.id) \
               ) \
             ORDER BY i.name COLLATE koi_natural ASC, i.id ASC"
        );
        let rel_rows: Vec<ItemRow> = sqlx::query_as(&rel_sql)
            .bind(&trimmed_id)
            .bind(&owner_id)
            .fetch_all(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
        dto.all_related_items = Some(rel_rows.iter().map(ItemRow::to_dto).collect());
    }

    let iri = item_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Item", &iri, &dto))
}

/// `GET /api/items/{id}/neighbours` (SPA helper): the previous and next item of the collection.
pub async fn get_item_neighbours(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<ItemNeighboursDto>, ApiError> {
    let owner_id = auth.user.id.trim();
    let id = id.trim();
    let collection_id: Option<String> =
        sqlx::query_scalar("SELECT collection_id FROM koi_item WHERE id = $1 AND owner_id = $2")
            .bind(id)
            .bind(owner_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .ok_or_else(|| ApiError::not_found("Not Found"))?;
    let Some(collection_id) = collection_id else {
        return Ok(Json(ItemNeighboursDto::default()));
    };
    let list = ItemList::Collection(&collection_id);
    item_neighbours(&state.pool, owner_id, list, id, None)
        .await
        .map(Json)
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
    let scraped_from_url =
        updated_source_address(payload.scraped_from_url, existing.scraped_from_url.clone())?;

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
             final_visibility = $11, updated_at = $12, scraped_from_url = $13 \
         WHERE id = $14 AND owner_id = $15 \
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
        .bind(&scraped_from_url)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to update item: {err}")))?;

    if let Some(ref tag_iris) = payload.tags {
        sync_item_tags(&mut tx, &owner_id, &trimmed_id, tag_iris).await?;
    }
    if let Some(ref related_iris) = payload.related_items {
        sync_item_related_items(&mut tx, &owner_id, &trimmed_id, related_iris).await?;
    }

    if visibility_changed {
        cascade_item_data_visibility(&mut tx, &trimmed_id, final_visibility).await?;
    }
    // Price totals count each copy
    if visibility_changed || collection_changed || quantity != existing.quantity {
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

fn extract_unique_ids(iris: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    for raw in iris {
        let id = extract_id_from_iri(raw.trim()).trim().to_string();
        if !id.is_empty() && seen.insert(id.clone()) {
            ids.push(id);
        }
    }
    ids
}

async fn sync_item_tags(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
    item_id: &str,
    tag_iris: &[String],
) -> Result<(), ApiError> {
    let tag_ids = extract_unique_ids(tag_iris);

    for tid in &tag_ids {
        let exists: Option<String> =
            sqlx::query_scalar("SELECT id FROM koi_tag WHERE id = $1 AND owner_id = $2")
                .bind(tid)
                .bind(owner_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
        if exists.is_none() {
            return Err(ApiError::unprocessable(
                "tags: Tag not found.",
                vec![ConstraintViolation {
                    property_path: "tags".to_string(),
                    message: "Tag not found.".to_string(),
                    code: None,
                }],
            ));
        }
    }

    sqlx::query("DELETE FROM koi_item_tag WHERE item_id = $1")
        .bind(item_id)
        .execute(&mut **tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to clear item tags: {err}")))?;

    for tid in &tag_ids {
        sqlx::query(
            "INSERT INTO koi_item_tag (item_id, tag_id) VALUES ($1, $2) \
             ON CONFLICT (item_id, tag_id) DO NOTHING",
        )
        .bind(item_id)
        .bind(tid)
        .execute(&mut **tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to attach item tag: {err}")))?;
    }

    Ok(())
}

async fn sync_item_related_items(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
    item_id: &str,
    related_iris: &[String],
) -> Result<(), ApiError> {
    let related_ids = extract_unique_ids(related_iris);

    for rid in &related_ids {
        if rid == item_id {
            return Err(ApiError::unprocessable(
                "relatedItems: An item cannot be related to itself.",
                vec![ConstraintViolation {
                    property_path: "relatedItems".to_string(),
                    message: "An item cannot be related to itself.".to_string(),
                    code: None,
                }],
            ));
        }
        let exists: Option<String> =
            sqlx::query_scalar("SELECT id FROM koi_item WHERE id = $1 AND owner_id = $2")
                .bind(rid)
                .bind(owner_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
        if exists.is_none() {
            return Err(ApiError::unprocessable(
                "relatedItems: Related item not found.",
                vec![ConstraintViolation {
                    property_path: "relatedItems".to_string(),
                    message: "Related item not found.".to_string(),
                    code: None,
                }],
            ));
        }
    }

    sqlx::query("DELETE FROM koi_item_related_item WHERE item_id = $1")
        .bind(item_id)
        .execute(&mut **tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to clear related items: {err}")))?;

    for rid in &related_ids {
        sqlx::query(
            "INSERT INTO koi_item_related_item (item_id, related_item_id) VALUES ($1, $2) \
             ON CONFLICT (item_id, related_item_id) DO NOTHING",
        )
        .bind(item_id)
        .bind(rid)
        .execute(&mut **tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to attach related item: {err}")))?;
    }

    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
pub struct ItemTagsQuery {
    pub label: Option<String>,
    pub page: Option<u64>,
    #[serde(alias = "itemsPerPage")]
    pub items_per_page: Option<u64>,
}

impl ItemTagsQuery {
    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            page: self.page,
            items_per_page: self.items_per_page,
        }
    }
}

/// `GET /api/items/{id}/tags`
/// Cross-user queries return `200 OK` with `totalItems: 0, member: []` (Legacy API Platform parity).
pub async fn list_item_tags(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Path(id): Path<String>,
    Query(query): Query<ItemTagsQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let item_id = id.trim().to_string();
    let pagination = query.pagination();
    let normalized_label = query
        .label
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(SearchNormalizer::normalize);

    let mut count_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
        "SELECT COUNT(*)::bigint FROM koi_tag t \
         INNER JOIN koi_item_tag it ON it.tag_id = t.id \
         WHERE it.item_id = ",
    );
    count_qb.push_bind(&item_id);
    count_qb.push(" AND t.owner_id = ");
    count_qb.push_bind(&owner_id);

    let mut select_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
        "SELECT {TAG_SELECT_COLUMNS_ALIASED} FROM koi_tag t \
         INNER JOIN koi_item_tag it ON it.tag_id = t.id \
         WHERE it.item_id = "
    ));
    select_qb.push_bind(&item_id);
    select_qb.push(" AND t.owner_id = ");
    select_qb.push_bind(&owner_id);

    if let Some(ref norm) = normalized_label {
        let pattern = contains_pattern(norm);
        count_qb.push(" AND t.normalized_label LIKE ");
        count_qb.push_bind(pattern.clone());
        select_qb.push(" AND t.normalized_label LIKE ");
        select_qb.push_bind(pattern);
    }

    select_qb.push(" ORDER BY t.label COLLATE koi_natural ASC, t.id ASC LIMIT ");
    select_qb.push_bind(pagination.items_per_page() as i64);
    select_qb.push(" OFFSET ");
    select_qb.push_bind(pagination.offset() as i64);

    let total: i64 = count_qb
        .build_query_scalar()
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let rows: Vec<TagRow> = select_qb
        .build_query_as()
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos: Vec<_> = rows.iter().map(TagRow::to_dto).collect();
    let base_path = format!("/api/items/{item_id}/tags");
    Ok(collection_response(
        format,
        "Tag",
        &base_path,
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |t| tag_iri(&t.id),
    ))
}

#[derive(Debug, Clone, Deserialize)]
pub struct RelatedItemsQuery {
    pub name: Option<String>,
    pub page: Option<u64>,
    #[serde(alias = "itemsPerPage")]
    pub items_per_page: Option<u64>,
}

impl RelatedItemsQuery {
    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            page: self.page,
            items_per_page: self.items_per_page,
        }
    }
}

/// `GET /api/items/{id}/related_items`
/// Returns **ONLY the owning side** (`WHERE r.item_id = $1`) for exact Legacy API Platform parity.
/// Cross-user queries return `200 OK` with `totalItems: 0, member: []`.
pub async fn list_item_related_items(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Path(id): Path<String>,
    Query(query): Query<RelatedItemsQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let item_id = id.trim().to_string();
    let pagination = query.pagination();
    let normalized_name = query
        .name
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(SearchNormalizer::normalize);

    let mut count_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
        "SELECT COUNT(*)::bigint FROM koi_item i \
         INNER JOIN koi_item_related_item r ON r.related_item_id = i.id \
         WHERE r.item_id = ",
    );
    count_qb.push_bind(&item_id);
    count_qb.push(" AND i.owner_id = ");
    count_qb.push_bind(&owner_id);

    let mut select_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
        "SELECT {ITEM_SELECT_COLUMNS_ALIASED} FROM koi_item i \
         INNER JOIN koi_item_related_item r ON r.related_item_id = i.id \
         WHERE r.item_id = "
    ));
    select_qb.push_bind(&item_id);
    select_qb.push(" AND i.owner_id = ");
    select_qb.push_bind(&owner_id);

    if let Some(ref norm) = normalized_name {
        let pattern = contains_pattern(norm);
        count_qb.push(" AND i.normalized_name LIKE ");
        count_qb.push_bind(pattern.clone());
        select_qb.push(" AND i.normalized_name LIKE ");
        select_qb.push_bind(pattern);
    }

    select_qb.push(" ORDER BY i.name COLLATE koi_natural ASC, i.id ASC LIMIT ");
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
    let base_path = format!("/api/items/{item_id}/related_items");
    Ok(collection_response(
        format,
        "Item",
        &base_path,
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |i| item_iri(&i.id),
    ))
}

/// `GET /api/items/{id}/all-related-items` (SPA helper)
/// Returns the **symmetric union** (`item_id = $1 OR related_item_id = $1`, `getAllRelatedItems()` parity).
pub async fn list_item_all_related_items(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Path(id): Path<String>,
    Query(query): Query<RelatedItemsQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let item_id = id.trim().to_string();
    let pagination = query.pagination();

    let count_sql = "SELECT COUNT(*)::bigint FROM koi_item i \
         WHERE i.owner_id = $2 AND i.id <> $1 \
           AND EXISTS ( \
             SELECT 1 FROM koi_item_related_item r \
             WHERE (r.item_id = $1 AND r.related_item_id = i.id) \
                OR (r.related_item_id = $1 AND r.item_id = i.id) \
           )";
    let total: i64 = sqlx::query_scalar(count_sql)
        .bind(&item_id)
        .bind(&owner_id)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let select_sql = format!(
        "SELECT {ITEM_SELECT_COLUMNS_ALIASED} FROM koi_item i \
         WHERE i.owner_id = $2 AND i.id <> $1 \
           AND EXISTS ( \
             SELECT 1 FROM koi_item_related_item r \
             WHERE (r.item_id = $1 AND r.related_item_id = i.id) \
                OR (r.related_item_id = $1 AND r.item_id = i.id) \
           ) \
         ORDER BY i.name COLLATE koi_natural ASC, i.id ASC LIMIT $3 OFFSET $4"
    );
    let rows: Vec<ItemRow> = sqlx::query_as(&select_sql)
        .bind(&item_id)
        .bind(&owner_id)
        .bind(pagination.items_per_page() as i64)
        .bind(pagination.offset() as i64)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos: Vec<_> = rows.iter().map(ItemRow::to_dto).collect();
    let base_path = format!("/api/items/{item_id}/all-related-items");
    Ok(collection_response(
        format,
        "Item",
        &base_path,
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |i| item_iri(&i.id),
    ))
}

/// `GET /api/items/autocomplete?q=...` (SPA helper)
pub async fn autocomplete_items(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<AutocompleteQuery>,
) -> Result<Json<Vec<ItemAutocompleteItem>>, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let normalized = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(SearchNormalizer::normalize);

    #[derive(sqlx::FromRow)]
    struct Row {
        id: String,
        name: String,
        collection_id: Option<String>,
    }

    let rows: Vec<Row> = if let Some(norm) = normalized {
        let pattern = contains_pattern(&norm);
        sqlx::query_as(
            "SELECT id, name, collection_id FROM koi_item \
             WHERE owner_id = $1 AND normalized_name LIKE $2 \
             ORDER BY name COLLATE koi_natural ASC, id ASC LIMIT 20",
        )
        .bind(&owner_id)
        .bind(&pattern)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    } else {
        sqlx::query_as(
            "SELECT id, name, collection_id FROM koi_item \
             WHERE owner_id = $1 \
             ORDER BY name COLLATE koi_natural ASC, id ASC LIMIT 20",
        )
        .bind(&owner_id)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    };

    let items = rows
        .into_iter()
        .map(|r| ItemAutocompleteItem {
            id: r.id.trim().to_string(),
            name: r.name,
            collection_id: r
                .collection_id
                .as_deref()
                .map(str::trim)
                .unwrap_or_default()
                .to_string(),
        })
        .collect();

    Ok(Json(items))
}

/// Computes owning-side related item IDs from directed `(item_id, related_item_id)` edges.
pub fn owning_related_ids<'a>(edges: &'a [(&'a str, &'a str)], item_id: &str) -> Vec<&'a str> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for &(from, to) in edges {
        if from == item_id && to != item_id && seen.insert(to) {
            out.push(to);
        }
    }
    out
}

/// Computes symmetric union of related item IDs (`relatedItems ∪ relatedTo`) from directed edges.
pub fn symmetric_related_ids<'a>(edges: &'a [(&'a str, &'a str)], item_id: &str) -> Vec<&'a str> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for &(from, to) in edges {
        if from == item_id && to != item_id && seen.insert(to) {
            out.push(to);
        } else if to == item_id && from != item_id && seen.insert(from) {
            out.push(from);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owning_vs_symmetric_related_items() {
        let edges = vec![("A", "B"), ("C", "A"), ("A", "D"), ("B", "D")];

        // Owning side for A: only outgoing edges (B, D)
        assert_eq!(owning_related_ids(&edges, "A"), vec!["B", "D"]);
        // Owning side for B: only outgoing edge (D), NOT A
        assert_eq!(owning_related_ids(&edges, "B"), vec!["D"]);
        // Owning side for D: empty
        assert!(owning_related_ids(&edges, "D").is_empty());

        // Symmetric union for A: B, C, D
        assert_eq!(symmetric_related_ids(&edges, "A"), vec!["B", "C", "D"]);
        // Symmetric union for B: A, D
        assert_eq!(symmetric_related_ids(&edges, "B"), vec!["A", "D"]);
        // Symmetric union for D: A, B
        assert_eq!(symmetric_related_ids(&edges, "D"), vec!["A", "B"]);
    }

    #[test]
    fn symmetric_related_items_deduplicates_bidirectional_and_ignores_self() {
        let edges = vec![("A", "B"), ("B", "A"), ("A", "A")];
        assert_eq!(owning_related_ids(&edges, "A"), vec!["B"]);
        assert_eq!(symmetric_related_ids(&edges, "A"), vec!["B"]);
        assert_eq!(symmetric_related_ids(&edges, "B"), vec!["A"]);
    }
}
