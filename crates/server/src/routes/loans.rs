use axum::extract::{Path, Query, RawQuery, State};
use axum::response::Response;
use axum::Json;
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use http::StatusCode;
use koillection_shared::{
    extract_id_from_iri, item_iri, loan_iri, ConstraintViolation, Feature, LoanCreateRequest,
    LoanUpdateRequest,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::api::content_negotiation::{
    collection_response, empty_collection_response, item_response, MergePatchJson, PageMeta,
    PaginationParams, ResponseFormat,
};
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::item::ItemRow;
use crate::models::loan::LoanRow;
use crate::routes::items::ITEM_SELECT_COLUMNS;
use crate::services::features::require_feature;
use crate::state::AppState;

pub const LOAN_SELECT_COLUMNS: &str = "id, item_id, owner_id, lent_to, lent_at, returned_at";

#[derive(Debug, Clone, Deserialize)]
pub struct LoanListQuery {
    pub returned: Option<bool>,
    pub page: Option<u64>,
    #[serde(alias = "itemsPerPage")]
    pub items_per_page: Option<u64>,
}

impl LoanListQuery {
    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            page: self.page,
            items_per_page: self.items_per_page,
        }
    }
}

/// Parses ISO-8601 / RFC 3339 timestamps, naive ISO datetimes, or `YYYY-MM-DD` date strings
/// into a UTC `NaiveDateTime`.
pub fn parse_datetime_flexible(raw: &str) -> Result<NaiveDateTime, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Date value should not be blank.".to_string());
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Ok(dt.with_timezone(&Utc).naive_utc());
    }
    if let Ok(ndt) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S") {
        return Ok(ndt);
    }
    if let Ok(ndt) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S") {
        return Ok(ndt);
    }
    if let Ok(nd) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return Ok(nd.and_hms_opt(0, 0, 0).expect("valid midnight"));
    }
    Err(format!("Invalid date/time format: '{trimmed}'"))
}

