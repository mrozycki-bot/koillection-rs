//! Login through an OpenID Connect provider, and linking its account to a user.

use axum::extract::{Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use chrono::Utc;
use http::{HeaderMap, StatusCode};
use koillection_shared::{
    OidcLinkDto, OidcLinkRequest, OidcLinkStartDto, OidcProblem, OIDC_PROBLEM_PARAMETER,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::api::client_address::ClientAddress;
use crate::api::content_negotiation::MergePatchJson;
use crate::api::error::ApiError;
use crate::auth::cookie::LoginCookies;
use crate::auth::extractor::{AuthUser, OptionalAuthUser};
use crate::auth::oidc::{FlowPurpose, Identity, OidcProvider};
use crate::models::user::UserRow;
use crate::routes::auth::{issue_token, USER_SELECT_COLUMNS};
use crate::routes::me::wrong_current_password;
use crate::state::AppState;

const LOGIN_PAGE: &str = "/login";
const START_PAGE: &str = "/collections";
const PROFILE_PAGE: &str = "/profile";

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LoginQuery {
    stay_signed_in: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct CallbackQuery {
    code: Option<String>,
    state: String,
    error: Option<String>,
}

fn provider(state: &AppState) -> Result<&OidcProvider, ApiError> {
    state
        .oidc
        .as_deref()
        .ok_or_else(|| ApiError::not_found("This server has no OpenID Connect provider."))
}

fn redirect_with_problem(page: &str, problem: OidcProblem) -> Response {
    Redirect::to(&format!(
        "{page}?{OIDC_PROBLEM_PARAMETER}={}",
        problem.code()
    ))
    .into_response()
}

fn database_error(err: sqlx::Error) -> ApiError {
    ApiError::internal(format!("Database error: {err}"))
}

/// `GET /api/auth/oidc/login`
/// Sends the browser to the provider.
pub async fn login(
    State(state): State<AppState>,
    Query(query): Query<LoginQuery>,
) -> Result<Response, ApiError> {
    let provider = provider(&state)?;
    let https = state.security.uses_https(provider.public_url());
    let purpose = FlowPurpose::Login {
        stay_signed_in: query.stay_signed_in,
    };
    Ok(match provider.start(purpose, https).await {
        Ok(start) => (start.cookie, Redirect::to(start.provider_url.as_str())).into_response(),
        Err(problem) => redirect_with_problem(LOGIN_PAGE, problem),
    })
}

/// `GET /api/auth/oidc/callback`
/// The provider sends the browser here. Always answers with a page of the app, because the browser
/// shows the answer.
pub async fn callback(
    State(state): State<AppState>,
    OptionalAuthUser(signed_in): OptionalAuthUser,
    Query(query): Query<CallbackQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let provider = provider(&state)?;
    let https = state.security.uses_https(provider.public_url());
    let answer = match provider.flow(&headers, https) {
        Some(flow) if flow.matches(&query.state) => {
            let purpose = flow.purpose.clone();
            let page = match purpose {
                FlowPurpose::Login { .. } => LOGIN_PAGE,
                FlowPurpose::Link { .. } => PROFILE_PAGE,
            };
            let identity = match (query.code, query.error.as_deref()) {
                (_, Some("access_denied")) => Err(OidcProblem::Cancelled),
                (Some(code), None) => provider.finish(flow, code).await,
                (_, error) => {
                    // From the address, so shortened and quoted
                    let error: String = error.unwrap_or("no code").chars().take(100).collect();
                    tracing::warn!(?error, "The OpenID Connect provider refused a login");
                    Err(OidcProblem::Failed)
                }
            };
            let result = match identity {
                Ok(identity) => match purpose {
                    FlowPurpose::Login { stay_signed_in } => {
                        sign_in(&state, &identity, stay_signed_in, https).await?
                    }
                    FlowPurpose::Link { user_id } => {
                        link(&state, &identity, &user_id, signed_in.as_ref()).await?
                    }
                },
                Err(problem) => Err(problem),
            };
            result.unwrap_or_else(|problem| redirect_with_problem(page, problem))
        }
        _ => redirect_with_problem(
            // The login page would send someone who is signed in away, without the message
            if signed_in.is_some() {
                PROFILE_PAGE
            } else {
                LOGIN_PAGE
            },
            OidcProblem::Expired,
        ),
    };

    let mut answer = answer;
    // Added, because the answer can already set the login cookie
    for (name, value) in &provider.end_flow(https) {
        answer.headers_mut().append(name, value.clone());
    }
    Ok(answer)
}

async fn sign_in(
    state: &AppState,
    identity: &Identity,
    stay_signed_in: bool,
    https: bool,
) -> Result<Result<Response, OidcProblem>, ApiError> {
    let user = sqlx::query_as::<_, UserRow>(&format!(
        "SELECT {USER_SELECT_COLUMNS} FROM koi_user WHERE id = \
         (SELECT user_id FROM koi_user_identity WHERE issuer = $1 AND subject = $2)"
    ))
    .bind(&identity.issuer)
    .bind(&identity.subject)
    .fetch_optional(&state.pool)
    .await
    .map_err(database_error)?;
    let Some(user) = user else {
        return Ok(Err(OidcProblem::NotLinked));
    };
    if !user.enabled {
        return Ok(Err(OidcProblem::Disabled));
    }
    let login = issue_token(&state.jwt, &user, FlowPurpose::lifetime(stay_signed_in))?;
    let cookies = LoginCookies::new(https).issue(&login);
    Ok(Ok((cookies, Redirect::to(START_PAGE)).into_response()))
}

async fn link(
    state: &AppState,
    identity: &Identity,
    user_id: &str,
    signed_in: Option<&UserRow>,
) -> Result<Result<Response, OidcProblem>, ApiError> {
    // Someone else may have signed in to this browser in the meantime
    if signed_in.is_none_or(|user| user.id.trim() != user_id) {
        return Ok(Err(OidcProblem::SignedOut));
    }
    let added = sqlx::query(
        "INSERT INTO koi_user_identity (id, user_id, issuer, subject, created_at) \
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT DO NOTHING",
    )
    .bind(Uuid::now_v7().to_string())
    .bind(user_id)
    .bind(&identity.issuer)
    .bind(&identity.subject)
    .bind(Utc::now().naive_utc())
    .execute(&state.pool)
    .await
    .map_err(database_error)?
    .rows_affected()
        > 0;
    if !added {
        let owner: Option<String> = sqlx::query_scalar(
            "SELECT user_id FROM koi_user_identity WHERE issuer = $1 AND subject = $2",
        )
        .bind(&identity.issuer)
        .bind(&identity.subject)
        .fetch_optional(&state.pool)
        .await
        .map_err(database_error)?;
        match owner {
            Some(owner) if owner.trim() == user_id => {}
            Some(_) => return Ok(Err(OidcProblem::LinkedElsewhere)),
            None => return Ok(Err(OidcProblem::AlreadyLinked)),
        }
    }
    Ok(Ok(Redirect::to(PROFILE_PAGE).into_response()))
}

async fn is_linked(state: &AppState, issuer: &str, user_id: &str) -> Result<bool, ApiError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM koi_user_identity WHERE issuer = $1 AND user_id = $2)",
    )
    .bind(issuer)
    .bind(user_id)
    .fetch_one(&state.pool)
    .await
    .map_err(database_error)
}

