use std::collections::HashSet;

use axum::extract::{Path, Query, RawQuery, State};
use axum::response::Response;
use chrono::Utc;
use http::StatusCode;
use koillection_shared::{
    choice_list_iri, ChoiceListCreateRequest, ChoiceListUpdateRequest, ConstraintViolation,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::api::content_negotiation::{
    collection_response, item_response, MergePatchJson, PageMeta, PaginationParams, ResponseFormat,
};
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::choice_list::ChoiceListRow;
use crate::services::logging::{log_create, log_delete, CLASS_CHOICE_LIST};
use crate::state::AppState;

pub const CHOICE_LIST_SELECT_COLUMNS: &str = "id, owner_id, name, choices, created_at, updated_at";

#[derive(Debug, Clone, Deserialize)]
pub struct ChoiceListQuery {
    pub page: Option<u64>,
    #[serde(alias = "itemsPerPage")]
    pub items_per_page: Option<u64>,
}

impl ChoiceListQuery {
    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            page: self.page,
            items_per_page: self.items_per_page,
        }
    }
}

fn validate_unique_choices(choices: &[String]) -> Result<(), ApiError> {
    let mut seen = HashSet::with_capacity(choices.len());
    for c in choices {
        if !seen.insert(c) {
            return Err(ApiError::unprocessable(
                "choices: This collection should contain only unique elements.",
                vec![ConstraintViolation {
                    property_path: "choices".to_string(),
                    message: "This collection should contain only unique elements.".to_string(),
                    code: None,
                }],
            ));
        }
    }
    Ok(())
}

/// `GET /api/choice_lists`
pub async fn list_choice_lists(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Query(query): Query<ChoiceListQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let pagination = query.pagination();

    let total: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM koi_choice_list WHERE owner_id = $1")
            .bind(&owner_id)
            .fetch_one(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let sql = format!(
        "SELECT {CHOICE_LIST_SELECT_COLUMNS} FROM koi_choice_list \
         WHERE owner_id = $1 ORDER BY name ASC, id ASC LIMIT $2 OFFSET $3"
    );
    let rows = sqlx::query_as::<_, ChoiceListRow>(&sql)
        .bind(&owner_id)
        .bind(pagination.items_per_page() as i64)
        .bind(pagination.offset() as i64)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos: Vec<_> = rows.iter().map(ChoiceListRow::to_dto).collect();
    Ok(collection_response(
        format,
        "ChoiceList",
        "/api/choice_lists",
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |cl| choice_list_iri(&cl.id),
    ))
}

/// `POST /api/choice_lists`
pub async fn create_choice_list(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    MergePatchJson(payload): MergePatchJson<ChoiceListCreateRequest>,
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

    validate_unique_choices(&payload.choices)?;

    let owner_id = auth.user.id.trim().to_string();
    let id = Uuid::now_v7().to_string();
    let now = Utc::now().naive_utc();
    let choices_json = serde_json::to_value(&payload.choices)
        .map_err(|err| ApiError::internal(format!("Serialization error: {err}")))?;

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let sql = format!(
        "INSERT INTO koi_choice_list (id, owner_id, name, choices, created_at) \
         VALUES ($1, $2, $3, $4, $5) RETURNING {CHOICE_LIST_SELECT_COLUMNS}"
    );
    let row = sqlx::query_as::<_, ChoiceListRow>(&sql)
        .bind(&id)
        .bind(&owner_id)
        .bind(&name)
        .bind(&choices_json)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to create choice list: {err}")))?;

    log_create(&mut tx, &owner_id, &id, &name, CLASS_CHOICE_LIST).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    let dto = row.to_dto();
    let iri = choice_list_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "ChoiceList",
        &iri,
        &dto,
    ))
}

/// `GET /api/choice_lists/{id}`
pub async fn get_choice_list(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let sql = format!(
        "SELECT {CHOICE_LIST_SELECT_COLUMNS} FROM koi_choice_list WHERE id = $1 AND owner_id = $2"
    );
    let row = sqlx::query_as::<_, ChoiceListRow>(&sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = choice_list_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::OK,
        "ChoiceList",
        &iri,
        &dto,
    ))
}

/// `PUT /api/choice_lists/{id}` & `PATCH /api/choice_lists/{id}`
pub async fn update_choice_list(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    MergePatchJson(payload): MergePatchJson<ChoiceListUpdateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let select_sql = format!(
        "SELECT {CHOICE_LIST_SELECT_COLUMNS} FROM koi_choice_list WHERE id = $1 AND owner_id = $2"
    );
    let existing = sqlx::query_as::<_, ChoiceListRow>(&select_sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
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

    let choices_json = match payload.choices {
        Some(ref choices) => {
            validate_unique_choices(choices)?;
            serde_json::to_value(choices)
                .map_err(|err| ApiError::internal(format!("Serialization error: {err}")))?
        }
        None => existing.choices.clone(),
    };

    let now = Utc::now().naive_utc();
    let update_sql = format!(
        "UPDATE koi_choice_list SET name = $1, choices = $2, updated_at = $3 \
         WHERE id = $4 AND owner_id = $5 RETURNING {CHOICE_LIST_SELECT_COLUMNS}"
    );
    let updated = sqlx::query_as::<_, ChoiceListRow>(&update_sql)
        .bind(&name)
        .bind(&choices_json)
        .bind(now)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to update choice list: {err}")))?;

    let dto = updated.to_dto();
    let iri = choice_list_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::OK,
        "ChoiceList",
        &iri,
        &dto,
    ))
}

/// `DELETE /api/choice_lists/{id}`
pub async fn delete_choice_list(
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
        "SELECT {CHOICE_LIST_SELECT_COLUMNS} FROM koi_choice_list WHERE id = $1 AND owner_id = $2"
    );
    let existing = sqlx::query_as::<_, ChoiceListRow>(&select_sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    // Null references on fields and data before deleting
    sqlx::query("UPDATE koi_field SET choice_list_id = NULL WHERE choice_list_id = $1")
        .bind(&trimmed_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query("UPDATE koi_datum SET choice_list_id = NULL WHERE choice_list_id = $1")
        .bind(&trimmed_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query("DELETE FROM koi_choice_list WHERE id = $1 AND owner_id = $2")
        .bind(&trimmed_id)
        .bind(&owner_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to delete choice list: {err}")))?;

    log_delete(
        &mut tx,
        &owner_id,
        &trimmed_id,
        &existing.name,
        CLASS_CHOICE_LIST,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    Ok(StatusCode::NO_CONTENT)
}