/// `GET /api/loans`
pub async fn list_loans(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Query(query): Query<LoanListQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let pagination = query.pagination();

    let (total, rows): (i64, Vec<LoanRow>) = match query.returned {
        Some(true) => {
            let total: i64 = sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM koi_loan WHERE owner_id = $1 AND returned_at IS NOT NULL",
            )
            .bind(&owner_id)
            .fetch_one(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

            let rows = sqlx::query_as(&format!(
                "SELECT {LOAN_SELECT_COLUMNS} FROM koi_loan \
                 WHERE owner_id = $1 AND returned_at IS NOT NULL \
                 ORDER BY returned_at DESC, lent_at DESC, id DESC LIMIT $2 OFFSET $3"
            ))
            .bind(&owner_id)
            .bind(pagination.items_per_page() as i64)
            .bind(pagination.offset() as i64)
            .fetch_all(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

            (total, rows)
        }
        Some(false) => {
            let total: i64 = sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM koi_loan WHERE owner_id = $1 AND returned_at IS NULL",
            )
            .bind(&owner_id)
            .fetch_one(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

            let rows = sqlx::query_as(&format!(
                "SELECT {LOAN_SELECT_COLUMNS} FROM koi_loan \
                 WHERE owner_id = $1 AND returned_at IS NULL \
                 ORDER BY lent_at DESC, id DESC LIMIT $2 OFFSET $3"
            ))
            .bind(&owner_id)
            .bind(pagination.items_per_page() as i64)
            .bind(pagination.offset() as i64)
            .fetch_all(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

            (total, rows)
        }
        None => {
            let total: i64 =
                sqlx::query_scalar("SELECT COUNT(*)::bigint FROM koi_loan WHERE owner_id = $1")
                    .bind(&owner_id)
                    .fetch_one(&state.pool)
                    .await
                    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

            let rows = sqlx::query_as(&format!(
                "SELECT {LOAN_SELECT_COLUMNS} FROM koi_loan WHERE owner_id = $1 \
                 ORDER BY (returned_at IS NOT NULL) ASC, lent_at DESC, id DESC LIMIT $2 OFFSET $3"
            ))
            .bind(&owner_id)
            .bind(pagination.items_per_page() as i64)
            .bind(pagination.offset() as i64)
            .fetch_all(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

            (total, rows)
        }
    };

    let dtos = rows.iter().map(LoanRow::to_dto).collect();
    Ok(collection_response(
        format,
        "Loan",
        "/api/loans",
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |l| loan_iri(&l.id),
    ))
}

/// `POST /api/loans`
pub async fn create_loan(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Json(payload): Json<LoanCreateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();

    let lent_to = payload.lent_to.trim().to_string();
    if lent_to.is_empty() {
        return Err(ApiError::unprocessable(
            "lentTo: This value should not be blank.",
            vec![ConstraintViolation {
                property_path: "lentTo".to_string(),
                message: "This value should not be blank.".to_string(),
                code: None,
            }],
        ));
    }

    let item_id = extract_id_from_iri(payload.item.trim()).to_string();
    if item_id.is_empty() {
        return Err(ApiError::unprocessable(
            "item: This value should not be blank.",
            vec![ConstraintViolation {
                property_path: "item".to_string(),
                message: "This value should not be blank.".to_string(),
                code: None,
            }],
        ));
    }

    let lent_at = match payload.lent_at.as_deref() {
        Some(raw) => parse_datetime_flexible(raw).map_err(|msg| {
            ApiError::unprocessable(
                format!("lentAt: {msg}"),
                vec![ConstraintViolation {
                    property_path: "lentAt".to_string(),
                    message: msg,
                    code: None,
                }],
            )
        })?,
        None => Utc::now().naive_utc(),
    };

    let returned_at = match payload
        .returned_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(parse_datetime_flexible(raw).map_err(|msg| {
            ApiError::unprocessable(
                format!("returnedAt: {msg}"),
                vec![ConstraintViolation {
                    property_path: "returnedAt".to_string(),
                    message: msg,
                    code: None,
                }],
            )
        })?),
        None => None,
    };

    let item_exists: Option<String> =
        sqlx::query_scalar("SELECT id FROM koi_item WHERE id = $1 AND owner_id = $2")
            .bind(&item_id)
            .bind(&owner_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if item_exists.is_none() {
        return Err(ApiError::unprocessable(
            "item: Item not found.",
            vec![ConstraintViolation {
                property_path: "item".to_string(),
                message: "Item not found.".to_string(),
                code: None,
            }],
        ));
    }

    let id = Uuid::now_v7().to_string();
    let insert_sql = format!(
        "INSERT INTO koi_loan (id, item_id, owner_id, lent_to, lent_at, returned_at) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING {LOAN_SELECT_COLUMNS}"
    );
    let row = sqlx::query_as::<_, LoanRow>(&insert_sql)
        .bind(&id)
        .bind(&item_id)
        .bind(&owner_id)
        .bind(&lent_to)
        .bind(lent_at)
        .bind(returned_at)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to create loan: {err}")))?;

    let dto = row.to_dto();
    let iri = loan_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Loan",
        &iri,
        &dto,
    ))
}

/// `GET /api/loans/{id}`
pub async fn get_loan(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let row = sqlx::query_as::<_, LoanRow>(&format!(
        "SELECT {LOAN_SELECT_COLUMNS} FROM koi_loan WHERE id = $1 AND owner_id = $2"
    ))
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = loan_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Loan", &iri, &dto))
}

/// `PUT /api/loans/{id}` & `PATCH /api/loans/{id}`
pub async fn update_loan(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    MergePatchJson(payload): MergePatchJson<LoanUpdateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let existing = sqlx::query_as::<_, LoanRow>(&format!(
        "SELECT {LOAN_SELECT_COLUMNS} FROM koi_loan WHERE id = $1 AND owner_id = $2"
    ))
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let lent_to = match payload.lent_to {
        Some(v) => {
            let trimmed = v.trim().to_string();
            if trimmed.is_empty() {
                return Err(ApiError::unprocessable(
                    "lentTo: This value should not be blank.",
                    vec![ConstraintViolation {
                        property_path: "lentTo".to_string(),
                        message: "This value should not be blank.".to_string(),
                        code: None,
                    }],
                ));
            }
            trimmed
        }
        None => existing.lent_to.clone(),
    };

    let item_id = match payload.item {
        Some(raw) => {
            let iid = extract_id_from_iri(raw.trim()).to_string();
            let exists: Option<String> =
                sqlx::query_scalar("SELECT id FROM koi_item WHERE id = $1 AND owner_id = $2")
                    .bind(&iid)
                    .bind(&owner_id)
                    .fetch_optional(&state.pool)
                    .await
                    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
            if exists.is_none() {
                return Err(ApiError::unprocessable(
                    "item: Item not found.",
                    vec![ConstraintViolation {
                        property_path: "item".to_string(),
                        message: "Item not found.".to_string(),
                        code: None,
                    }],
                ));
            }
            Some(iid)
        }
        None => existing.trimmed_item_id(),
    };

    let lent_at = match payload.lent_at {
        Some(raw) => parse_datetime_flexible(&raw).map_err(|msg| {
            ApiError::unprocessable(
                format!("lentAt: {msg}"),
                vec![ConstraintViolation {
                    property_path: "lentAt".to_string(),
                    message: msg,
                    code: None,
                }],
            )
        })?,
        None => existing.lent_at,
    };

    let returned_at = match payload.returned_at {
        Some(Some(raw)) if !raw.trim().is_empty() => {
            Some(parse_datetime_flexible(&raw).map_err(|msg| {
                ApiError::unprocessable(
                    format!("returnedAt: {msg}"),
                    vec![ConstraintViolation {
                        property_path: "returnedAt".to_string(),
                        message: msg,
                        code: None,
                    }],
                )
            })?)
        }
        Some(_) => None,
        None => existing.returned_at,
    };

    let updated = sqlx::query_as::<_, LoanRow>(&format!(
        "UPDATE koi_loan SET item_id = $1, lent_to = $2, lent_at = $3, returned_at = $4 \
         WHERE id = $5 AND owner_id = $6 RETURNING {LOAN_SELECT_COLUMNS}"
    ))
    .bind(&item_id)
    .bind(&lent_to)
    .bind(lent_at)
    .bind(returned_at)
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Failed to update loan: {err}")))?;

    let dto = updated.to_dto();
    let iri = loan_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Loan", &iri, &dto))
}

/// `DELETE /api/loans/{id}`
pub async fn delete_loan(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let result = sqlx::query("DELETE FROM koi_loan WHERE id = $1 AND owner_id = $2")
        .bind(&trimmed_id)
        .bind(&owner_id)
        .execute(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to delete loan: {err}")))?;

    if result.rows_affected() == 0 {
        return Err(ApiError::not_found("Not Found"));
    }

    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/loans/{id}/return` (SPA convenience action marking a loan as returned now)
pub async fn return_loan(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    require_feature(&auth.user, Feature::Loans)?;
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();
    let now = Utc::now().naive_utc();

    let updated = sqlx::query_as::<_, LoanRow>(&format!(
        "UPDATE koi_loan SET returned_at = $1 WHERE id = $2 AND owner_id = $3 \
         RETURNING {LOAN_SELECT_COLUMNS}"
    ))
    .bind(now)
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Failed to mark loan returned: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = updated.to_dto();
    let iri = loan_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Loan", &iri, &dto))
}

/// `GET /api/items/{id}/loans`
pub async fn list_item_loans(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Path(id): Path<String>,
    Query(pagination): Query<PaginationParams>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();
    let collection_path = format!("/api/items/{trimmed_id}/loans");

    let item_owned: Option<String> =
        sqlx::query_scalar("SELECT id FROM koi_item WHERE id = $1 AND owner_id = $2")
            .bind(&trimmed_id)
            .bind(&owner_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if item_owned.is_none() {
        return Ok(empty_collection_response(
            format,
            "Loan",
            &collection_path,
            raw_query.as_deref(),
        ));
    }

    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM koi_loan WHERE item_id = $1 AND owner_id = $2",
    )
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let rows: Vec<LoanRow> = sqlx::query_as(&format!(
        "SELECT {LOAN_SELECT_COLUMNS} FROM koi_loan WHERE item_id = $1 AND owner_id = $2 \
         ORDER BY lent_at DESC, id DESC LIMIT $3 OFFSET $4"
    ))
    .bind(&trimmed_id)
    .bind(&owner_id)
    .bind(pagination.items_per_page() as i64)
    .bind(pagination.offset() as i64)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos = rows.iter().map(LoanRow::to_dto).collect();
    Ok(collection_response(
        format,
        "Loan",
        &collection_path,
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |l| loan_iri(&l.id),
    ))
}

/// `GET /api/loans/{id}/item`
pub async fn get_loan_item(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let item_id: Option<String> =
        sqlx::query_scalar("SELECT item_id FROM koi_loan WHERE id = $1 AND owner_id = $2")
            .bind(&trimmed_id)
            .bind(&owner_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();

    let Some(iid) = item_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(ApiError::not_found("Not Found"));
    };

    let row = sqlx::query_as::<_, ItemRow>(&format!(
        "SELECT {ITEM_SELECT_COLUMNS} FROM koi_item WHERE id = $1 AND owner_id = $2"
    ))
    .bind(iid)
    .bind(&owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = item_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Item", &iri, &dto))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rfc3339_iso_and_date_only_strings() {
        let dt1 = parse_datetime_flexible("2026-01-15T10:00:00+00:00").unwrap();
        assert_eq!(dt1.to_string(), "2026-01-15 10:00:00");

        let dt2 = parse_datetime_flexible("2026-01-15T12:00:00+02:00").unwrap();
        assert_eq!(dt2.to_string(), "2026-01-15 10:00:00");

        let dt3 = parse_datetime_flexible("2026-01-15").unwrap();
        assert_eq!(dt3.to_string(), "2026-01-15 00:00:00");

        let dt4 = parse_datetime_flexible("2026-01-15T08:30:00").unwrap();
        assert_eq!(dt4.to_string(), "2026-01-15 08:30:00");

        assert!(parse_datetime_flexible("").is_err());
        assert!(parse_datetime_flexible("not-a-date").is_err());
    }
}
