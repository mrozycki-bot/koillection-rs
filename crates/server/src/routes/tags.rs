use std::collections::HashSet;
use std::str::FromStr;

use axum::extract::{Multipart, Path, Query, RawQuery, State};
use axum::response::Response;
use axum::Json;
use chrono::Utc;
use http::StatusCode;
use koillection_shared::{
    extract_id_from_iri, item_iri, tag_category_iri, tag_iri, BatchTaggingRequest,
    BatchTaggingResponse, ConstraintViolation, DeleteUnusedTagsResponse,
    DisplayConfigurationSpaDto, Feature, SearchNormalizer, TagAutocompleteItem, TagCreateRequest,
    TagDto, TagUpdateRequest, TagUsageCategoryDto, TagUsageDto, TagUsagePageDto, UnusedTagsDto,
    Visibility,
};
use serde::Deserialize;
use sqlx::{Postgres, QueryBuilder, Transaction};
use uuid::Uuid;

use crate::api::content_negotiation::{
    collection_response, item_response, MergePatchJson, PageMeta, PaginationParams, ResponseFormat,
};
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::item::ItemRow;
use crate::models::tag::{TagCategoryRow, TagRow};
use crate::routes::collections::extract_multipart_file;
use crate::routes::display_configurations::{
    fetch_display_configuration, insert_display_configuration,
};
use crate::routes::items::{
    push_item_order_clause, push_item_sort_join, ITEM_SELECT_COLUMNS_ALIASED,
};
use crate::routes::tag_categories::TAG_CATEGORY_SELECT_COLUMNS;
use crate::services::features::require_feature;
use crate::services::lent_items::add_lent_marks;
use crate::services::like_pattern::contains_pattern;
use crate::services::logging::{log_create, log_delete, CLASS_TAG};
use crate::services::upload::{save_image_with_small_thumbnail, unlink_upload};
use crate::state::AppState;

pub const TAG_SELECT_COLUMNS: &str = "id, owner_id, category_id, items_display_configuration_id, \
    label, normalized_label, description, image, image_small_thumbnail, seen_counter, \
    visibility, created_at, updated_at";

pub const TAG_SELECT_COLUMNS_ALIASED: &str =
    "t.id, t.owner_id, t.category_id, t.items_display_configuration_id, \
    t.label, t.normalized_label, t.description, t.image, t.image_small_thumbnail, \
    t.seen_counter, t.visibility, t.created_at, t.updated_at";

#[derive(Debug, Clone, Deserialize)]
pub struct TagListQuery {
    pub label: Option<String>,
    pub category: Option<String>,
    pub page: Option<u64>,
    #[serde(alias = "itemsPerPage")]
    pub items_per_page: Option<u64>,
}

impl TagListQuery {
    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            page: self.page,
            items_per_page: self.items_per_page,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct TagItemsQuery {
    pub name: Option<String>,
    pub sort: Option<String>,
    pub direction: Option<String>,
    pub page: Option<u64>,
    #[serde(alias = "itemsPerPage")]
    pub items_per_page: Option<u64>,
    /// Adds whether the items are lent. Not part of the Legacy API.
    #[serde(default, rename = "withLoans")]
    pub with_loans: bool,
}

impl TagItemsQuery {
    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            page: self.page,
            items_per_page: self.items_per_page,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct AutocompleteQuery {
    pub q: Option<String>,
}

/// Normalizes and deduplicates raw batch-tagging input strings, preserving first-seen order.
pub fn normalize_batch_tag_inputs(raw_tags: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in raw_tags {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = SearchNormalizer::normalize(trimmed);
        if seen.insert(key) {
            out.push(trimmed.to_string());
        }
    }
    out
}

/// `GET /api/tags`
pub async fn list_tags(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Query(query): Query<TagListQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let pagination = query.pagination();
    let normalized_label = query
        .label
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(SearchNormalizer::normalize);

    let mut count_qb: QueryBuilder<'_, Postgres> =
        QueryBuilder::new("SELECT COUNT(*)::bigint FROM koi_tag WHERE owner_id = ");
    count_qb.push_bind(&owner_id);

    let mut select_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
        "SELECT {TAG_SELECT_COLUMNS} FROM koi_tag WHERE owner_id = "
    ));
    select_qb.push_bind(&owner_id);

