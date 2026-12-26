use axum::extract::{Path, State};
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use http::StatusCode;
use koillection_shared::{
    ConstraintViolation, DisplayConfigurationDto, DisplayConfigurationPatch,
    DisplayConfigurationSpaDto, RootDisplayConfigurationsResponse,
};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::api::content_negotiation::MergePatchJson;
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::display_configuration::{
    sanitize_columns, validate_display_configuration_patch, DisplayConfigurationRow,
};
use crate::state::AppState;

pub const DC_SELECT_COLUMNS: &str = "id, owner_id, label, display_mode, sorting_property, \
    sorting_type, sorting_direction, show_visibility, show_actions, show_number_of_children, \
    show_number_of_items, show_item_quantities, columns::text AS columns, created_at, updated_at";

pub async fn fetch_display_configuration(
    pool: &PgPool,
    id: &str,
) -> Result<Option<DisplayConfigurationRow>, ApiError> {
    let query = format!("SELECT {DC_SELECT_COLUMNS} FROM koi_display_configuration WHERE id = $1");
    sqlx::query_as::<_, DisplayConfigurationRow>(&query)
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))
}

pub async fn display_configuration_or_default(
    pool: &PgPool,
    id: Option<&str>,
) -> Result<DisplayConfigurationDto, ApiError> {
    let row = match id {
        Some(id) => fetch_display_configuration(pool, id).await?,
        None => None,
    };
    Ok(row.map(|row| row.to_dto()).unwrap_or_default())
}

/// The lists of entries that are not inside another one. Their settings belong to the user.
#[derive(Debug, Clone, Copy)]
pub enum RootList {
    Collections,
    Wishlists,
    Albums,
}

/// The display configuration of a user's root collections, wishlists or albums.
pub async fn root_configuration(
    pool: &PgPool,
    owner_id: &str,
    list: RootList,
) -> Result<DisplayConfigurationDto, ApiError> {
    let column = match list {
        RootList::Collections => "collections_display_configuration_id",
        RootList::Wishlists => "wishlists_display_configuration_id",
        RootList::Albums => "albums_display_configuration_id",
    };
    let config_id: Option<String> =
        sqlx::query_scalar(&format!("SELECT {column} FROM koi_user WHERE id = $1"))
            .bind(owner_id)
            .fetch_optional(pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();
    display_configuration_or_default(pool, config_id.as_deref()).await
}

pub async fn insert_display_configuration(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
    patch: Option<&DisplayConfigurationPatch>,
) -> Result<DisplayConfigurationRow, ApiError> {
    if let Some(p) = patch {
        if let Err(msg) = validate_display_configuration_patch(p) {
            return Err(ApiError::unprocessable(
                msg.clone(),
                vec![ConstraintViolation {
                    property_path: "displayConfiguration".to_string(),
                    message: msg,
                    code: None,
                }],
            ));
        }
    }

    let id = Uuid::now_v7().to_string();
    let now = Utc::now().naive_utc();

    let label = patch.and_then(|p| p.label.as_ref().and_then(|o| o.clone()));
    let display_mode = patch
        .and_then(|p| p.display_mode.clone())
        .unwrap_or_else(|| "grid".to_string());
    let sorting_property = patch.and_then(|p| p.sorting_property.as_ref().and_then(|o| o.clone()));
    let sorting_type = match patch.and_then(|p| p.sorting_type.as_ref()) {
        Some(opt) => opt.clone(),
        None => Some("text".to_string()),
    };
    let sorting_direction = patch
        .and_then(|p| p.sorting_direction.clone())
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "ASC".to_string());
    let show_visibility = patch.and_then(|p| p.show_visibility).unwrap_or(true);
    let show_actions = patch.and_then(|p| p.show_actions).unwrap_or(true);
    let show_number_of_children = patch
        .and_then(|p| p.show_number_of_children)
        .unwrap_or(true);
    let show_number_of_items = patch.and_then(|p| p.show_number_of_items).unwrap_or(true);
    let show_item_quantities = patch.and_then(|p| p.show_item_quantities).unwrap_or(false);
    let columns = match patch.and_then(|p| p.columns.as_ref()) {
        Some(opt) => sanitize_columns(opt.clone()),
        None => Some(Vec::new()),
    };
    let columns_json = columns.map(sqlx::types::Json);

    let insert_sql = format!(
        "INSERT INTO koi_display_configuration ( \
            id, owner_id, label, display_mode, sorting_property, sorting_type, \
            sorting_direction, show_visibility, show_actions, show_number_of_children, \
            show_number_of_items, show_item_quantities, columns, created_at \
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) \
         RETURNING {DC_SELECT_COLUMNS}"
    );

    sqlx::query_as::<_, DisplayConfigurationRow>(&insert_sql)
        .bind(&id)
        .bind(owner_id)
        .bind(&label)
        .bind(&display_mode)
        .bind(&sorting_property)
        .bind(&sorting_type)
        .bind(&sorting_direction)
        .bind(show_visibility)
        .bind(show_actions)
        .bind(show_number_of_children)
        .bind(show_number_of_items)
        .bind(show_item_quantities)
        .bind(&columns_json)
        .bind(now)
        .fetch_one(&mut **tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to create display configuration: {err}")))
}

pub async fn apply_display_configuration_patch(
    tx: &mut Transaction<'_, Postgres>,
    id: &str,
    patch: &DisplayConfigurationPatch,
) -> Result<DisplayConfigurationRow, ApiError> {
    if let Err(msg) = validate_display_configuration_patch(patch) {
        return Err(ApiError::unprocessable(
            msg.clone(),
            vec![ConstraintViolation {
                property_path: "displayConfiguration".to_string(),
                message: msg,
                code: None,
            }],
        ));
    }

    let select_sql =
        format!("SELECT {DC_SELECT_COLUMNS} FROM koi_display_configuration WHERE id = $1");
    let existing = sqlx::query_as::<_, DisplayConfigurationRow>(&select_sql)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("Display configuration not found"))?;

    let label = match &patch.label {
        Some(v) => v.clone(),
        None => existing.label,
    };
    let display_mode = patch.display_mode.clone().unwrap_or(existing.display_mode);
    let sorting_property = match &patch.sorting_property {
        Some(v) => v.clone(),
        None => existing.sorting_property,
    };
    let sorting_type = match &patch.sorting_type {
        Some(v) => v.clone(),
        None => existing.sorting_type,
    };
    let sorting_direction = patch
        .sorting_direction
        .as_deref()
        .map(str::to_ascii_uppercase)
        .unwrap_or(existing.sorting_direction);
    let show_visibility = patch.show_visibility.unwrap_or(existing.show_visibility);
    let show_actions = patch.show_actions.unwrap_or(existing.show_actions);
    let show_number_of_children = patch
        .show_number_of_children
        .unwrap_or(existing.show_number_of_children);
    let show_number_of_items = patch
        .show_number_of_items
        .unwrap_or(existing.show_number_of_items);
    let show_item_quantities = patch
        .show_item_quantities
        .unwrap_or(existing.show_item_quantities);
    let columns = match &patch.columns {
        Some(v) => sanitize_columns(v.clone()).map(|c| Value::from(c).to_string()),
        // Exactly as it is stored
        None => existing.columns,
    };
    let now = Utc::now().naive_utc();

    let update_sql = format!(
        "UPDATE koi_display_configuration \
         SET label = $1, display_mode = $2, sorting_property = $3, sorting_type = $4, \
             sorting_direction = $5, show_visibility = $6, show_actions = $7, \
             show_number_of_children = $8, show_number_of_items = $9, \
             show_item_quantities = $10, columns = $11::json, updated_at = $12 \
         WHERE id = $13 \
         RETURNING {DC_SELECT_COLUMNS}"
    );

    sqlx::query_as::<_, DisplayConfigurationRow>(&update_sql)
        .bind(&label)
        .bind(&display_mode)
        .bind(&sorting_property)
        .bind(&sorting_type)
        .bind(&sorting_direction)
        .bind(show_visibility)
        .bind(show_actions)
        .bind(show_number_of_children)
        .bind(show_number_of_items)
        .bind(show_item_quantities)
        .bind(&columns)
        .bind(now)
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to update display configuration: {err}")))
}

