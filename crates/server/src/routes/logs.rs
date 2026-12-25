use axum::extract::{Path, Query, RawQuery, State};
use axum::response::Response;
use http::StatusCode;
use koillection_shared::log_iri;
use sqlx::{Postgres, QueryBuilder};
use url::form_urlencoded;

use crate::api::content_negotiation::{
    collection_response, item_response, PageMeta, PaginationParams, ResponseFormat,
};
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::log::LogRow;
use crate::services::like_pattern::contains_pattern;
use crate::services::logging::{
    CLASS_ALBUM, CLASS_CHOICE_LIST, CLASS_COLLECTION, CLASS_INVENTORY, CLASS_ITEM, CLASS_PHOTO,
    CLASS_TAG, CLASS_TAG_CATEGORY, CLASS_TEMPLATE, CLASS_WISH, CLASS_WISHLIST,
};
use crate::state::AppState;

pub const LOG_SELECT_COLUMNS: &str =
    "id, owner_id, type, logged_at, object_id, object_label, object_class, object_deleted";

/// Filters of `GET /api/logs`. An empty list does not filter.
#[derive(Debug, Default, PartialEq, Eq)]
struct LogFilters {
    types: Vec<String>,
    classes: Vec<String>,
    /// Text that the label of the object contains.
    label: String,
}

impl LogFilters {
    /// Reads `type`, `objectClass` and `objectLabel`. The first two can also be lists, such as
    /// `type[]=create&type[]=delete`. Like in PHP, the last value of a repeated `type` wins.
    fn from_query(query: &str) -> Self {
        let mut filters = Self::default();
        for (name, value) in form_urlencoded::parse(query.as_bytes()) {
            let (name, is_list) = match name.strip_suffix("[]") {
                Some(name) => (name, true),
                None => (name.as_ref(), false),
            };
            let (values, value) = match name {
                "type" => (&mut filters.types, normalize_log_type_filter(&value)),
                "objectClass" | "object_class" => {
                    (&mut filters.classes, normalize_object_class_filter(&value))
                }
                "objectLabel" | "object_label" => {
                    filters.label = value.trim().to_string();
                    continue;
                }
                _ => continue,
            };
            if !is_list {
                values.clear();
            }
            values.extend(value);
        }
        filters
    }

    fn push_to<'a>(&'a self, qb: &mut QueryBuilder<'a, Postgres>) {
        if !self.types.is_empty() {
            qb.push(" AND type = ANY(");
            qb.push_bind(&self.types);
            qb.push(")");
        }
        if !self.classes.is_empty() {
            qb.push(" AND object_class = ANY(");
            qb.push_bind(&self.classes);
            qb.push(")");
        }
        if !self.label.is_empty() {
            // Like PHP: without regard to case, but accents matter, because labels are not normalized
            qb.push(" AND LOWER(object_label) LIKE LOWER(");
            qb.push_bind(contains_pattern(&self.label));
            qb.push(")");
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
    Query(pagination): Query<PaginationParams>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let filters = LogFilters::from_query(raw_query.as_deref().unwrap_or_default());

    let mut count_qb: QueryBuilder<'_, Postgres> =
        QueryBuilder::new("SELECT COUNT(*)::bigint FROM koi_log WHERE owner_id = ");
    count_qb.push_bind(&owner_id);
    filters.push_to(&mut count_qb);

    let total: i64 = count_qb
        .build_query_scalar()
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
        "SELECT {LOG_SELECT_COLUMNS} FROM koi_log WHERE owner_id = "
    ));
    qb.push_bind(&owner_id);
    filters.push_to(&mut qb);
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
    fn reads_single_values_and_lists() {
        let filters = |query| LogFilters::from_query(query);
        let expected = |types: &[&str], classes: &[&str], label: &str| LogFilters {
            types: types.iter().map(ToString::to_string).collect(),
            classes: classes.iter().map(ToString::to_string).collect(),
            label: label.to_string(),
        };
        assert_eq!(filters("page=2&type="), expected(&[], &[], ""));
        assert_eq!(
            filters("type=create&objectClass=App%5CEntity%5CItem"),
            expected(&["create"], &[CLASS_ITEM], "")
        );
        assert_eq!(
            filters("type[]=create&type%5B%5D=delete&objectClass[]=item&objectClass[]=tag"),
            expected(&["create", "delete"], &[CLASS_ITEM, CLASS_TAG], "")
        );
        assert_eq!(
            filters("type=create&type=delete&objectLabel=+100%25+"),
            expected(&["delete"], &[], "100%")
        );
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