    if let Some(ref norm) = normalized_label {
        let pattern = contains_pattern(norm);
        count_qb.push(" AND normalized_label LIKE ");
        count_qb.push_bind(pattern.clone());
        select_qb.push(" AND normalized_label LIKE ");
        select_qb.push_bind(pattern);
    }

    if let Some(ref cat_param) = query.category {
        let trimmed = cat_param.trim();
        if trimmed.eq_ignore_ascii_case("null") {
            count_qb.push(" AND category_id IS NULL");
            select_qb.push(" AND category_id IS NULL");
        } else if !trimmed.is_empty() {
            let cid = extract_id_from_iri(trimmed).to_string();
            count_qb.push(" AND category_id = ");
            count_qb.push_bind(cid.clone());
            select_qb.push(" AND category_id = ");
            select_qb.push_bind(cid);
        }
    }

    select_qb.push(" ORDER BY label COLLATE koi_natural ASC, id ASC LIMIT ");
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
    Ok(collection_response(
        format,
        "Tag",
        "/api/tags",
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

/// `GET /api/tags/usage` (web app only: the tags with their categories and numbers of items, most
/// used first like on the tags page of PHP)
pub async fn list_tag_usage(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<TagListQuery>,
) -> Result<Json<TagUsagePageDto>, ApiError> {
    require_feature(&auth.user, Feature::Tags)?;

    let owner_id = auth.user.id.trim();
    let pagination = query.pagination();
    let label = SearchNormalizer::normalize(query.label.as_deref().unwrap_or_default().trim());
    let label_pattern = contains_pattern(&label);

    let (total, total_items): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM koi_tag \
                 WHERE owner_id = $1 AND ($2 = '%%' OR normalized_label LIKE $2)), \
                (SELECT COUNT(*) FROM koi_item WHERE owner_id = $1)",
    )
    .bind(owner_id)
    .bind(&label_pattern)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    #[derive(sqlx::FromRow)]
    struct TagUsageRow {
        id: String,
        label: String,
        description: Option<String>,
        category_id: Option<String>,
        category_label: Option<String>,
        category_color: Option<String>,
        item_count: i64,
    }

    let rows: Vec<TagUsageRow> = sqlx::query_as(
        "SELECT t.id, t.label, t.description, c.id AS category_id, c.label AS category_label, \
                c.color AS category_color, COUNT(it.item_id) AS item_count \
         FROM koi_tag t \
         LEFT JOIN koi_tag_category c ON c.id = t.category_id \
         LEFT JOIN koi_item_tag it ON it.tag_id = t.id \
         WHERE t.owner_id = $1 AND ($2 = '%%' OR t.normalized_label LIKE $2) \
         GROUP BY t.id, c.id \
         ORDER BY item_count DESC, t.label COLLATE koi_natural ASC, t.id ASC LIMIT $3 OFFSET $4",
    )
    .bind(owner_id)
    .bind(&label_pattern)
    .bind(pagination.items_per_page() as i64)
    .bind(pagination.offset() as i64)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let tags = rows
        .into_iter()
        .map(|row| TagUsageDto {
            id: row.id.trim().to_string(),
            label: row.label,
            description: row.description,
            category: row
                .category_id
                .zip(row.category_label)
                .zip(row.category_color)
                .map(|((id, label), color)| TagUsageCategoryDto {
                    id: id.trim().to_string(),
                    label,
                    color,
                }),
            item_count: row.item_count.unsigned_abs(),
        })
        .collect();
    Ok(Json(TagUsagePageDto {
        tags,
        total: total.unsigned_abs(),
        total_items: total_items.unsigned_abs(),
    }))
}

async fn insert_tag_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
    label: &str,
    description: Option<&str>,
    category_id: Option<&str>,
    visibility: &str,
) -> Result<TagRow, ApiError> {
    let items_dc = insert_display_configuration(tx, owner_id, None).await?;
    let id = Uuid::now_v7().to_string();
    let normalized_label = SearchNormalizer::normalize(label);
    let now = Utc::now().naive_utc();

    let sql = format!(
        "INSERT INTO koi_tag ( \
            id, owner_id, category_id, items_display_configuration_id, \
            label, normalized_label, description, image, image_small_thumbnail, \
            seen_counter, visibility, created_at \
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, NULL, NULL, 0, $8, $9) \
         RETURNING {TAG_SELECT_COLUMNS}"
    );

    let row = sqlx::query_as::<_, TagRow>(&sql)
        .bind(&id)
        .bind(owner_id)
        .bind(category_id)
        .bind(items_dc.id.trim())
        .bind(label)
        .bind(&normalized_label)
        .bind(description)
        .bind(visibility)
        .bind(now)
        .fetch_one(&mut **tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to create tag: {err}")))?;

    log_create(tx, owner_id, &id, label, CLASS_TAG).await?;

    Ok(row)
}

/// `POST /api/tags`
pub async fn create_tag(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    MergePatchJson(payload): MergePatchJson<TagCreateRequest>,
) -> Result<Response, ApiError> {
    let label = payload.label.trim().to_string();
    if label.is_empty() {
        return Err(ApiError::unprocessable(
            "label: This value should not be blank.",
            vec![ConstraintViolation {
                property_path: "label".to_string(),
                message: "This value should not be blank.".to_string(),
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
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let category_id = match payload
        .category
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => {
            let cid = extract_id_from_iri(raw).to_string();
            let exists: Option<String> = sqlx::query_scalar(
                "SELECT id FROM koi_tag_category WHERE id = $1 AND owner_id = $2",
            )
            .bind(&cid)
            .bind(&owner_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
            if exists.is_none() {
                return Err(ApiError::unprocessable(
                    "category: Tag category not found.",
                    vec![ConstraintViolation {
                        property_path: "category".to_string(),
                        message: "Tag category not found.".to_string(),
                        code: None,
                    }],
                ));
            }
            Some(cid)
        }
        None => None,
    };

    let row = insert_tag_in_tx(
        &mut tx,
        &owner_id,
        &label,
        payload.description.as_deref(),
        category_id.as_deref(),
        &visibility,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    let dto = row.to_dto();
    let iri = tag_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Tag",
        &iri,
        &dto,
    ))
}

/// `GET /api/tags/{id}`
pub async fn get_tag(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let sql = format!(
        "UPDATE koi_tag \
         SET seen_counter = seen_counter + 1 \
         WHERE id = $1 AND owner_id = $2 \
         RETURNING {TAG_SELECT_COLUMNS}"
    );
    let row = sqlx::query_as::<_, TagRow>(&sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = tag_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Tag", &iri, &dto))
}

/// `PUT /api/tags/{id}` & `PATCH /api/tags/{id}`
pub async fn update_tag(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    MergePatchJson(payload): MergePatchJson<TagUpdateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let select_sql =
        format!("SELECT {TAG_SELECT_COLUMNS} FROM koi_tag WHERE id = $1 AND owner_id = $2");
    let existing = sqlx::query_as::<_, TagRow>(&select_sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let label = match payload.label {
        Some(l) => {
            let trimmed = l.trim().to_string();
            if trimmed.is_empty() {
                return Err(ApiError::unprocessable(
                    "label: This value should not be blank.",
                    vec![ConstraintViolation {
                        property_path: "label".to_string(),
                        message: "This value should not be blank.".to_string(),
                        code: None,
                    }],
                ));
            }
            trimmed
        }
        None => existing.label.clone(),
    };
    let normalized_label = SearchNormalizer::normalize(&label);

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

    let category_id = match payload.category {
        Some(Some(raw)) if !raw.trim().is_empty() => {
            let cid = extract_id_from_iri(raw.trim()).to_string();
            let exists: Option<String> = sqlx::query_scalar(
                "SELECT id FROM koi_tag_category WHERE id = $1 AND owner_id = $2",
            )
            .bind(&cid)
            .bind(&owner_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
            if exists.is_none() {
                return Err(ApiError::unprocessable(
                    "category: Tag category not found.",
                    vec![ConstraintViolation {
                        property_path: "category".to_string(),
                        message: "Tag category not found.".to_string(),
                        code: None,
                    }],
                ));
            }
            Some(cid)
        }
        Some(_) => None,
        None => existing.trimmed_category_id(),
    };

    let mut files_to_unlink: Vec<String> = Vec::new();
    let (new_image, new_small) = if payload.delete_image == Some(true) {
        if let Some(p) = existing.image.clone() {
            files_to_unlink.push(p);
        }
        if let Some(p) = existing.image_small_thumbnail.clone() {
            files_to_unlink.push(p);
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
        "UPDATE koi_tag \
         SET label = $1, normalized_label = $2, description = $3, category_id = $4, \
             image = $5, image_small_thumbnail = $6, visibility = $7, updated_at = $8 \
         WHERE id = $9 AND owner_id = $10 \
         RETURNING {TAG_SELECT_COLUMNS}"
    );
    let updated = sqlx::query_as::<_, TagRow>(&update_sql)
        .bind(&label)
        .bind(&normalized_label)
        .bind(&description)
        .bind(&category_id)
        .bind(&new_image)
        .bind(&new_small)
        .bind(&visibility)
        .bind(now)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to update tag: {err}")))?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    for p in files_to_unlink {
        unlink_upload(&state.config.uploads_dir, Some(&p));
    }

    let dto = updated.to_dto();
    let iri = tag_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Tag", &iri, &dto))
}

/// `DELETE /api/tags/{id}`
pub async fn delete_tag(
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
        format!("SELECT {TAG_SELECT_COLUMNS} FROM koi_tag WHERE id = $1 AND owner_id = $2");
    let existing = sqlx::query_as::<_, TagRow>(&select_sql)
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
    ]
    .into_iter()
    .flatten()
    {
        files_to_unlink.push(p);
    }

    let dc_id = existing.trimmed_items_dc_id();

    sqlx::query("DELETE FROM koi_item_tag WHERE tag_id = $1")
        .bind(&trimmed_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query("DELETE FROM koi_tag WHERE id = $1 AND owner_id = $2")
        .bind(&trimmed_id)
        .bind(&owner_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to delete tag: {err}")))?;

    if let Some(dc) = dc_id {
        sqlx::query("DELETE FROM koi_display_configuration WHERE id = $1")
            .bind(&dc)
            .execute(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    }

    log_delete(&mut tx, &owner_id, &trimmed_id, &existing.label, CLASS_TAG).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    for p in files_to_unlink {
        unlink_upload(&state.config.uploads_dir, Some(&p));
    }

    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/tags/{id}/image` (multipart field `file`, returns `201 Created`)
pub async fn upload_tag_image(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let select_sql =
        format!("SELECT {TAG_SELECT_COLUMNS} FROM koi_tag WHERE id = $1 AND owner_id = $2");
    let existing = sqlx::query_as::<_, TagRow>(&select_sql)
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

    let paths = save_image_with_small_thumbnail(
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
        "UPDATE koi_tag \
         SET image = $1, image_small_thumbnail = $2, updated_at = $3 \
         WHERE id = $4 AND owner_id = $5 \
         RETURNING {TAG_SELECT_COLUMNS}"
    );
    let updated = sqlx::query_as::<_, TagRow>(&update_sql)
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
            ApiError::internal(format!("Failed to save tag image: {err}"))
        })?;

    for old in [
        existing.image.as_deref(),
        existing.image_small_thumbnail.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if old != paths.image && Some(old) != paths.small_thumbnail.as_deref() {
            unlink_upload(&state.config.uploads_dir, Some(old));
        }
    }

    let dto = updated.to_dto();
    let iri = tag_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Tag",
        &iri,
        &dto,
    ))
}

/// `GET /api/tags/{id}/items`
/// Cross-user queries return `200 OK` with `totalItems: 0, member: []` (Legacy API Platform parity).
pub async fn list_tag_items(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Path(id): Path<String>,
    Query(query): Query<TagItemsQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let tag_id = id.trim().to_string();
    let pagination = query.pagination();
    let normalized_name = query
        .name
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(SearchNormalizer::normalize);

    let mut count_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
        "SELECT COUNT(*)::bigint FROM koi_item i \
         INNER JOIN koi_item_tag it ON it.item_id = i.id \
         WHERE it.tag_id = ",
    );
    count_qb.push_bind(&tag_id);
    count_qb.push(" AND i.owner_id = ");
    count_qb.push_bind(&owner_id);

    let mut select_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
        "SELECT {ITEM_SELECT_COLUMNS_ALIASED} FROM koi_item i"
    ));
    push_item_sort_join(&mut select_qb, query.sort.as_deref(), None);
    select_qb.push(" INNER JOIN koi_item_tag it ON it.item_id = i.id WHERE it.tag_id = ");
    select_qb.push_bind(&tag_id);
    select_qb.push(" AND i.owner_id = ");
    select_qb.push_bind(&owner_id);

    if let Some(ref norm) = normalized_name {
        let pattern = contains_pattern(norm);
        count_qb.push(" AND i.normalized_name LIKE ");
        count_qb.push_bind(pattern.clone());
        select_qb.push(" AND i.normalized_name LIKE ");
        select_qb.push_bind(pattern);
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

    let mut dtos: Vec<_> = rows.iter().map(ItemRow::to_dto).collect();
    if query.with_loans {
        add_lent_marks(&state.pool, &auth.user, &mut dtos).await?;
    }
    let base_path = format!("/api/tags/{tag_id}/items");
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

/// `GET /api/tags/{id}/category`
pub async fn get_tag_category_for_tag(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let category_id: Option<String> =
        sqlx::query_scalar("SELECT category_id FROM koi_tag WHERE id = $1 AND owner_id = $2")
            .bind(&trimmed_id)
            .bind(&owner_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();

    let Some(cid) = category_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(ApiError::not_found("Not Found"));
    };

    let sql = format!(
        "SELECT {TAG_CATEGORY_SELECT_COLUMNS} FROM koi_tag_category WHERE id = $1 AND owner_id = $2"
    );
    let cat_row = sqlx::query_as::<_, TagCategoryRow>(&sql)
        .bind(cid)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = cat_row.to_dto();
    let iri = tag_category_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::OK,
        "TagCategory",
        &iri,
        &dto,
    ))
}

/// `GET /api/tags/{id}/display-configuration` (SPA helper)
pub async fn get_tag_display_configuration(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<DisplayConfigurationSpaDto>, ApiError> {
    require_feature(&auth.user, Feature::Tags)?;
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let dc_id: Option<String> = sqlx::query_scalar(
        "SELECT items_display_configuration_id FROM koi_tag WHERE id = $1 AND owner_id = $2",
    )
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .flatten();

    let Some(dc_id) = dc_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(ApiError::not_found("Not Found"));
    };

    let dc = fetch_display_configuration(&state.pool, dc_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    Ok(Json(dc.to_spa_dto()))
}

/// Selects the tags `t` of owner `$1` that no item uses.
const UNUSED_TAGS_CONDITION: &str = "t.owner_id = $1 \
    AND NOT EXISTS (SELECT 1 FROM koi_item_tag it WHERE it.tag_id = t.id)";

/// `GET /api/tags/unused` (SPA helper): counts what `DELETE /api/tags/unused` removes.
pub async fn get_unused_tags(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<UnusedTagsDto>, ApiError> {
    require_feature(&auth.user, Feature::Tags)?;
    let sql = format!("SELECT COUNT(*) FROM koi_tag t WHERE {UNUSED_TAGS_CONDITION}");
    let count: i64 = sqlx::query_scalar(&sql)
        .bind(auth.user.id.trim())
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok(Json(UnusedTagsDto { count }))
}

/// `DELETE /api/tags/unused` (SPA helper)
pub async fn delete_unused_tags(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<DeleteUnusedTagsResponse>, ApiError> {
    require_feature(&auth.user, Feature::Tags)?;
    let owner_id = auth.user.id.trim().to_string();

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let sql = format!(
        "SELECT {TAG_SELECT_COLUMNS_ALIASED} FROM koi_tag t \
         WHERE {UNUSED_TAGS_CONDITION}"
    );
    let unused: Vec<TagRow> = sqlx::query_as(&sql)
        .bind(&owner_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut files_to_unlink: Vec<String> = Vec::new();
    let count = unused.len();

    for tag in &unused {
        let tid = tag.trimmed_id();
        if let Some(p) = tag.image.clone() {
            files_to_unlink.push(p);
        }
        if let Some(p) = tag.image_small_thumbnail.clone() {
            files_to_unlink.push(p);
        }

        sqlx::query("DELETE FROM koi_tag WHERE id = $1 AND owner_id = $2")
            .bind(&tid)
            .bind(&owner_id)
            .execute(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Failed to delete unused tag: {err}")))?;

        if let Some(dc) = tag.trimmed_items_dc_id() {
            sqlx::query("DELETE FROM koi_display_configuration WHERE id = $1")
                .bind(&dc)
                .execute(&mut *tx)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
        }

        log_delete(&mut tx, &owner_id, &tid, &tag.label, CLASS_TAG).await?;
    }

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    for p in files_to_unlink {
        unlink_upload(&state.config.uploads_dir, Some(&p));
    }

    Ok(Json(DeleteUnusedTagsResponse { deleted: count }))
}

/// `GET /api/tags/autocomplete?q=...` (SPA helper)
pub async fn autocomplete_tags(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<AutocompleteQuery>,
) -> Result<Json<Vec<TagAutocompleteItem>>, ApiError> {
    require_feature(&auth.user, Feature::Tags)?;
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
        label: String,
        color: Option<String>,
    }

    let rows: Vec<Row> = if let Some(norm) = normalized {
        let pattern = contains_pattern(&norm);
        sqlx::query_as(
            "SELECT t.id, t.label, c.color \
             FROM koi_tag t \
             LEFT JOIN koi_tag_category c ON c.id = t.category_id \
             WHERE t.owner_id = $1 AND t.normalized_label LIKE $2 \
             ORDER BY t.label COLLATE koi_natural ASC, t.id ASC LIMIT 20",
        )
        .bind(&owner_id)
        .bind(&pattern)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    } else {
        sqlx::query_as(
            "SELECT t.id, t.label, c.color \
             FROM koi_tag t \
             LEFT JOIN koi_tag_category c ON c.id = t.category_id \
             WHERE t.owner_id = $1 \
             ORDER BY t.label COLLATE koi_natural ASC, t.id ASC LIMIT 20",
        )
        .bind(&owner_id)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    };

    let items = rows
        .into_iter()
        .map(|r| TagAutocompleteItem {
            id: r.id.trim().to_string(),
            label: r.label,
            category_color: r.color,
        })
        .collect();

    Ok(Json(items))
}

/// `POST /api/collections/{id}/batch-tagging` (SPA helper)
pub async fn batch_tag_collection(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    MergePatchJson(payload): MergePatchJson<BatchTaggingRequest>,
) -> Result<Json<BatchTaggingResponse>, ApiError> {
    require_feature(&auth.user, Feature::Tags)?;
    let owner_id = auth.user.id.trim().to_string();
    let collection_id = id.trim().to_string();

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let col_exists: Option<String> =
        sqlx::query_scalar("SELECT id FROM koi_collection WHERE id = $1 AND owner_id = $2")
            .bind(&collection_id)
            .bind(&owner_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if col_exists.is_none() {
        return Err(ApiError::not_found("Not Found"));
    }

    let cleaned_inputs = normalize_batch_tag_inputs(&payload.tags);
    let mut resolved_tags: Vec<TagDto> = Vec::with_capacity(cleaned_inputs.len());
    let mut resolved_tag_ids: Vec<String> = Vec::with_capacity(cleaned_inputs.len());

    let select_by_id_sql =
        format!("SELECT {TAG_SELECT_COLUMNS} FROM koi_tag WHERE id = $1 AND owner_id = $2");
    let select_by_norm_sql = format!(
        "SELECT {TAG_SELECT_COLUMNS} FROM koi_tag \
         WHERE owner_id = $1 AND normalized_label = $2 \
         ORDER BY created_at ASC, id ASC LIMIT 1"
    );

    for entry in cleaned_inputs {
        let maybe_by_id = if entry.starts_with("/api/tags/") || Uuid::parse_str(&entry).is_ok() {
            let candidate_id = extract_id_from_iri(&entry);
            sqlx::query_as::<_, TagRow>(&select_by_id_sql)
                .bind(candidate_id)
                .bind(&owner_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        } else {
            None
        };

        let tag_row = if let Some(found) = maybe_by_id {
            found
        } else {
            let norm = SearchNormalizer::normalize(&entry);
            let existing = sqlx::query_as::<_, TagRow>(&select_by_norm_sql)
                .bind(&owner_id)
                .bind(&norm)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

            if let Some(found) = existing {
                found
            } else {
                insert_tag_in_tx(&mut tx, &owner_id, &entry, None, None, "public").await?
            }
        };

        let tid = tag_row.trimmed_id();
        if !resolved_tag_ids.contains(&tid) {
            resolved_tag_ids.push(tid);
            resolved_tags.push(tag_row.to_dto());
        }
    }

    let item_ids: Vec<String> = if payload.recursive {
        sqlx::query_scalar(
            "WITH RECURSIVE tree AS ( \
                SELECT id FROM koi_collection WHERE id = $1 AND owner_id = $2 \
                UNION ALL \
                SELECT c.id FROM koi_collection c \
                INNER JOIN tree t ON c.parent_id = t.id \
                WHERE c.owner_id = $2 \
             ) \
             SELECT i.id FROM koi_item i \
             INNER JOIN tree t ON i.collection_id = t.id \
             WHERE i.owner_id = $2",
        )
        .bind(&collection_id)
        .bind(&owner_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    } else {
        sqlx::query_scalar("SELECT id FROM koi_item WHERE collection_id = $1 AND owner_id = $2")
            .bind(&collection_id)
            .bind(&owner_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    };

    for item_id in &item_ids {
        let trimmed_item = item_id.trim();
        for tag_id in &resolved_tag_ids {
            sqlx::query(
                "INSERT INTO koi_item_tag (item_id, tag_id) VALUES ($1, $2) \
                 ON CONFLICT (item_id, tag_id) DO NOTHING",
            )
            .bind(trimmed_item)
            .bind(tag_id)
            .execute(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Failed to attach batch tag: {err}")))?;
        }
    }

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    Ok(Json(BatchTaggingResponse {
        items_tagged: item_ids.len(),
        tags_applied: resolved_tags,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_deduplicates_batch_tag_inputs() {
        let inputs = vec![
            "  Retro  ".to_string(),
            "".to_string(),
            "   ".to_string(),
            "rétro".to_string(),
            "RETRO".to_string(),
            "Édition Limitée".to_string(),
            "edition limitee".to_string(),
            "Sci-Fi".to_string(),
        ];
        let result = normalize_batch_tag_inputs(&inputs);
        assert_eq!(result, vec!["Retro", "Édition Limitée", "Sci-Fi"]);
    }

    #[test]
    fn normalizes_tag_labels_accent_and_case_insensitively() {
        assert_eq!(
            SearchNormalizer::normalize("Édition Limitée"),
            SearchNormalizer::normalize("edition limitee")
        );
        assert_eq!(
            SearchNormalizer::normalize("Édition Limitée"),
            "edition limitee"
        );
        assert!(SearchNormalizer::normalize("Édition Limitée")
            .contains(&SearchNormalizer::normalize("LIMITEE")));
    }
}
