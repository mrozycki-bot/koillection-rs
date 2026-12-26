use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use axum::extract::{Multipart, Path, Query, RawQuery, State};
use axum::response::Response;
use axum::Json;
use chrono::Utc;
use http::StatusCode;
use koillection_shared::{
    collection_iri, extract_id_from_iri, item_iri, BreadcrumbItem, CollectionCountersDto,
    CollectionCreateRequest, CollectionDeleteImpactDto, CollectionDto, CollectionTotalsDto,
    CollectionUpdateRequest, ConstraintViolation, DisplayConfigurationDto, GuessItemNameResponse,
    ReservedLabel, SearchNormalizer, SortingDirection, Visibility,
};
use serde::Deserialize;
use sqlx::{PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::api::content_negotiation::{
    collection_response, empty_collection_response, item_response, MergePatchJson, PageMeta,
    PaginationParams, ResponseFormat,
};
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::collection::CollectionRow;
use crate::models::display_configuration::DisplayConfigurationRow;
use crate::models::item::ItemRow;
use crate::routes::display_configurations::{
    apply_display_configuration_patch, display_configuration_or_default,
    insert_display_configuration, DC_SELECT_COLUMNS,
};
use crate::routes::items::{
    push_item_order_clause, push_item_sort_join, ITEM_SELECT_COLUMNS_ALIASED,
};
use crate::services::cached_values::{
    recompute_user_collections_cached_values, CollectionCachedValues,
};
use crate::services::collection_totals::{add_counters, collection_totals, count_all};
use crate::services::color_picker::ColorPicker;
use crate::services::column_values::{
    add_column_values, available_collection_columns, available_item_columns,
};
use crate::services::item_name_guesser::ItemNameGuesser;
use crate::services::lent_items::add_lent_marks;
use crate::services::like_pattern::contains_pattern;
use crate::services::logging::{log_create, log_delete, CLASS_COLLECTION, CLASS_ITEM};
use crate::services::source_address::{new_source_address, updated_source_address};
use crate::services::subtree::{collect_subtree, fetch_owned_subtree, TreeTable};
use crate::services::upload::{save_collection_image, unlink_upload};
use crate::services::visibility::{
    cascade_collection_visibility, compute_final_visibility, validate_collection_parent,
};
use crate::state::AppState;

pub const COLLECTION_SELECT_COLUMNS: &str = "id, children_display_configuration_id, parent_id, \
    owner_id, items_display_configuration_id, items_default_template_id, title, normalized_title, \
    color, image, seen_counter, cached_values, visibility, parent_visibility, final_visibility, \
    scraped_from_url, created_at, updated_at";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub enum WithColumns {
    #[default]
    #[serde(rename = "false")]
    No,
    /// Only if the list is shown as a table.
    #[serde(rename = "true")]
    InTables,
    /// Also for a grid, which shows some of them below the names.
    #[serde(rename = "always")]
    Always,
}

impl WithColumns {
    fn of(self, config: &DisplayConfigurationDto) -> &[String] {
        match self {
            Self::No => &[],
            Self::InTables => config.shown_columns(),
            Self::Always => config.columns.as_deref().unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct CollectionListQuery {
    pub title: Option<String>,
    pub parent: Option<String>,
    pub sort: Option<String>,
    pub direction: Option<String>,
    pub page: Option<u64>,
    #[serde(alias = "itemsPerPage")]
    pub items_per_page: Option<u64>,
    /// Adds the values of the columns that are chosen for this list. Not part of the Legacy API.
    #[serde(default, rename = "withColumns")]
    pub with_columns: WithColumns,
    /// Adds the numbers of nested collections and items. Not part of the Legacy API.
    #[serde(default, rename = "withCounters")]
    pub with_counters: bool,
}

impl CollectionListQuery {
    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            page: self.page,
            items_per_page: self.items_per_page,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct CollectionItemsQuery {
    pub name: Option<String>,
    pub sort: Option<String>,
    pub direction: Option<String>,
    pub page: Option<u64>,
    #[serde(alias = "itemsPerPage")]
    pub items_per_page: Option<u64>,
    /// Adds the values of the columns that are chosen for this list. Not part of the Legacy API.
    #[serde(default, rename = "withColumns")]
    pub with_columns: WithColumns,
    /// Adds whether the items are lent. Not part of the Legacy API.
    #[serde(default, rename = "withLoans")]
    pub with_loans: bool,
}

impl CollectionItemsQuery {
    fn pagination(&self) -> PaginationParams {
        PaginationParams {
            page: self.page,
            items_per_page: self.items_per_page,
        }
    }
}

/// Loads `DisplayConfigurationDto`s for a slice of `CollectionRow`s in one query and builds DTOs.
pub async fn hydrate_collection_dtos(
    pool: &PgPool,
    rows: &[CollectionRow],
) -> Result<Vec<CollectionDto>, ApiError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    let mut dc_ids: Vec<String> = Vec::with_capacity(rows.len() * 2);
    for row in rows {
        if let Some(ref id) = row.children_display_configuration_id {
            dc_ids.push(id.trim().to_string());
        }
        if let Some(ref id) = row.items_display_configuration_id {
            dc_ids.push(id.trim().to_string());
        }
    }

    let mut dc_map: HashMap<String, DisplayConfigurationDto> = HashMap::new();
    if !dc_ids.is_empty() {
        let query =
            format!("SELECT {DC_SELECT_COLUMNS} FROM koi_display_configuration WHERE id = ANY($1)");
        let dcs = sqlx::query_as::<_, DisplayConfigurationRow>(&query)
            .bind(&dc_ids)
            .fetch_all(pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

        for dc in dcs {
            dc_map.insert(dc.id.trim().to_string(), dc.to_dto());
        }
    }

    let dtos = rows
        .iter()
        .map(|row| {
            let children_dc = row
                .children_display_configuration_id
                .as_deref()
                .map(str::trim)
                .and_then(|id| dc_map.get(id))
                .cloned()
                .unwrap_or_default();
            let items_dc = row
                .items_display_configuration_id
                .as_deref()
                .map(str::trim)
                .and_then(|id| dc_map.get(id))
                .cloned()
                .unwrap_or_default();
            row.to_dto(children_dc, items_dc)
        })
        .collect();

    Ok(dtos)
}

pub fn collection_order_clause(sort: Option<&str>, direction: Option<&str>) -> String {
    let dir = direction
        .and_then(|d| SortingDirection::from_str(d).ok())
        .unwrap_or(SortingDirection::Asc)
        .as_str();

    match sort {
        Some(ReservedLabel::NUMBER_OF_ITEMS) => format!(
            "(COALESCE((cached_values->'counters'->'publicCounters'->>'items')::bigint, 0) + \
              COALESCE((cached_values->'counters'->'internalCounters'->>'items')::bigint, 0) + \
              COALESCE((cached_values->'counters'->'privateCounters'->>'items')::bigint, 0)) {dir}, title COLLATE koi_natural ASC, id ASC"
        ),
        Some(ReservedLabel::NUMBER_OF_CHILDREN) => format!(
            "(COALESCE((cached_values->'counters'->'publicCounters'->>'children')::bigint, 0) + \
              COALESCE((cached_values->'counters'->'internalCounters'->>'children')::bigint, 0) + \
              COALESCE((cached_values->'counters'->'privateCounters'->>'children')::bigint, 0)) {dir}, title COLLATE koi_natural ASC, id ASC"
        ),
        Some("createdAt" | "created_at") => format!("created_at {dir}, id {dir}"),
        _ => format!("title COLLATE koi_natural {dir}, id {dir}"),
    }
}

/// The columns to answer for the display configuration in `config_column` of a user's collection.
async fn columns_of_collection(
    pool: &PgPool,
    owner_id: &str,
    collection_id: &str,
    config_column: &str,
    with_columns: WithColumns,
) -> Result<Vec<String>, ApiError> {
    let config_id: Option<String> = sqlx::query_scalar(&format!(
        "SELECT {config_column} FROM koi_collection WHERE id = $1 AND owner_id = $2"
    ))
    .bind(collection_id)
    .bind(owner_id)
    .fetch_optional(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .flatten();
    let config = display_configuration_or_default(pool, config_id.as_deref()).await?;
    Ok(with_columns.of(&config).to_vec())
}

/// The display configuration of the user's root collections.
pub async fn root_collections_configuration(
    pool: &PgPool,
    owner_id: &str,
) -> Result<DisplayConfigurationDto, ApiError> {
    let config_id: Option<String> = sqlx::query_scalar(
        "SELECT collections_display_configuration_id FROM koi_user WHERE id = $1",
    )
    .bind(owner_id)
    .fetch_optional(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .flatten();
    display_configuration_or_default(pool, config_id.as_deref()).await
}

/// `GET /api/collections`
pub async fn list_collections(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Query(query): Query<CollectionListQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let pagination = query.pagination();
    let normalized_title = query
        .title
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(SearchNormalizer::normalize);

    let mut count_qb: QueryBuilder<'_, Postgres> =
        QueryBuilder::new("SELECT COUNT(*)::bigint FROM koi_collection WHERE owner_id = ");
    count_qb.push_bind(&owner_id);

    let mut select_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
        "SELECT {COLLECTION_SELECT_COLUMNS} FROM koi_collection WHERE owner_id = "
    ));
    select_qb.push_bind(&owner_id);

    if let Some(ref norm) = normalized_title {
        let pattern = contains_pattern(norm);
        count_qb.push(" AND normalized_title LIKE ");
        count_qb.push_bind(pattern.clone());
        select_qb.push(" AND normalized_title LIKE ");
        select_qb.push_bind(pattern);
    }

    if let Some(ref parent_param) = query.parent {
        if parent_param.eq_ignore_ascii_case("null") || parent_param.is_empty() {
            count_qb.push(" AND parent_id IS NULL");
            select_qb.push(" AND parent_id IS NULL");
        } else {
            let pid = extract_id_from_iri(parent_param).to_string();
            count_qb.push(" AND parent_id = ");
            count_qb.push_bind(pid.clone());
            select_qb.push(" AND parent_id = ");
            select_qb.push_bind(pid);
        }
    }

    let order_by = collection_order_clause(query.sort.as_deref(), query.direction.as_deref());
    select_qb.push(format!(" ORDER BY {order_by} LIMIT "));
    select_qb.push_bind(pagination.items_per_page() as i64);
    select_qb.push(" OFFSET ");
    select_qb.push_bind(pagination.offset() as i64);

    let total: i64 = count_qb
        .build_query_scalar()
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let rows: Vec<CollectionRow> = select_qb
        .build_query_as()
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut dtos = hydrate_collection_dtos(&state.pool, &rows).await?;
    // Only the root collections have a common display configuration
    let only_roots = query
        .parent
        .as_deref()
        .is_some_and(|p| p.is_empty() || p.eq_ignore_ascii_case("null"));
    if query.with_columns != WithColumns::No && only_roots {
        let config = root_collections_configuration(&state.pool, &owner_id).await?;
        let columns = query.with_columns.of(&config);
        add_column_values(&state.pool, &owner_id, &mut dtos, columns, None).await?;
    }
    if query.with_counters {
        add_counters(&state.pool, &owner_id, &mut dtos, None).await?;
    }

    Ok(collection_response(
        format,
        "Collection",
        "/api/collections",
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |c| collection_iri(&c.id),
    ))
}

/// `POST /api/collections`
pub async fn create_collection(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    MergePatchJson(payload): MergePatchJson<CollectionCreateRequest>,
) -> Result<Response, ApiError> {
    let title = payload.title.trim().to_string();
    if title.is_empty() {
        return Err(ApiError::unprocessable(
            "title: This value should not be blank.",
            vec![ConstraintViolation {
                property_path: "title".to_string(),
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

    let color = match payload.color.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(c) => ColorPicker::normalize_six_char_hex(c).map_err(|msg| {
            ApiError::unprocessable(
                msg.clone(),
                vec![ConstraintViolation {
                    property_path: "color".to_string(),
                    message: msg,
                    code: None,
                }],
            )
        })?,
        None => ColorPicker::pick_random_color(),
    };

    let scraped_from_url = new_source_address(payload.scraped_from_url)?;

    let owner_id = auth.user.id.trim().to_string();
    let parent_id = payload
        .parent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| extract_id_from_iri(s).to_string());
    let template_id = payload
        .items_default_template
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| extract_id_from_iri(s).to_string());

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let parent_visibility = match parent_id.as_deref() {
        Some(pid) => Some(validate_collection_parent(&mut tx, &owner_id, None, pid).await?),
        None => None,
    };

    if let Some(ref tid) = template_id {
        let tpl_owned: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM koi_template WHERE id = $1 AND owner_id = $2)",
        )
        .bind(tid)
        .bind(&owner_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
        if !tpl_owned {
            return Err(ApiError::unprocessable(
                "itemsDefaultTemplate: Template not found.",
                vec![ConstraintViolation {
                    property_path: "itemsDefaultTemplate".to_string(),
                    message: "Template not found.".to_string(),
                    code: None,
                }],
            ));
        }
    }

    let final_visibility = compute_final_visibility(&visibility, parent_visibility.as_deref())
        .map_err(ApiError::bad_request)?;

    let children_dc = insert_display_configuration(
        &mut tx,
        &owner_id,
        payload.children_display_configuration.as_ref(),
    )
    .await?;
    let items_dc = insert_display_configuration(
        &mut tx,
        &owner_id,
        payload.items_display_configuration.as_ref(),
    )
    .await?;

    let id = Uuid::now_v7().to_string();
    let normalized_title = SearchNormalizer::normalize(&title);
    let empty_cached = serde_json::to_value(CollectionCachedValues::empty())
        .map_err(|err| ApiError::internal(format!("Serialization error: {err}")))?;
    let now = Utc::now().naive_utc();

    let insert_sql = format!(
        "INSERT INTO koi_collection ( \
            id, children_display_configuration_id, parent_id, owner_id, \
            items_display_configuration_id, items_default_template_id, title, normalized_title, \
            color, image, seen_counter, cached_values, visibility, parent_visibility, \
            final_visibility, created_at, scraped_from_url \
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, NULL, 0, $10, $11, $12, $13, $14, $15) \
         RETURNING {COLLECTION_SELECT_COLUMNS}"
    );

    let row = sqlx::query_as::<_, CollectionRow>(&insert_sql)
        .bind(&id)
        .bind(children_dc.id.trim())
        .bind(&parent_id)
        .bind(&owner_id)
        .bind(items_dc.id.trim())
        .bind(&template_id)
        .bind(&title)
        .bind(&normalized_title)
        .bind(&color)
        .bind(&empty_cached)
        .bind(&visibility)
        .bind(&parent_visibility)
        .bind(final_visibility)
        .bind(now)
        .bind(&scraped_from_url)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to create collection: {err}")))?;

    log_create(&mut tx, &owner_id, &id, &title, CLASS_COLLECTION).await?;
    recompute_user_collections_cached_values(&mut tx, &owner_id).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    let dto = row.to_dto(children_dc.to_dto(), items_dc.to_dto());
    let iri = collection_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Collection",
        &iri,
        &dto,
    ))
}

/// `GET /api/collections/{id}`
pub async fn get_collection(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let sql = format!(
        "UPDATE koi_collection \
         SET seen_counter = seen_counter + 1 \
         WHERE id = $1 AND owner_id = $2 \
         RETURNING {COLLECTION_SELECT_COLUMNS}"
    );

    let row = sqlx::query_as::<_, CollectionRow>(&sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = hydrate_collection_dtos(&state.pool, &[row])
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

/// `PUT /api/collections/{id}` (merge semantics) & `PATCH /api/collections/{id}`
pub async fn update_collection(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    MergePatchJson(payload): MergePatchJson<CollectionUpdateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let select_sql = format!(
        "SELECT {COLLECTION_SELECT_COLUMNS} FROM koi_collection WHERE id = $1 AND owner_id = $2"
    );
    let existing = sqlx::query_as::<_, CollectionRow>(&select_sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let title = match payload.title {
        Some(t) => {
            let trimmed = t.trim().to_string();
            if trimmed.is_empty() {
                return Err(ApiError::unprocessable(
                    "title: This value should not be blank.",
                    vec![ConstraintViolation {
                        property_path: "title".to_string(),
                        message: "This value should not be blank.".to_string(),
                        code: None,
                    }],
                ));
            }
            trimmed
        }
        None => existing.title.clone(),
    };
    let normalized_title = SearchNormalizer::normalize(&title);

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

    let color = match payload.color.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(c) => ColorPicker::normalize_six_char_hex(c).map_err(|msg| {
            ApiError::unprocessable(
                msg.clone(),
                vec![ConstraintViolation {
                    property_path: "color".to_string(),
                    message: msg,
                    code: None,
                }],
            )
        })?,
        None => existing.color.clone(),
    };

    let scraped_from_url =
        updated_source_address(payload.scraped_from_url, existing.scraped_from_url.clone())?;

    let (new_parent_id, new_parent_visibility, parent_changed) = match payload.parent {
        Some(Some(raw_parent)) => {
            let pid = extract_id_from_iri(raw_parent.trim()).to_string();
            if pid.is_empty() {
                (None, None, existing.trimmed_parent_id().is_some())
            } else {
                let p_vis =
                    validate_collection_parent(&mut tx, &owner_id, Some(&trimmed_id), &pid).await?;
                let changed = existing.trimmed_parent_id().as_deref() != Some(pid.as_str());
                (Some(pid), Some(p_vis), changed)
            }
        }
        Some(None) => (None, None, existing.trimmed_parent_id().is_some()),
        None => (
            existing.trimmed_parent_id(),
            existing.parent_visibility.clone(),
            false,
        ),
    };

    let new_template_id = match payload.items_default_template {
        Some(Some(raw)) => {
            let tid = extract_id_from_iri(raw.trim()).to_string();
            if tid.is_empty() {
                None
            } else {
                let tpl_owned: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM koi_template WHERE id = $1 AND owner_id = $2)",
                )
                .bind(&tid)
                .bind(&owner_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
                if !tpl_owned {
                    return Err(ApiError::unprocessable(
                        "itemsDefaultTemplate: Template not found.",
                        vec![ConstraintViolation {
                            property_path: "itemsDefaultTemplate".to_string(),
                            message: "Template not found.".to_string(),
                            code: None,
                        }],
                    ));
                }
                Some(tid)
            }
        }
        Some(None) => None,
        None => existing
            .items_default_template_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string),
    };

    let final_visibility = compute_final_visibility(&visibility, new_parent_visibility.as_deref())
        .map_err(ApiError::bad_request)?;
    let visibility_changed = final_visibility != existing.final_visibility;

    let mut image_to_unlink: Option<String> = None;
    let new_image = if payload.delete_image == Some(true) {
        image_to_unlink = existing.image.clone();
        None
    } else {
        existing.image.clone()
    };

    if let (Some(ref patch), Some(ref dc_id)) = (
        payload.children_display_configuration,
        existing.children_display_configuration_id,
    ) {
        apply_display_configuration_patch(&mut tx, dc_id.trim(), patch).await?;
    }

    if let (Some(ref patch), Some(ref dc_id)) = (
        payload.items_display_configuration,
        existing.items_display_configuration_id,
    ) {
        apply_display_configuration_patch(&mut tx, dc_id.trim(), patch).await?;
    }

    let now = Utc::now().naive_utc();
    let update_sql = format!(
        "UPDATE koi_collection \
         SET title = $1, normalized_title = $2, parent_id = $3, color = $4, \
             image = $5, items_default_template_id = $6, visibility = $7, \
             parent_visibility = $8, final_visibility = $9, updated_at = $10, \
             scraped_from_url = $11 \
         WHERE id = $12 AND owner_id = $13 \
         RETURNING {COLLECTION_SELECT_COLUMNS}"
    );

    let updated = sqlx::query_as::<_, CollectionRow>(&update_sql)
        .bind(&title)
        .bind(&normalized_title)
        .bind(&new_parent_id)
        .bind(&color)
        .bind(&new_image)
        .bind(&new_template_id)
        .bind(&visibility)
        .bind(&new_parent_visibility)
        .bind(final_visibility)
        .bind(now)
        .bind(&scraped_from_url)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to update collection: {err}")))?;

    if visibility_changed || parent_changed {
        cascade_collection_visibility(&mut tx, &owner_id, &trimmed_id, final_visibility).await?;
        recompute_user_collections_cached_values(&mut tx, &owner_id).await?;
    }

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    if let Some(ref rel_path) = image_to_unlink {
        unlink_upload(&state.config.uploads_dir, Some(rel_path));
    }

    let dto = hydrate_collection_dtos(&state.pool, &[updated])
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

/// `GET /api/collections/counters` (SPA helper: numbers of all collections and items)
pub async fn get_all_counters(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<CollectionCountersDto>, ApiError> {
    count_all(&state.pool, auth.user.id.trim()).await.map(Json)
}

/// `GET /api/collections/{id}/totals` (SPA helper)
pub async fn get_collection_totals(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<CollectionTotalsDto>, ApiError> {
    let owner_id = auth.user.id.trim();
    let id = id.trim();
    let owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM koi_collection WHERE id = $1 AND owner_id = $2)",
    )
    .bind(id)
    .bind(owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    if !owned {
        return Err(ApiError::not_found("Not Found"));
    }
    collection_totals(&state.pool, owner_id, id, None)
        .await
        .map(Json)
}

/// `GET /api/collections/{id}/delete-impact` (SPA helper)
pub async fn get_collection_delete_impact(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<CollectionDeleteImpactDto>, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let subtree_ids =
        fetch_owned_subtree(&state.pool, TreeTable::Collection, &owner_id, id.trim()).await?;

    let items: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM koi_item WHERE collection_id = ANY($1) AND owner_id = $2",
    )
    .bind(&subtree_ids)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok(Json(CollectionDeleteImpactDto {
        subcollections: subtree_ids.len() - 1,
        items,
    }))
}

/// `DELETE /api/collections/{id}`
pub async fn delete_collection(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let target_id = id.trim().to_string();

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    #[derive(sqlx::FromRow)]
    struct CollectionDeleteRow {
        id: String,
        parent_id: Option<String>,
        title: String,
        image: Option<String>,
        children_display_configuration_id: Option<String>,
        items_display_configuration_id: Option<String>,
    }

    struct CollectionDeleteInfo {
        title: String,
        image: Option<String>,
        children_dc_id: Option<String>,
        items_dc_id: Option<String>,
    }

    #[derive(sqlx::FromRow)]
    struct ItemDeleteRow {
        id: String,
        name: String,
        image: Option<String>,
        image_small_thumbnail: Option<String>,
        image_large_thumbnail: Option<String>,
    }

    #[derive(sqlx::FromRow)]
    struct DatumMediaRow {
        image: Option<String>,
        image_small_thumbnail: Option<String>,
        image_large_thumbnail: Option<String>,
        file: Option<String>,
        video: Option<String>,
    }

    // Load all user collections to find the target and its full subtree
    let all_cols = sqlx::query_as::<_, CollectionDeleteRow>(
        "SELECT id, parent_id, title, image, children_display_configuration_id, items_display_configuration_id \
         FROM koi_collection WHERE owner_id = $1",
    )
    .bind(&owner_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    // Parents come first, so the reverse is bottom-up for FK-safe deletion
    let subtree_ids = collect_subtree(
        all_cols
            .iter()
            .map(|col| (col.id.clone(), col.parent_id.clone())),
        &target_id,
    )
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let mut info_map: HashMap<String, CollectionDeleteInfo> = HashMap::new();

    for col in all_cols {
        let tcid = col.id.trim().to_string();
        info_map.insert(
            tcid,
            CollectionDeleteInfo {
                title: col.title,
                image: col.image,
                children_dc_id: col
                    .children_display_configuration_id
                    .as_deref()
                    .map(str::trim)
                    .map(ToString::to_string),
                items_dc_id: col
                    .items_display_configuration_id
                    .as_deref()
                    .map(str::trim)
                    .map(ToString::to_string),
            },
        );
    }

    // Gather all items in subtree
    let items_in_subtree = sqlx::query_as::<_, ItemDeleteRow>(
        "SELECT id, name, image, image_small_thumbnail, image_large_thumbnail \
         FROM koi_item WHERE collection_id = ANY($1) AND owner_id = $2",
    )
    .bind(&subtree_ids)
    .bind(&owner_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let item_ids: Vec<String> = items_in_subtree
        .iter()
        .map(|it| it.id.trim().to_string())
        .collect();

    // Gather all files to unlink after commit
    let mut files_to_unlink: Vec<String> = Vec::new();
    let mut dc_ids_to_delete: Vec<String> = Vec::new();

    for cid in &subtree_ids {
        if let Some(info) = info_map.get(cid) {
            if let Some(ref p) = info.image {
                files_to_unlink.push(p.clone());
            }
            if let Some(ref id) = info.children_dc_id {
                dc_ids_to_delete.push(id.clone());
            }
            if let Some(ref id) = info.items_dc_id {
                dc_ids_to_delete.push(id.clone());
            }
        }
    }

    for it in &items_in_subtree {
        for p in [
            it.image.as_ref(),
            it.image_small_thumbnail.as_ref(),
            it.image_large_thumbnail.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            files_to_unlink.push(p.clone());
        }
    }

    // Gather datum media files attached to these collections or items
    let datum_files = sqlx::query_as::<_, DatumMediaRow>(
        "SELECT image, image_small_thumbnail, image_large_thumbnail, file, video \
         FROM koi_datum \
         WHERE collection_id = ANY($1) OR item_id = ANY($2)",
    )
    .bind(&subtree_ids)
    .bind(&item_ids)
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

    // Delete dependent rows in FK-safe order
    sqlx::query("DELETE FROM koi_datum WHERE collection_id = ANY($1) OR item_id = ANY($2)")
        .bind(&subtree_ids)
        .bind(&item_ids)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if !item_ids.is_empty() {
        sqlx::query("DELETE FROM koi_loan WHERE item_id = ANY($1)")
            .bind(&item_ids)
            .execute(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

        sqlx::query("DELETE FROM koi_item WHERE id = ANY($1)")
            .bind(&item_ids)
            .execute(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    }

    sqlx::query("DELETE FROM koi_import WHERE collection_id = ANY($1)")
        .bind(&subtree_ids)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    // Delete collections bottom-up (children before parents)
    for cid in subtree_ids.iter().rev() {
        sqlx::query("DELETE FROM koi_collection WHERE id = $1")
            .bind(cid)
            .execute(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    }

    if !dc_ids_to_delete.is_empty() {
        sqlx::query("DELETE FROM koi_display_configuration WHERE id = ANY($1)")
            .bind(&dc_ids_to_delete)
            .execute(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    }

    // Log deletions
    for it in &items_in_subtree {
        log_delete(&mut tx, &owner_id, it.id.trim(), &it.name, CLASS_ITEM).await?;
    }
    for cid in &subtree_ids {
        if let Some(info) = info_map.get(cid) {
            log_delete(&mut tx, &owner_id, cid, &info.title, CLASS_COLLECTION).await?;
        }
    }

    recompute_user_collections_cached_values(&mut tx, &owner_id).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    for rel_path in files_to_unlink {
        unlink_upload(&state.config.uploads_dir, Some(&rel_path));
    }

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/collections/{id}/children`
/// Cross-user returns `200 OK` with `totalItems: 0, member: []` (API Platform ownership filter parity).
pub async fn list_collection_children(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Path(id): Path<String>,
    Query(query): Query<CollectionListQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let parent_id = id.trim().to_string();
    let iri = format!("/api/collections/{parent_id}/children");

    let owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM koi_collection WHERE id = $1 AND owner_id = $2)",
    )
    .bind(&parent_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if !owned {
        return Ok(empty_collection_response(
            format,
            "Collection",
            &iri,
            raw_query.as_deref(),
        ));
    }

    let pagination = query.pagination();
    let normalized_title = query
        .title
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(SearchNormalizer::normalize);

    let mut count_qb: QueryBuilder<'_, Postgres> =
        QueryBuilder::new("SELECT COUNT(*)::bigint FROM koi_collection WHERE owner_id = ");
    count_qb.push_bind(&owner_id);
    count_qb.push(" AND parent_id = ");
    count_qb.push_bind(&parent_id);

    let mut select_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
        "SELECT {COLLECTION_SELECT_COLUMNS} FROM koi_collection WHERE owner_id = "
    ));
    select_qb.push_bind(&owner_id);
    select_qb.push(" AND parent_id = ");
    select_qb.push_bind(&parent_id);

    if let Some(ref norm) = normalized_title {
        let pattern = contains_pattern(norm);
        count_qb.push(" AND normalized_title LIKE ");
        count_qb.push_bind(pattern.clone());
        select_qb.push(" AND normalized_title LIKE ");
        select_qb.push_bind(pattern);
    }

    let order_by = collection_order_clause(query.sort.as_deref(), query.direction.as_deref());
    select_qb.push(format!(" ORDER BY {order_by} LIMIT "));
    select_qb.push_bind(pagination.items_per_page() as i64);
    select_qb.push(" OFFSET ");
    select_qb.push_bind(pagination.offset() as i64);

    let total: i64 = count_qb
        .build_query_scalar()
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let rows: Vec<CollectionRow> = select_qb
        .build_query_as()
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut dtos = hydrate_collection_dtos(&state.pool, &rows).await?;
    if query.with_columns != WithColumns::No {
        let columns = columns_of_collection(
            &state.pool,
            &owner_id,
            &parent_id,
            "children_display_configuration_id",
            query.with_columns,
        )
        .await?;
        add_column_values(&state.pool, &owner_id, &mut dtos, &columns, None).await?;
    }
    if query.with_counters {
        add_counters(&state.pool, &owner_id, &mut dtos, None).await?;
    }

    Ok(collection_response(
        format,
        "Collection",
        &iri,
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |c| collection_iri(&c.id),
    ))
}

/// `GET /api/collections/available-columns` (SPA helper: columns that the root collections can show)
pub async fn list_root_available_columns(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Vec<String>>, ApiError> {
    let owner_id = auth.user.id.trim();
    let columns = available_collection_columns(&state.pool, owner_id, None).await?;
    Ok(Json(columns))
}

/// `GET /api/collections/{id}/children/available-columns` (SPA helper)
pub async fn list_children_available_columns(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<Vec<String>>, ApiError> {
    let owner_id = auth.user.id.trim();
    let columns = available_collection_columns(&state.pool, owner_id, Some(id.trim())).await?;
    Ok(Json(columns))
}

/// `GET /api/collections/{id}/items/available-columns` (SPA helper)
pub async fn list_items_available_columns(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<Vec<String>>, ApiError> {
    let owner_id = auth.user.id.trim();
    let columns = available_item_columns(&state.pool, owner_id, id.trim()).await?;
    Ok(Json(columns))
}

/// `GET /api/collections/{id}/parent`
pub async fn get_collection_parent(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let parent_id: Option<String> =
        sqlx::query_scalar("SELECT parent_id FROM koi_collection WHERE id = $1 AND owner_id = $2")
            .bind(&trimmed_id)
            .bind(&owner_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();

    let Some(pid) = parent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(ApiError::not_found("Not Found"));
    };

    let sql = format!(
        "SELECT {COLLECTION_SELECT_COLUMNS} FROM koi_collection WHERE id = $1 AND owner_id = $2"
    );
    let parent_row = sqlx::query_as::<_, CollectionRow>(&sql)
        .bind(pid)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = hydrate_collection_dtos(&state.pool, &[parent_row])
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| ApiError::internal("Failed to hydrate parent collection"))?;

    let iri = collection_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::OK,
        "Collection",
        &iri,
        &dto,
    ))
}

/// `GET /api/collections/{id}/items`
/// Cross-user returns `200 OK` with `totalItems: 0, member: []`.
pub async fn list_collection_items(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Path(id): Path<String>,
    Query(query): Query<CollectionItemsQuery>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let collection_id = id.trim().to_string();
    let iri = format!("/api/collections/{collection_id}/items");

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
            "Item",
            &iri,
            raw_query.as_deref(),
        ));
    }

    let pagination = query.pagination();
    let normalized_name = query
        .name
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(SearchNormalizer::normalize);

    let mut count_qb: QueryBuilder<'_, Postgres> =
        QueryBuilder::new("SELECT COUNT(*)::bigint FROM koi_item WHERE owner_id = ");
    count_qb.push_bind(&owner_id);
    count_qb.push(" AND collection_id = ");
    count_qb.push_bind(&collection_id);

    let mut select_qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
        "SELECT {ITEM_SELECT_COLUMNS_ALIASED} FROM koi_item i"
    ));
    push_item_sort_join(&mut select_qb, query.sort.as_deref(), None);
    select_qb.push(" WHERE i.owner_id = ");
    select_qb.push_bind(&owner_id);
    select_qb.push(" AND i.collection_id = ");
    select_qb.push_bind(&collection_id);

    if let Some(ref norm) = normalized_name {
        let pattern = contains_pattern(norm);
        count_qb.push(" AND normalized_name LIKE ");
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
    if query.with_columns != WithColumns::No {
        let columns = columns_of_collection(
            &state.pool,
            &owner_id,
            &collection_id,
            "items_display_configuration_id",
            query.with_columns,
        )
        .await?;
        add_column_values(&state.pool, &owner_id, &mut dtos, &columns, None).await?;
    }
    if query.with_loans {
        add_lent_marks(&state.pool, &auth.user, &mut dtos).await?;
    }

    Ok(collection_response(
        format,
        "Item",
        &iri,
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

/// `POST /api/collections/{id}/image` (multipart field `file`, returns `201 Created`)
pub async fn upload_collection_image(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let select_sql = format!(
        "SELECT {COLLECTION_SELECT_COLUMNS} FROM koi_collection WHERE id = $1 AND owner_id = $2"
    );
    let existing = sqlx::query_as::<_, CollectionRow>(&select_sql)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let (bytes, filename, content_type) = extract_multipart_file(&mut multipart, "file").await?;

    let new_image_path = save_collection_image(
        &state.config.uploads_dir,
        &owner_id,
        auth.user.disk_space_allowed,
        &bytes,
        filename.as_deref(),
        content_type.as_deref(),
    )?;

    let now = Utc::now().naive_utc();
    let update_sql = format!(
        "UPDATE koi_collection SET image = $1, updated_at = $2 \
         WHERE id = $3 AND owner_id = $4 \
         RETURNING {COLLECTION_SELECT_COLUMNS}"
    );
    let updated = sqlx::query_as::<_, CollectionRow>(&update_sql)
        .bind(&new_image_path)
        .bind(now)
        .bind(&trimmed_id)
        .bind(&owner_id)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| {
            unlink_upload(&state.config.uploads_dir, Some(&new_image_path));
            ApiError::internal(format!("Failed to save collection image: {err}"))
        })?;

    if let Some(ref old_img) = existing.image {
        if old_img != &new_image_path {
            unlink_upload(&state.config.uploads_dir, Some(old_img));
        }
    }

    let dto = hydrate_collection_dtos(&state.pool, &[updated])
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| ApiError::internal("Failed to hydrate collection"))?;

    let iri = collection_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Collection",
        &iri,
        &dto,
    ))
}

/// `GET /api/collections/{id}/guess-item-name`
pub async fn guess_item_name(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<GuessItemNameResponse>, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM koi_collection WHERE id = $1 AND owner_id = $2)",
    )
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if !owned {
        return Err(ApiError::not_found("Not Found"));
    }

    let names: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM koi_item WHERE collection_id = $1 AND owner_id = $2 ORDER BY created_at ASC, id ASC",
    )
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let suggestion = ItemNameGuesser::guess(&names);
    Ok(Json(GuessItemNameResponse { suggestion }))
}

/// `GET /api/collections/{id}/breadcrumbs`
pub async fn get_collection_breadcrumbs(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<Vec<BreadcrumbItem>>, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let start_id = id.trim().to_string();

    let rows: Vec<(String, Option<String>, String)> =
        sqlx::query_as("SELECT id, parent_id, title FROM koi_collection WHERE owner_id = $1")
            .bind(&owner_id)
            .fetch_all(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut map: HashMap<String, (Option<String>, String)> = HashMap::with_capacity(rows.len());
    for (cid, pid, title) in rows {
        map.insert(
            cid.trim().to_string(),
            (
                pid.as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string),
                title,
            ),
        );
    }

    if !map.contains_key(&start_id) {
        return Err(ApiError::not_found("Not Found"));
    }

    let mut trail: Vec<BreadcrumbItem> = Vec::new();
    let mut visited: HashSet<String> = HashSet::new();
    let mut cursor = Some(start_id);

    while let Some(cid) = cursor {
        if !visited.insert(cid.clone()) {
            break;
        }
        if let Some((pid, title)) = map.get(&cid) {
            trail.push(BreadcrumbItem {
                id: cid,
                title: title.clone(),
            });
            cursor = pid.clone();
        } else {
            break;
        }
    }

    trail.reverse();
    Ok(Json(trail))
}

pub async fn extract_multipart_file(
    multipart: &mut Multipart,
    expected_field: &str,
) -> Result<(Vec<u8>, Option<String>, Option<String>), ApiError> {
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|err| ApiError::bad_request(format!("Invalid multipart payload: {err}")))?
    {
        if field.name() == Some(expected_field) {
            let filename = field.file_name().map(ToString::to_string);
            let content_type = field.content_type().map(ToString::to_string);
            let bytes = field
                .bytes()
                .await
                .map_err(|err| ApiError::bad_request(format!("Failed to read file field: {err}")))?
                .to_vec();
            if bytes.is_empty() {
                return Err(ApiError::unprocessable(
                    "Uploaded file is empty.",
                    vec![ConstraintViolation {
                        property_path: expected_field.to_string(),
                        message: "Uploaded file is empty.".to_string(),
                        code: None,
                    }],
                ));
            }
            return Ok((bytes, filename, content_type));
        }
    }

    Err(ApiError::unprocessable(
        format!("Missing multipart field '{expected_field}'."),
        vec![ConstraintViolation {
            property_path: expected_field.to_string(),
            message: format!("Missing multipart field '{expected_field}'."),
            code: None,
        }],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcards_in_a_filter_are_ordinary_characters() {
        assert_eq!(contains_pattern("dune"), "%dune%");
        assert_eq!(contains_pattern(r"100%_\"), r"%100\%\_\\%");
    }
}
