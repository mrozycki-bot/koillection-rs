use axum::extract::{Path, Query, RawQuery, State};
use axum::response::Response;
use http::StatusCode;
use koillection_shared::log_iri;
use serde::Deserialize;
use sqlx::{Postgres, QueryBuilder};

use crate::api::content_negotiation::{
    collection_response, item_response, PageMeta, PaginationParams, ResponseFormat,
};
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::log::LogRow;
use crate::services::logging::{
    CLASS_ALBUM, CLASS_CHOICE_LIST, CLASS_COLLECTION, CLASS_INVENTORY, CLASS_ITEM, CLASS_PHOTO,
    CLASS_TAG, CLASS_TAG_CATEGORY, CLASS_TEMPLATE, CLASS_WISH, CLASS_WISHLIST,
};
use crate::state::AppState;

pub const LOG_SELECT_COLUMNS: &str =
    "id, owner_id, type, logged_at, object_id, object_label, object_class, object_deleted";

#[derive(Debug, Clone, Deserialize)]
pub struct LogListQuery {
    #[serde(rename = "type")]
    pub log_type: Option<String>,
    #[serde(alias = "objectClass", alias = "object_class")]
    pub object_class: Option<String>,
    pub page: Option<u64>,
    #[serde(alias = "itemsPerPage")]
    pub items_per_page: Option<u64>,
}

impl LogListQuery {
    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            page: self.page,
            items_per_page: self.items_per_page,
        }
    }
}

/// Normalizes a log `objectClass` filter parameter into the exact PHP FQCN stored in `koi_log.object_class`.
/// Accepts either a full FQCN (`App\Entity\Collection`) or a short entity alias (`collection`, `item`, etc.).
pub fn normalize_object_class_filter(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with(r"App\Entity\") {
        return Some(trimmed.to_string());
    }
    let mapped = match trimmed.to_ascii_lowercase().as_str() {
        "collection" => CLASS_COLLECTION,
        "item" => CLASS_ITEM,
        "template" => CLASS_TEMPLATE,
        "choicelist" | "choice_list" | "choice-list" => CLASS_CHOICE_LIST,
        "tag" => CLASS_TAG,
        "tagcategory" | "tag_category" | "tag-category" => CLASS_TAG_CATEGORY,
        "wishlist" => CLASS_WISHLIST,
        "wish" => CLASS_WISH,
        "album" => CLASS_ALBUM,
        "photo" => CLASS_PHOTO,
        "inventory" => CLASS_INVENTORY,
        _ => return Some(trimmed.to_string()),
    };
    Some(mapped.to_string())
}

/// Normalizes a log `type` filter (`create` or `delete`).
pub fn normalize_log_type_filter(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

/// `GET /api/logs`
pub async fn list_logs(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Query(query): Query<LogListQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let pagination = query.pagination();
    let log_type = query
        .log_type
        .as_deref()
        .and_then(normalize_log_type_filter);
    let object_class = query
        .object_class
        .as_deref()
        .and_then(normalize_object_class_filter);

    let mut count_qb: QueryBuilder<'_, Postgres> =
        QueryBuilder::new("SELECT COUNT(*)::bigint FROM koi_log WHERE owner_id = ");
    count_qb.push_bind(&owner_id);
    if let Some(ref t) = log_type {
        count_qb.push(" AND type = ");
        count_qb.push_bind(t);
    }
    if let Some(ref cls) = object_class {
        count_qb.push(" AND object_class = ");
        count_qb.push_bind(cls);
    }

    let total: i64 = count_qb
        .build_query_scalar()
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
        "SELECT {LOG_SELECT_COLUMNS} FROM koi_log WHERE owner_id = "
    ));
    qb.push_bind(&owner_id);
    if let Some(ref t) = log_type {
        qb.push(" AND type = ");
        qb.push_bind(t);
    }
    if let Some(ref cls) = object_class {
        qb.push(" AND object_class = ");
        qb.push_bind(cls);
    }
    qb.push(" ORDER BY logged_at DESC, id DESC LIMIT ");
    qb.push_bind(pagination.items_per_page() as i64);
    qb.push(" OFFSET ");
    qb.push_bind(pagination.offset() as i64);

    let rows: Vec<LogRow> = qb
        .build_query_as()
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos = rows.iter().map(LogRow::to_dto).collect();
    Ok(collection_response(
        format,
        "Log",
        "/api/logs",
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |l| log_iri(&l.id),
    ))
}

/// `GET /api/logs/{id}`
pub async fn get_log(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let row = sqlx::query_as::<_, LogRow>(&format!(
        "SELECT {LOG_SELECT_COLUMNS} FROM koi_log WHERE id = $1 AND owner_id = $2"
    ))
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = log_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "Log", &iri, &dto))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_short_and_fqcn_object_classes() {
        assert_eq!(
            normalize_object_class_filter("collection").as_deref(),
            Some(r"App\Entity\Collection")
        );
        assert_eq!(
            normalize_object_class_filter("Item").as_deref(),
            Some(r"App\Entity\Item")
        );
        assert_eq!(
            normalize_object_class_filter("tag_category").as_deref(),
            Some(r"App\Entity\TagCategory")
        );
        assert_eq!(
            normalize_object_class_filter(r"App\Entity\Inventory").as_deref(),
            Some(r"App\Entity\Inventory")
        );
        assert_eq!(normalize_object_class_filter("   "), None);
    }

    #[test]
    fn normalizes_log_types() {
        assert_eq!(
            normalize_log_type_filter("CREATE").as_deref(),
            Some("create")
        );
        assert_eq!(
            normalize_log_type_filter("delete").as_deref(),
            Some("delete")
        );
        assert_eq!(normalize_log_type_filter(""), None);
    }
}
