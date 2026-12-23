use std::str::FromStr;

use axum::extract::{Path, Query, RawQuery, State};
use axum::response::Response;
use chrono::Utc;
use http::StatusCode;
use koillection_shared::{
    extract_id_from_iri, field_iri, template_iri, ConstraintViolation, DatumType,
    FieldCreateRequest, FieldUpdateRequest, TemplateCreateRequest, TemplateUpdateRequest,
    Visibility,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::api::content_negotiation::{
    collection_response, empty_collection_response, item_response, MergePatchJson, PageMeta,
    PaginationParams, ResponseFormat,
};
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::template::{FieldRow, TemplateRow};
use crate::services::logging::{log_create, log_delete, CLASS_TEMPLATE};
use crate::state::AppState;

pub const TEMPLATE_SELECT_COLUMNS: &str = "id, owner_id, name, created_at, updated_at";
pub const FIELD_SELECT_COLUMNS: &str =
    "id, choice_list_id, template_id, owner_id, name, position, type, visibility";

#[derive(Debug, Clone, Deserialize)]
pub struct ListQuery {
    pub page: Option<u64>,
    #[serde(alias = "itemsPerPage")]
    pub items_per_page: Option<u64>,
}

impl ListQuery {
    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            page: self.page,
            items_per_page: self.items_per_page,
        }
    }
}

// --- Templates ---

/// `GET /api/templates`
pub async fn list_templates(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Query(query): Query<ListQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let pagination = query.pagination();

    let total: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM koi_template WHERE owner_id = $1")
            .bind(&owner_id)
            .fetch_one(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let sql = format!(
        "SELECT {TEMPLATE_SELECT_COLUMNS} FROM koi_template \
         WHERE owner_id = $1 ORDER BY name ASC, id ASC LIMIT $2 OFFSET $3"
    );
    let rows = sqlx::query_as::<_, TemplateRow>(&sql)
        .bind(&owner_id)
        .bind(pagination.items_per_page() as i64)
        .bind(pagination.offset() as i64)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos: Vec<_> = rows.iter().map(TemplateRow::to_dto).collect();
    Ok(collection_response(
        format,
        "Template",
        "/api/templates",
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |t| template_iri(&t.id),
    ))
}

/// `POST /api/templates`
pub async fn create_template(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    MergePatchJson(payload): MergePatchJson<TemplateCreateRequest>,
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

    let owner_id = auth.user.id.trim().to_string();
    let id = Uuid::now_v7().to_string();
    let now = Utc::now().naive_utc();

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let sql = format!(
        "INSERT INTO koi_template (id, owner_id, name, created_at) \
         VALUES ($1, $2, $3, $4) RETURNING {TEMPLATE_SELECT_COLUMNS}"
    );
    let row = sqlx::query_as::<_, TemplateRow>(&sql)
        .bind(&id)
        .bind(&owner_id)
        .bind(&name)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to create template: {err}")))?;

    log_create(&mut tx, &owner_id, &id, &name, CLASS_TEMPLATE).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    let dto = row.to_dto();
    let iri = template_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Template",
        &iri,
        &dto,
    ))
}

/// `GET /api/templates/{id}`
pub async fn get_template(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let sql = format!(
        "SELECT {TEMPLATE_SELECT_COLUMNS} FROM koi_template WHERE id = $1 AND owner_id = $2"
    );
    let row = sqlx::query_as::<_, TemplateRow>(&sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = template_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::OK,
        "Template",
        &iri,
        &dto,
    ))
}

/// `PUT /api/templates/{id}` & `PATCH /api/templates/{id}`
pub async fn update_template(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    MergePatchJson(payload): MergePatchJson<TemplateUpdateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let select_sql = format!(
        "SELECT {TEMPLATE_SELECT_COLUMNS} FROM koi_template WHERE id = $1 AND owner_id = $2"
    );
    let existing = sqlx::query_as::<_, TemplateRow>(&select_sql)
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
        None => existing.name,
    };

    let now = Utc::now().naive_utc();
    let update_sql = format!(
        "UPDATE koi_template SET name = $1, updated_at = $2 \
         WHERE id = $3 AND owner_id = $4 RETURNING {TEMPLATE_SELECT_COLUMNS}"
    );
    let updated = sqlx::query_as::<_, TemplateRow>(&update_sql)
        .bind(&name)
        .bind(now)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to update template: {err}")))?;

    let dto = updated.to_dto();
    let iri = template_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::OK,
        "Template",
        &iri,
        &dto,
    ))
}