/// `GET /api/me/oidc`
pub async fn get_link(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<OidcLinkDto>, ApiError> {
    let linked = match &state.oidc {
        Some(provider) => is_linked(&state, provider.issuer(), auth.user.id.trim()).await?,
        None => false,
    };
    Ok(Json(OidcLinkDto {
        available: state.oidc.is_some(),
        linked,
    }))
}

/// A login left open must not be enough to change how someone can sign in.
async fn require_current_password(
    state: &AppState,
    client: &ClientAddress,
    user: &UserRow,
    current_password: &str,
) -> Result<(), ApiError> {
    let missing = "Enter your current password to change how you sign in.";
    match wrong_current_password(state, client, user, current_password, missing).await? {
        Some(problem) => Err(ApiError::unprocessable(
            problem.message.clone(),
            vec![problem],
        )),
        None => Ok(()),
    }
}

/// `POST /api/me/oidc/link`
/// Starts linking. It is complete once the browser returns from the provider.
pub async fn start_link(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientAddress,
    MergePatchJson(payload): MergePatchJson<OidcLinkRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let provider = provider(&state)?;
    require_current_password(&state, &client, &auth.user, &payload.current_password).await?;
    let user_id = auth.user.id.trim().to_string();
    if is_linked(&state, provider.issuer(), &user_id).await? {
        return Err(ApiError::conflict(OidcProblem::AlreadyLinked.message()));
    }
    let https = state.security.uses_https(provider.public_url());
    let start = provider
        .start(FlowPurpose::Link { user_id }, https)
        .await
        .map_err(|problem| ApiError::unavailable(problem.message()))?;
    Ok((
        start.cookie,
        Json(OidcLinkStartDto {
            provider_url: start.provider_url.into(),
        }),
    ))
}

/// `POST /api/me/oidc/unlink`
pub async fn unlink(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientAddress,
    MergePatchJson(payload): MergePatchJson<OidcLinkRequest>,
) -> Result<StatusCode, ApiError> {
    let provider = provider(&state)?;
    require_current_password(&state, &client, &auth.user, &payload.current_password).await?;
    sqlx::query("DELETE FROM koi_user_identity WHERE issuer = $1 AND user_id = $2")
        .bind(provider.issuer())
        .bind(auth.user.id.trim())
        .execute(&state.pool)
        .await
        .map_err(database_error)?;
    Ok(StatusCode::NO_CONTENT)
}