/// `GET /api/me/display-configurations`
/// Returns the authenticated user's 3 root display configurations (`collections`, `wishlists`, `albums`).
pub async fn get_root_display_configurations(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<impl IntoResponse, ApiError> {
    let user_id = auth.user.id.trim().to_string();
    let ids: (Option<String>, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT collections_display_configuration_id, \
                wishlists_display_configuration_id, \
                albums_display_configuration_id \
         FROM koi_user WHERE id = $1",
    )
    .bind(&user_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let collections = match ids.0.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => fetch_display_configuration(&state.pool, id)
            .await?
            .map(|r| r.to_spa_dto()),
        None => None,
    };
    let wishlists = match ids.1.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => fetch_display_configuration(&state.pool, id)
            .await?
            .map(|r| r.to_spa_dto()),
        None => None,
    };
    let albums = match ids.2.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => fetch_display_configuration(&state.pool, id)
            .await?
            .map(|r| r.to_spa_dto()),
        None => None,
    };

    Ok((
        StatusCode::OK,
        Json(RootDisplayConfigurationsResponse {
            collections,
            wishlists,
            albums,
        }),
    ))
}

/// `GET /api/display-configurations/{id}`
pub async fn get_display_configuration(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let user_id = auth.user.id.trim().to_string();
    let row = fetch_display_configuration(&state.pool, id.trim())
        .await?
        .filter(|r| r.owner_id.as_deref().map(str::trim) == Some(user_id.as_str()))
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    Ok((StatusCode::OK, Json(row.to_spa_dto())))
}

/// `PUT /api/display-configurations/{id}` & `PATCH /api/display-configurations/{id}`
pub async fn update_display_configuration(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    MergePatchJson(patch): MergePatchJson<DisplayConfigurationPatch>,
) -> Result<Json<DisplayConfigurationSpaDto>, ApiError> {
    let user_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let existing = fetch_display_configuration(&state.pool, &trimmed_id)
        .await?
        .filter(|r| r.owner_id.as_deref().map(str::trim) == Some(user_id.as_str()))
        .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let updated = apply_display_configuration_patch(&mut tx, existing.id.trim(), &patch).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    Ok(Json(updated.to_spa_dto()))
}
