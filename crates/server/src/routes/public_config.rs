use axum::extract::State;
use axum::response::IntoResponse;
use axum::Json;
use http::header::CONTENT_TYPE;
use http::StatusCode;

use crate::api::error::ApiError;
use crate::services::configuration::{
    build_public_config, build_pwa_manifest, load_all_configuration,
};
use crate::state::AppState;

/// `GET /api/config/public` (public, no auth required).
pub async fn get_public_config(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let map = load_all_configuration(&state.pool).await?;
    let dto = build_public_config(&map);
    Ok((StatusCode::OK, Json(dto)))
}

/// `GET /manifest.json` (public PWA manifest, no auth required).
pub async fn get_manifest(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    let map = load_all_configuration(&state.pool).await?;
    let public_cfg = build_public_config(&map);
    let manifest = build_pwa_manifest(&public_cfg.app_name, public_cfg.app_logo_paths.as_ref());
    let body = serde_json::to_string(&manifest)
        .map_err(|err| ApiError::internal(format!("Failed to serialize manifest: {err}")))?;

    Ok((
        StatusCode::OK,
        [(CONTENT_TYPE, "application/manifest+json")],
        body,
    ))
}
