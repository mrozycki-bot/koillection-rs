use axum::extract::{Path, Query, RawQuery, State};
use axum::response::Response;
use chrono::Utc;
use http::StatusCode;
use koillection_shared::{
    tag_category_iri, tag_iri, ConstraintViolation, SearchNormalizer, TagCategoryCreateRequest,
    TagCategoryUpdateRequest,
};
use serde::Deserialize;
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use crate::api::content_negotiation::{
    collection_response, item_response, MergePatchJson, PageMeta, PaginationParams, ResponseFormat,
};
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::tag::{TagCategoryRow, TagRow};
use crate::routes::tags::TAG_SELECT_COLUMNS;
use crate::services::color_picker::ColorPicker;
use crate::services::like_pattern::contains_pattern;
use crate::services::logging::{log_create, log_delete, CLASS_TAG_CATEGORY};
use crate::state::AppState;

pub const TAG_CATEGORY_SELECT_COLUMNS: &str =
    "id, owner_id, label, description, color, created_at, updated_at";

#[derive(Debug, Clone, Deserialize)]
pub struct TagCategoryListQuery {
    pub page: Option<u64>,
    #[serde(alias = "itemsPerPage")]
    pub items_per_page: Option<u64>,
}

impl TagCategoryListQuery {
    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            page: self.page,
            items_per_page: self.items_per_page,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct TagCategoryTagsQuery {
    pub label: Option<String>,
    pub page: Option<u64>,
    #[serde(alias = "itemsPerPage")]
    pub items_per_page: Option<u64>,
}

impl TagCategoryTagsQuery {
    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            page: self.page,
            items_per_page: self.items_per_page,
        }
    }
}

/// `GET /api/tag_categories`
pub async fn list_tag_categories(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Query(query): Query<TagCategoryListQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let pagination = query.pagination();

    let total: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM koi_tag_category WHERE owner_id = $1")
            .bind(&owner_id)
            .fetch_one(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let sql = format!(
        "SELECT {TAG_CATEGORY_SELECT_COLUMNS} FROM koi_tag_category \
         WHERE owner_id = $1 ORDER BY label COLLATE koi_natural ASC, id ASC LIMIT $2 OFFSET $3"
    );
    let rows = sqlx::query_as::<_, TagCategoryRow>(&sql)
        .bind(&owner_id)
        .bind(pagination.items_per_page() as i64)
        .bind(pagination.offset() as i64)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos: Vec<_> = rows.iter().map(TagCategoryRow::to_dto).collect();
    Ok(collection_response(
        format,
        "TagCategory",
        "/api/tag_categories",
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |c| tag_category_iri(&c.id),
    ))
}

/// `POST /api/tag_categories`
pub async fn create_tag_category(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    MergePatchJson(payload): MergePatchJson<TagCategoryCreateRequest>,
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

    let color = match payload
        .color
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => ColorPicker::normalize_tag_category_color(raw).map_err(|msg| {
            ApiError::unprocessable(
                format!("color: {msg}"),
                vec![ConstraintViolation {
                    property_path: "color".to_string(),
                    message: msg,
                    code: None,
                }],
            )
        })?,
        None => ColorPicker::pick_random_color(),
    };

    let owner_id = auth.user.id.trim().to_string();
    let id = Uuid::now_v7().to_string();
    let now = Utc::now().naive_utc();

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let sql = format!(
        "INSERT INTO koi_tag_category (id, owner_id, label, description, color, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING {TAG_CATEGORY_SELECT_COLUMNS}"
    );
    let row = sqlx::query_as::<_, TagCategoryRow>(&sql)
        .bind(&id)
        .bind(&owner_id)
        .bind(&label)
        .bind(&payload.description)
        .bind(&color)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to create tag category: {err}")))?;

    log_create(&mut tx, &owner_id, &id, &label, CLASS_TAG_CATEGORY).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    let dto = row.to_dto();
    let iri = tag_category_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "TagCategory",
        &iri,
        &dto,
    ))
}