/// `DELETE /api/templates/{id}`
pub async fn delete_template(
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
        "SELECT {TEMPLATE_SELECT_COLUMNS} FROM koi_template WHERE id = $1 AND owner_id = $2"
    );
    let existing = sqlx::query_as::<_, TemplateRow>(&select_sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    // Null out default template reference on collections
    sqlx::query(
        "UPDATE koi_collection SET items_default_template_id = NULL WHERE items_default_template_id = $1",
    )
    .bind(&trimmed_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    // Delete child fields
    sqlx::query("DELETE FROM koi_field WHERE template_id = $1")
        .bind(&trimmed_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query("DELETE FROM koi_template WHERE id = $1 AND owner_id = $2")
        .bind(&trimmed_id)
        .bind(&owner_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to delete template: {err}")))?;

    log_delete(
        &mut tx,
        &owner_id,
        &trimmed_id,
        &existing.name,
        CLASS_TEMPLATE,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/collections/{id}/items_default_template`
pub async fn get_collection_default_template(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let template_id: Option<String> = sqlx::query_scalar(
        "SELECT items_default_template_id FROM koi_collection WHERE id = $1 AND owner_id = $2",
    )
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .flatten();

    let Some(tid) = template_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(ApiError::not_found("Not Found"));
    };

    let sql = format!(
        "SELECT {TEMPLATE_SELECT_COLUMNS} FROM koi_template WHERE id = $1 AND owner_id = $2"
    );
    let row = sqlx::query_as::<_, TemplateRow>(&sql)
        .bind(tid)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = template_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::OK,
        "Template",
        &iri,
        &dto,
    ))
}

// --- Fields ---

fn validate_field_inputs(
    name: &str,
    field_type: &str,
    choice_list_id: Option<&str>,
    visibility: &str,
) -> Result<DatumType, ApiError> {
    let mut violations = Vec::new();
    let parsed_type = match DatumType::from_str(field_type) {
        Ok(t) => Some(t),
        Err(_) => {
            violations.push(ConstraintViolation {
                property_path: "type".to_string(),
                message: "The value you selected is not a valid choice.".to_string(),
                code: None,
            });
            None
        }
    };

    if parsed_type != Some(DatumType::BlankLine) && name.trim().is_empty() {
        violations.push(ConstraintViolation {
            property_path: "name".to_string(),
            message: "This value should not be blank.".to_string(),
            code: None,
        });
    }

    if Visibility::from_str(visibility).is_err() {
        violations.push(ConstraintViolation {
            property_path: "visibility".to_string(),
            message: "The value you selected is not a valid choice.".to_string(),
            code: None,
        });
    }

    if parsed_type == Some(DatumType::ChoiceList)
        && choice_list_id.is_none_or(|s| s.trim().is_empty())
    {
        violations.push(ConstraintViolation {
            property_path: "choiceList".to_string(),
            message: "This value should not be null.".to_string(),
            code: None,
        });
    }

    if !violations.is_empty() {
        let detail = violations
            .iter()
            .map(|v| format!("{}: {}", v.property_path, v.message))
            .collect::<Vec<_>>()
            .join("\n");
        return Err(ApiError::unprocessable(detail, violations));
    }

    Ok(parsed_type.unwrap_or(DatumType::Text))
}

/// `GET /api/fields`
pub async fn list_fields(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Query(query): Query<ListQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let pagination = query.pagination();

    let total: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM koi_field WHERE owner_id = $1")
            .bind(&owner_id)
            .fetch_one(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let sql = format!(
        "SELECT {FIELD_SELECT_COLUMNS} FROM koi_field \
         WHERE owner_id = $1 ORDER BY position ASC, id ASC LIMIT $2 OFFSET $3"
    );
    let rows = sqlx::query_as::<_, FieldRow>(&sql)
        .bind(&owner_id)
        .bind(pagination.items_per_page() as i64)
        .bind(pagination.offset() as i64)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos: Vec<_> = rows.iter().map(FieldRow::to_dto).collect();
    Ok(collection_response(
        format,
        "Field",
        "/api/fields",
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |f| field_iri(&f.id),
    ))
}

/// `POST /api/fields`
pub async fn create_field(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    MergePatchJson(payload): MergePatchJson<FieldCreateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let name = payload.name.trim().to_string();
    let position = payload.position.unwrap_or(0);
    let visibility = payload
        .visibility
        .as_deref()
        .unwrap_or("public")
        .to_string();
    let template_id = extract_id_from_iri(payload.template.trim()).to_string();
    let choice_list_id = payload
        .choice_list
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| extract_id_from_iri(s).to_string());

    if template_id.is_empty() {
        return Err(ApiError::unprocessable(
            "template: This value should not be blank.",
            vec![ConstraintViolation {
                property_path: "template".to_string(),
                message: "This value should not be blank.".to_string(),
                code: None,
            }],
        ));
    }

    let dtype = validate_field_inputs(
        &name,
        payload.field_type.trim(),
        choice_list_id.as_deref(),
        &visibility,
    )?;

    let tpl_owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM koi_template WHERE id = $1 AND owner_id = $2)",
    )
    .bind(&template_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if !tpl_owned {
        return Err(ApiError::unprocessable(
            "template: Template not found.",
            vec![ConstraintViolation {
                property_path: "template".to_string(),
                message: "Template not found.".to_string(),
                code: None,
            }],
        ));
    }

    if let Some(ref cl_id) = choice_list_id {
        let cl_owned: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM koi_choice_list WHERE id = $1 AND owner_id = $2)",
        )
        .bind(cl_id)
        .bind(&owner_id)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
        if !cl_owned {
            return Err(ApiError::unprocessable(
                "choiceList: Choice list not found.",
                vec![ConstraintViolation {
                    property_path: "choiceList".to_string(),
                    message: "Choice list not found.".to_string(),
                    code: None,
                }],
            ));
        }
    }

    let id = Uuid::now_v7().to_string();
    let sql = format!(
        "INSERT INTO koi_field (id, choice_list_id, template_id, owner_id, name, position, type, visibility) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING {FIELD_SELECT_COLUMNS}"
    );
    let row = sqlx::query_as::<_, FieldRow>(&sql)
        .bind(&id)
        .bind(&choice_list_id)
        .bind(&template_id)
        .bind(&owner_id)
        .bind(&name)
        .bind(position)
        .bind(dtype.as_str())
        .bind(&visibility)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to create field: {err}")))?;

    let dto = row.to_dto();
    let iri = field_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Field",
        &iri,
        &dto,
    ))
}

/// `GET /api/fields/{id}`
pub async fn get_field(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let sql =
        format!("SELECT {FIELD_SELECT_COLUMNS} FROM koi_field WHERE id = $1 AND owner_id = $2");
    let row = sqlx::query_as::<_, FieldRow>(&sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = field_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Field", &iri, &dto))
}

/// `PUT /api/fields/{id}` & `PATCH /api/fields/{id}`
pub async fn update_field(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    MergePatchJson(payload): MergePatchJson<FieldUpdateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let select_sql =
        format!("SELECT {FIELD_SELECT_COLUMNS} FROM koi_field WHERE id = $1 AND owner_id = $2");
    let existing = sqlx::query_as::<_, FieldRow>(&select_sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let name = payload
        .name
        .map(|n| n.trim().to_string())
        .unwrap_or(existing.name.clone());
    let position = payload.position.unwrap_or(existing.position);
    let field_type = payload
        .field_type
        .as_deref()
        .map(str::trim)
        .unwrap_or(&existing.field_type)
        .to_string();
    let visibility = payload.visibility.unwrap_or(existing.visibility.clone());
    let template_id = payload
        .template
        .as_deref()
        .map(|t| extract_id_from_iri(t.trim()).to_string())
        .or_else(|| existing.trimmed_template_id())
        .unwrap_or_default();
    let choice_list_id = match payload.choice_list {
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

    let dtype = validate_field_inputs(&name, &field_type, choice_list_id.as_deref(), &visibility)?;

    let tpl_owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM koi_template WHERE id = $1 AND owner_id = $2)",
    )
    .bind(&template_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    if !tpl_owned {
        return Err(ApiError::unprocessable(
            "template: Template not found.",
            vec![ConstraintViolation {
                property_path: "template".to_string(),
                message: "Template not found.".to_string(),
                code: None,
            }],
        ));
    }

    if let Some(ref cl_id) = choice_list_id {
        let cl_owned: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM koi_choice_list WHERE id = $1 AND owner_id = $2)",
        )
        .bind(cl_id)
        .bind(&owner_id)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
        if !cl_owned {
            return Err(ApiError::unprocessable(
                "choiceList: Choice list not found.",
                vec![ConstraintViolation {
                    property_path: "choiceList".to_string(),
                    message: "Choice list not found.".to_string(),
                    code: None,
                }],
            ));
        }
    }

    let update_sql = format!(
        "UPDATE koi_field \
         SET choice_list_id = $1, template_id = $2, name = $3, position = $4, type = $5, visibility = $6 \
         WHERE id = $7 AND owner_id = $8 RETURNING {FIELD_SELECT_COLUMNS}"
    );
    let updated = sqlx::query_as::<_, FieldRow>(&update_sql)
        .bind(&choice_list_id)
        .bind(&template_id)
        .bind(&name)
        .bind(position)
        .bind(dtype.as_str())
        .bind(&visibility)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to update field: {err}")))?;

    let dto = updated.to_dto();
    let iri = field_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Field", &iri, &dto))
}

/// `DELETE /api/fields/{id}`
pub async fn delete_field(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let res = sqlx::query("DELETE FROM koi_field WHERE id = $1 AND owner_id = $2")
        .bind(&trimmed_id)
        .bind(&owner_id)
        .execute(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if res.rows_affected() == 0 {
        return Err(ApiError::not_found("Not Found"));
    }

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/templates/{id}/fields`
/// Cross-user returns `200 OK` with `totalItems: 0, member: []`.
pub async fn list_template_fields(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Path(id): Path<String>,
    Query(query): Query<ListQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let template_id = id.trim().to_string();
    let iri = format!("/api/templates/{template_id}/fields");

    let owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM koi_template WHERE id = $1 AND owner_id = $2)",
    )
    .bind(&template_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if !owned {
        return Ok(empty_collection_response(
            format,
            "Field",
            &iri,
            raw_query.as_deref(),
        ));
    }

    let pagination = query.pagination();
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM koi_field WHERE template_id = $1 AND owner_id = $2",
    )
    .bind(&template_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let sql = format!(
        "SELECT {FIELD_SELECT_COLUMNS} FROM koi_field \
         WHERE template_id = $1 AND owner_id = $2 \
         ORDER BY position ASC, id ASC LIMIT $3 OFFSET $4"
    );
    let rows = sqlx::query_as::<_, FieldRow>(&sql)
        .bind(&template_id)
        .bind(&owner_id)
        .bind(pagination.items_per_page() as i64)
        .bind(pagination.offset() as i64)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos: Vec<_> = rows.iter().map(FieldRow::to_dto).collect();
    Ok(collection_response(
        format,
        "Field",
        &iri,
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |f| field_iri(&f.id),
    ))
}

/// `GET /api/fields/{id}/template`
pub async fn get_field_template(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let template_id: Option<String> =
        sqlx::query_scalar("SELECT template_id FROM koi_field WHERE id = $1 AND owner_id = $2")
            .bind(&trimmed_id)
            .bind(&owner_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();

    let Some(tid) = template_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(ApiError::not_found("Not Found"));
    };

    let sql = format!(
        "SELECT {TEMPLATE_SELECT_COLUMNS} FROM koi_template WHERE id = $1 AND owner_id = $2"
    );
    let row = sqlx::query_as::<_, TemplateRow>(&sql)
        .bind(tid)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = template_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::OK,
        "Template",
        &iri,
        &dto,
    ))
}
