use std::collections::HashMap;

use axum::extract::{Path, Query, State};
use axum::Json;
use http::StatusCode;
use koillection_shared::{
    ConstraintViolation, DatumLabelOptionDto, ItemDto, SearchBlockDto, SearchCreateRequest,
    SearchDto, SearchExecuteRequest, SearchExecuteResponse, SearchFilterDto, SearchUpdateRequest,
};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::display_configuration::DisplayConfigurationRow;
use crate::models::search::{SearchBlockRow, SearchFilterRow, SearchRow};
use crate::models::user::UserRow;
use crate::routes::display_configurations::{
    apply_display_configuration_patch, insert_display_configuration, DC_SELECT_COLUMNS,
};
use crate::services::advanced_search::{build_advanced_search_query, execute_advanced_search};
use crate::services::column_values::add_column_values;
use crate::services::lent_items::{add_lent_marks, LoansQuery};
use crate::state::AppState;

/// `GET /api/advanced-searches`
pub async fn list_advanced_searches(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Vec<SearchDto>>, ApiError> {
    let owner_id = auth.user.id.trim();
    let rows: Vec<SearchRow> = sqlx::query_as(
        "SELECT id, display_configuration_id, owner_id, name, number_of_results \
         FROM koi_search WHERE owner_id = $1 ORDER BY LOWER(COALESCE(name, '')) ASC, id ASC",
    )
    .bind(owner_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos = hydrate_searches(&state.pool, rows).await?;
    Ok(Json(dtos))
}

/// `GET /api/advanced-searches/{id}`
pub async fn get_advanced_search(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<SearchDto>, ApiError> {
    let owner_id = auth.user.id.trim();
    let row: SearchRow = sqlx::query_as(
        "SELECT id, display_configuration_id, owner_id, name, number_of_results \
         FROM koi_search WHERE id = $1 AND owner_id = $2",
    )
    .bind(id.trim())
    .bind(owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Saved search not found"))?;

    let mut dtos = hydrate_searches(&state.pool, vec![row]).await?;
    Ok(Json(dtos.remove(0)))
}

/// `POST /api/advanced-searches`
pub async fn create_advanced_search(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(payload): Json<SearchCreateRequest>,
) -> Result<(StatusCode, Json<SearchDto>), ApiError> {
    let owner_id = auth.user.id.trim();
    let name = payload.name.trim();
    if name.is_empty() {
        return Err(ApiError::unprocessable(
            "This value should not be blank.",
            vec![ConstraintViolation {
                property_path: "name".to_string(),
                message: "This value should not be blank.".to_string(),
                code: None,
            }],
        ));
    }

    // Validate blocks/filters before persisting
    build_advanced_search_query(owner_id, &payload.blocks)?;

    // Execute to compute initial result count
    let items = execute_advanced_search(&state.pool, owner_id, &payload.blocks).await?;
    let number_of_results = items.len() as i64;

    let search_id = Uuid::now_v7().to_string();
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let config =
        insert_display_configuration(&mut tx, owner_id, payload.display_configuration.as_ref())
            .await?;

    sqlx::query(
        "INSERT INTO koi_search (id, display_configuration_id, owner_id, name, number_of_results) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(&search_id)
    .bind(&config.id)
    .bind(owner_id)
    .bind(name)
    .bind(number_of_results)
    .execute(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let persisted_blocks = insert_blocks_and_filters(&mut tx, &search_id, &payload.blocks).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok((
        StatusCode::CREATED,
        Json(SearchDto {
            id: search_id,
            name: name.to_string(),
            number_of_results: Some(number_of_results),
            blocks: persisted_blocks,
            display_configuration: config.to_dto(),
        }),
    ))
}

/// `PUT /api/advanced-searches/{id}`
pub async fn update_advanced_search(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<SearchUpdateRequest>,
) -> Result<Json<SearchDto>, ApiError> {
    let owner_id = auth.user.id.trim();
    let search_id = id.trim().to_string();

    let existing: SearchRow = sqlx::query_as(
        "SELECT id, display_configuration_id, owner_id, name, number_of_results \
         FROM koi_search WHERE id = $1 AND owner_id = $2",
    )
    .bind(&search_id)
    .bind(owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Saved search not found"))?;

    let new_name = match payload.name {
        Some(ref n) => {
            let trimmed = n.trim();
            if trimmed.is_empty() {
                return Err(ApiError::unprocessable(
                    "This value should not be blank.",
                    vec![ConstraintViolation {
                        property_path: "name".to_string(),
                        message: "This value should not be blank.".to_string(),
                        code: None,
                    }],
                ));
            }
            trimmed.to_string()
        }
        None => existing.name.unwrap_or_default(),
    };

    let mut current_hydrated = hydrate_searches(
        &state.pool,
        vec![SearchRow {
            id: search_id.clone(),
            display_configuration_id: existing.display_configuration_id.clone(),
            owner_id: existing.owner_id,
            name: Some(new_name.clone()),
            number_of_results: existing.number_of_results,
        }],
    )
    .await?;
    let current = current_hydrated.remove(0);
    let target_blocks = payload.blocks.unwrap_or(current.blocks);

    // Validate and re-run to update result count
    build_advanced_search_query(owner_id, &target_blocks)?;
    let items = execute_advanced_search(&state.pool, owner_id, &target_blocks).await?;
    let number_of_results = items.len() as i64;

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query("UPDATE koi_search SET name = $1, number_of_results = $2 WHERE id = $3")
        .bind(&new_name)
        .bind(number_of_results)
        .bind(&search_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let display_configuration = match (
        &payload.display_configuration,
        &existing.display_configuration_id,
    ) {
        (None, _) => current.display_configuration,
        (Some(patch), Some(config_id)) => {
            apply_display_configuration_patch(&mut tx, config_id, patch)
                .await?
                .to_dto()
        }
        // Older versions saved searches without a configuration
        (Some(patch), None) => {
            let config = insert_display_configuration(&mut tx, owner_id, Some(patch)).await?;
            sqlx::query("UPDATE koi_search SET display_configuration_id = $1 WHERE id = $2")
                .bind(&config.id)
                .bind(&search_id)
                .execute(&mut *tx)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
            config.to_dto()
        }
    };

    // Replace blocks and filters
    sqlx::query(
        "DELETE FROM koi_search_filter WHERE block_id IN \
         (SELECT id FROM koi_search_block WHERE search_id = $1)",
    )
    .bind(&search_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query("DELETE FROM koi_search_block WHERE search_id = $1")
        .bind(&search_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let persisted_blocks = insert_blocks_and_filters(&mut tx, &search_id, &target_blocks).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok(Json(SearchDto {
        id: search_id,
        name: new_name,
        number_of_results: Some(number_of_results),
        blocks: persisted_blocks,
        display_configuration,
    }))
}

/// `DELETE /api/advanced-searches/{id}`
pub async fn delete_advanced_search(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let owner_id = auth.user.id.trim();
    let search_id = id.trim();

    let config_id: Option<String> = sqlx::query_scalar(
        "SELECT display_configuration_id FROM koi_search WHERE id = $1 AND owner_id = $2",
    )
    .bind(search_id)
    .bind(owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Saved search not found"))?;

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query(
        "DELETE FROM koi_search_filter WHERE block_id IN \
         (SELECT id FROM koi_search_block WHERE search_id = $1)",
    )
    .bind(search_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query("DELETE FROM koi_search_block WHERE search_id = $1")
        .bind(search_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query("DELETE FROM koi_search WHERE id = $1 AND owner_id = $2")
        .bind(search_id)
        .bind(owner_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if let Some(config_id) = config_id {
        sqlx::query("DELETE FROM koi_display_configuration WHERE id = $1")
            .bind(config_id)
            .execute(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    }

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/advanced-searches/execute`
pub async fn execute_adhoc_search(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(loans): Query<LoansQuery>,
    Json(payload): Json<SearchExecuteRequest>,
) -> Result<Json<SearchExecuteResponse>, ApiError> {
    let items = found_items(
        &state.pool,
        &auth.user,
        &payload.blocks,
        &payload.columns,
        loans,
    )
    .await?;
    let total_items = items.len();
    Ok(Json(SearchExecuteResponse { items, total_items }))
}

/// `POST /api/advanced-searches/{id}/execute`
pub async fn execute_saved_search(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Query(loans): Query<LoansQuery>,
) -> Result<Json<SearchExecuteResponse>, ApiError> {
    let owner_id = auth.user.id.trim();
    let search_id = id.trim();

    let row: SearchRow = sqlx::query_as(
        "SELECT id, display_configuration_id, owner_id, name, number_of_results \
         FROM koi_search WHERE id = $1 AND owner_id = $2",
    )
    .bind(search_id)
    .bind(owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Saved search not found"))?;

    let mut hydrated = hydrate_searches(&state.pool, vec![row]).await?;
    let search = hydrated.remove(0);

    let columns = search.display_configuration.shown_columns();
    let items = found_items(&state.pool, &auth.user, &search.blocks, columns, loans).await?;
    let total_items = items.len();

    let _ = sqlx::query("UPDATE koi_search SET number_of_results = $1 WHERE id = $2")
        .bind(total_items as i64)
        .bind(search_id)
        .execute(&state.pool)
        .await;

    Ok(Json(SearchExecuteResponse { items, total_items }))
}

async fn found_items(
    pool: &PgPool,
    owner: &UserRow,
    blocks: &[SearchBlockDto],
    columns: &[String],
    loans: LoansQuery,
) -> Result<Vec<ItemDto>, ApiError> {
    let owner_id = owner.id.trim();
    let rows = execute_advanced_search(pool, owner_id, blocks).await?;
    let mut items: Vec<ItemDto> = rows.into_iter().map(|r| r.to_dto()).collect();
    add_column_values(pool, owner_id, &mut items, columns, None).await?;
    if loans.with_loans {
        add_lent_marks(pool, owner, &mut items).await?;
    }
    Ok(items)
}

/// `GET /api/advanced-searches/datum-labels`
/// Returns all distinct `(label, type)` pairs from the user's item data.
pub async fn list_datum_labels(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Vec<DatumLabelOptionDto>>, ApiError> {
    let owner_id = auth.user.id.trim();
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT d.label, d.type \
         FROM koi_datum d \
         INNER JOIN koi_item i ON i.id = d.item_id \
         WHERE i.owner_id = $1 AND d.type NOT IN ('blank-line', 'section') \
         ORDER BY d.label ASC, d.type ASC",
    )
    .bind(owner_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok(Json(
        rows.into_iter()
            .map(|(label, datum_type)| DatumLabelOptionDto { label, datum_type })
            .collect(),
    ))
}

async fn insert_blocks_and_filters(
    tx: &mut Transaction<'_, Postgres>,
    search_id: &str,
    blocks: &[SearchBlockDto],
) -> Result<Vec<SearchBlockDto>, ApiError> {
    let mut persisted_blocks = Vec::with_capacity(blocks.len());

    for (block_idx, block) in blocks.iter().enumerate() {
        let block_id = Uuid::now_v7().to_string();
        let block_condition = if block_idx == 0 {
            None
        } else {
            block.condition.clone().or_else(|| Some("and".to_string()))
        };

        sqlx::query(
            "INSERT INTO koi_search_block (id, search_id, \"condition\") VALUES ($1, $2, $3)",
        )
        .bind(&block_id)
        .bind(search_id)
        .bind(&block_condition)
        .execute(&mut **tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

        let mut persisted_filters = Vec::with_capacity(block.filters.len());
        for (filter_idx, filter) in block.filters.iter().enumerate() {
            let filter_id = Uuid::now_v7().to_string();
            let filter_condition = if filter_idx == 0 {
                None
            } else {
                filter.condition.clone().or_else(|| Some("and".to_string()))
            };

            sqlx::query(
                "INSERT INTO koi_search_filter \
                 (id, block_id, \"condition\", type, datum_label, datum_type, operator, value) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
            )
            .bind(&filter_id)
            .bind(&block_id)
            .bind(&filter_condition)
            .bind(&filter.filter_type)
            .bind(&filter.datum_label)
            .bind(&filter.datum_type)
            .bind(&filter.operator)
            .bind(&filter.value)
            .execute(&mut **tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

            persisted_filters.push(SearchFilterDto {
                id: Some(filter_id),
                condition: filter_condition,
                filter_type: filter.filter_type.clone(),
                datum_label: filter.datum_label.clone(),
                datum_type: filter.datum_type.clone(),
                operator: filter.operator.clone(),
                value: filter.value.clone(),
            });
        }

        persisted_blocks.push(SearchBlockDto {
            id: Some(block_id),
            condition: block_condition,
            filters: persisted_filters,
        });
    }

    Ok(persisted_blocks)
}

async fn hydrate_searches(pool: &PgPool, rows: Vec<SearchRow>) -> Result<Vec<SearchDto>, ApiError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    let search_ids: Vec<String> = rows.iter().map(SearchRow::trimmed_id).collect();
    let block_rows: Vec<SearchBlockRow> = sqlx::query_as(
        "SELECT id, search_id, \"condition\" FROM koi_search_block \
         WHERE search_id = ANY($1) ORDER BY id ASC",
    )
    .bind(&search_ids)
    .fetch_all(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let block_ids: Vec<String> = block_rows.iter().map(SearchBlockRow::trimmed_id).collect();
    let filter_rows: Vec<SearchFilterRow> = if block_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(
            "SELECT id, block_id, \"condition\", type, datum_label, datum_type, operator, value \
             FROM koi_search_filter WHERE block_id = ANY($1) ORDER BY id ASC",
        )
        .bind(&block_ids)
        .fetch_all(pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    };

    let mut filters_by_block: HashMap<String, Vec<SearchFilterDto>> = HashMap::new();
    for f in filter_rows {
        let block_id = f.trimmed_block_id();
        filters_by_block
            .entry(block_id)
            .or_default()
            .push(SearchFilterDto {
                id: Some(f.trimmed_id()),
                condition: f.condition,
                filter_type: f.filter_type,
                datum_label: f.datum_label,
                datum_type: f.datum_type,
                operator: f.operator,
                value: f.value,
            });
    }

    let mut blocks_by_search: HashMap<String, Vec<SearchBlockDto>> = HashMap::new();
    for b in block_rows {
        let search_id = b.trimmed_search_id();
        let bid = b.trimmed_id();
        let filters = filters_by_block.remove(&bid).unwrap_or_default();
        blocks_by_search
            .entry(search_id)
            .or_default()
            .push(SearchBlockDto {
                id: Some(bid),
                condition: b.condition,
                filters,
            });
    }

    let config_ids: Vec<&str> = rows
        .iter()
        .filter_map(|s| s.display_configuration_id.as_deref())
        .collect();
    let config_rows: Vec<DisplayConfigurationRow> = sqlx::query_as(&format!(
        "SELECT {DC_SELECT_COLUMNS} FROM koi_display_configuration WHERE id = ANY($1)"
    ))
    .bind(&config_ids)
    .fetch_all(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    let configs: HashMap<&str, &DisplayConfigurationRow> = config_rows
        .iter()
        .map(|config| (config.id.as_str(), config))
        .collect();

    Ok(rows
        .into_iter()
        .map(|s| {
            let sid = s.trimmed_id();
            let config = s
                .display_configuration_id
                .as_deref()
                .and_then(|id| configs.get(id));
            let blocks = blocks_by_search.remove(&sid).unwrap_or_default();
            SearchDto {
                id: sid,
                name: s.name.unwrap_or_default(),
                number_of_results: s.number_of_results,
                blocks,
                display_configuration: config.map(|c| c.to_dto()).unwrap_or_default(),
            }
        })
        .collect())
}
