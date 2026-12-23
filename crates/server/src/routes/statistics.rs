use axum::extract::{Path, State};
use axum::Json;
use koillection_shared::{Feature, StatisticsDto};

use crate::api::error::ApiError;
use crate::auth::extractor::{AuthUser, OptionalAuthUser};
use crate::routes::shared::{allowed_visibilities, resolve_shared_user};
use crate::services::features::require_feature;
use crate::services::statistics::compute_statistics;
use crate::state::AppState;

/// `GET /api/statistics`
pub async fn get_statistics(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<StatisticsDto>, ApiError> {
    require_feature(&auth.user, Feature::Statistics)?;
    let dto = compute_statistics(&state.pool, &auth.user, None).await?;
    Ok(Json(dto))
}

/// `GET /api/shared/{username}/statistics`
pub async fn get_shared_statistics(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path(username): Path<String>,
) -> Result<Json<StatisticsDto>, ApiError> {
    let (owner, viewer_authenticated) =
        resolve_shared_user(&state.pool, &username, &viewer).await?;
    require_feature(&owner, Feature::Statistics)?;
    let vis = allowed_visibilities(viewer_authenticated);
    let dto = compute_statistics(&state.pool, &owner, Some(&vis)).await?;
    Ok(Json(dto))
}