/// `GET /api/tag_categories/{id}`
pub async fn get_tag_category(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let sql = format!(
        "SELECT {TAG_CATEGORY_SELECT_COLUMNS} FROM koi_tag_category WHERE id = $1 AND owner_id = $2"
    );
    let row = sqlx::query_as::<_, TagCategoryRow>(&sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = tag_category_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::OK,
        "TagCategory",
        &iri,
        &dto,
    ))
}

/// `PUT /api/tag_categories/{id}` & `PATCH /api/tag_categories/{id}`
pub async fn update_tag_category(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    MergePatchJson(payload): MergePatchJson<TagCategoryUpdateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let select_sql = format!(
        "SELECT {TAG_CATEGORY_SELECT_COLUMNS} FROM koi_tag_category WHERE id = $1 AND owner_id = $2"
    );
    let existing = sqlx::query_as::<_, TagCategoryRow>(&select_sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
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

    let description = match payload.description {
        Some(opt) => opt,
        None => existing.description.clone(),
    };

    let color = match payload.color {
        Some(raw) => ColorPicker::normalize_tag_category_color(&raw).map_err(|msg| {
            ApiError::unprocessable(
                format!("color: {msg}"),
                vec![ConstraintViolation {
                    property_path: "color".to_string(),
                    message: msg,
                    code: None,
                }],
            )
        })?,
        None => existing.color.clone(),
    };

    let now = Utc::now().naive_utc();
    let update_sql = format!(
        "UPDATE koi_tag_category \
         SET label = $1, description = $2, color = $3, updated_at = $4 \
         WHERE id = $5 AND owner_id = $6 \
         RETURNING {TAG_CATEGORY_SELECT_COLUMNS}"
    );
    let updated = sqlx::query_as::<_, TagCategoryRow>(&update_sql)
        .bind(&label)
        .bind(&description)
        .bind(&color)
        .bind(now)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to update tag category: {err}")))?;

    let dto = updated.to_dto();
    let iri = tag_category_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::OK,
        "TagCategory",
        &iri,
        &dto,
    ))
}

/// `DELETE /api/tag_categories/{id}`
pub async fn delete_tag_category(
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

    let select_sql = format!(
        "SELECT {TAG_CATEGORY_SELECT_COLUMNS} FROM koi_tag_category WHERE id = $1 AND owner_id = $2"
    );
    let existing = sqlx::query_as::<_, TagCategoryRow>(&select_sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    // Explicitly null category_id on tags before delete (matches ON DELETE SET NULL)
    sqlx::query("UPDATE koi_tag SET category_id = NULL WHERE category_id = $1 AND owner_id = $2")
        .bind(&trimmed_id)
        .bind(&owner_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query("DELETE FROM koi_tag_category WHERE id = $1 AND owner_id = $2")
        .bind(&trimmed_id)
        .bind(&owner_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to delete tag category: {err}")))?;

    log_delete(
        &mut tx,
        &owner_id,
        &trimmed_id,
        &existing.label,
        CLASS_TAG_CATEGORY,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/tag_categories/{id}/tags`
/// Cross-user queries return `200 OK` with `totalItems: 0, member: []` (Legacy API Platform parity).
pub async fn list_tag_category_tags(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Path(id): Path<String>,
    Query(query): Query<TagCategoryTagsQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let category_id = id.trim().to_string();
    let pagination = query.pagination();
    let normalized_label = query
        .label
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(SearchNormalizer::normalize);

    let mut count_qb: QueryBuilder<'_, Postgres> =
        QueryBuilder::new("SELECT COUNT(*)::bigint FROM koi_tag WHERE category_id = ");
    count_qb.push_bind(&category_id);
    count_qb.push(" AND owner_id = ");
    count_qb.push_bind(&owner_id);

    let mut select_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
        "SELECT {TAG_SELECT_COLUMNS} FROM koi_tag WHERE category_id = "
    ));
    select_qb.push_bind(&category_id);
    select_qb.push(" AND owner_id = ");
    select_qb.push_bind(&owner_id);

    if let Some(ref norm) = normalized_label {
        let pattern = contains_pattern(norm);
        count_qb.push(" AND normalized_label LIKE ");
        count_qb.push_bind(pattern.clone());
        select_qb.push(" AND normalized_label LIKE ");
        select_qb.push_bind(pattern);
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
    let base_path = format!("/api/tag_categories/{category_id}/tags");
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
