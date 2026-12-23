use axum::extract::State;
use axum::response::IntoResponse;
use axum::Json;
use http::StatusCode;
use koillection_shared::{
    ConfirmGitHostKeyRequest, GenerateSshKeyResponse, GitHubPagesActionResponse,
    GitHubPagesVisibilityCheckRequest, TriggerGitHubPagesExportRequest,
    UpdateGitHubPagesConfigRequest,
};

use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::services::github_pages::dataset::ExportSelection;
use crate::services::github_pages::git_publisher::generate_ssh_deploy_keypair;
use crate::services::github_pages::{
    authorize_manual_export, check_visibility_warnings, confirm_host_key, default_config_dto,
    get_config_row, notify_content_changed, save_generated_ssh_keypair, test_user_connection,
    upsert_config, ConnectionTest, GitHubPagesJobMessage, ManualExportAuthorization,
};
use crate::state::AppState;

/// `GET /api/exports/github-pages/config`
pub async fn get_config(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<impl IntoResponse, ApiError> {
    let owner_id = auth.user.id.trim();
    let dto = match get_config_row(&state.pool, owner_id).await? {
        Some(row) => row.to_dto(),
        None => default_config_dto(),
    };
    Ok((StatusCode::OK, Json(dto)))
}

/// `PUT /api/exports/github-pages/config`
pub async fn update_config(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UpdateGitHubPagesConfigRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let owner_id = auth.user.id.trim();
    let dto = upsert_config(&state.pool, &state.config.app_secret, owner_id, &req).await?;
    Ok((StatusCode::OK, Json(dto)))
}

/// `POST /api/exports/github-pages/ssh-key`
pub async fn generate_ssh_key(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<impl IntoResponse, ApiError> {
    let owner_id = auth.user.id.trim();
    let (private_key, public_key) = generate_ssh_deploy_keypair()
        .await
        .map_err(ApiError::bad_request)?;

    save_generated_ssh_keypair(
        &state.pool,
        &state.config.app_secret,
        owner_id,
        &private_key,
        &public_key,
    )
    .await?;

    Ok((
        StatusCode::OK,
        Json(GenerateSshKeyResponse {
            ssh_public_key: public_key,
        }),
    ))
}

/// `POST /api/exports/github-pages/check-visibility`
pub async fn check_visibility(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<GitHubPagesVisibilityCheckRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let owner_id = auth.user.id.trim();
    let res = check_visibility_warnings(
        &state.pool,
        owner_id,
        &ExportSelection {
            collection_ids: req.selected_collection_ids,
            wishlist_ids: req.selected_wishlist_ids,
            album_ids: req.selected_album_ids,
            public_only: req.respect_public_visibility_only,
        },
    )
    .await?;
    Ok((StatusCode::OK, Json(res)))
}

/// `POST /api/exports/github-pages/test-connection`
pub async fn test_connection(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<impl IntoResponse, ApiError> {
    let owner_id = auth.user.id.trim();
    let test = test_user_connection(&state.pool, &state.config.app_secret, owner_id).await;
    let (ok, message, host_key, previous_fingerprint) = match test {
        Ok(ConnectionTest::Connected(message)) => (true, message, None, None),
        Ok(ConnectionTest::NeedsHostKey {
            message,
            key,
            previous_fingerprint,
        }) => (false, message, Some(key), previous_fingerprint),
        Err(err) => (false, err.detail, None, None),
    };
    Ok((
        StatusCode::OK,
        Json(GitHubPagesActionResponse {
            ok,
            message,
            requires_confirmation: false,
            warnings: vec![],
            confirmation_token: None,
            host_key,
            previous_fingerprint,
        }),
    ))
}

/// `PUT /api/exports/github-pages/host-key`
pub async fn update_host_key(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ConfirmGitHostKeyRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let owner_id = auth.user.id.trim();
    if confirm_host_key(&state.pool, owner_id, &req.key).await? {
        // Automatic exports waited for this
        notify_content_changed(&state.github_pages_tx, owner_id);
    }
    get_config(State(state), auth).await
}

/// `POST /api/exports/github-pages/trigger`
pub async fn trigger_export(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<TriggerGitHubPagesExportRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let authorization = authorize_manual_export(
        &state.pool,
        &owner_id,
        req.allow_non_public,
        req.confirmation_token.as_deref(),
    )
    .await?;

    if let ManualExportAuthorization::NeedsConfirmation { unconfirmed, token } = authorization {
        return Ok((
            StatusCode::OK,
            Json(GitHubPagesActionResponse {
                ok: false,
                message: format!(
                    "Your selection includes {} non-public element(s) you have not confirmed yet that would be published to GitHub Pages. Confirm to export anyway, or enable 'Respect public visibility only'.",
                    unconfirmed.len()
                ),
                requires_confirmation: true,
                warnings: unconfirmed,
                confirmation_token: Some(token),
                host_key: None,
                previous_fingerprint: None,
            }),
        ));
    }

    state
        .github_pages_tx
        .try_send(GitHubPagesJobMessage::ManualExport { owner_id })
        .map_err(|_| ApiError::internal("Export queue is full; please try again shortly"))?;

    Ok((
        StatusCode::ACCEPTED,
        Json(GitHubPagesActionResponse {
            ok: true,
            message: "GitHub Pages export queued. Status will update shortly.".to_string(),
            requires_confirmation: false,
            warnings: vec![],
            confirmation_token: None,
            host_key: None,
            previous_fingerprint: None,
        }),
    ))
}
