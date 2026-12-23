use std::sync::{Arc, OnceLock};

use axum::extract::FromRequestParts;
use chrono::Utc;
use http::header::{AUTHORIZATION, COOKIE};
use http::request::Parts;
use sqlx::PgPool;

use crate::api::error::ApiError;
use crate::auth::jwt::JwtClaims;
use crate::models::user::UserRow;
use crate::state::AppState;

/// Optional request extension populated by `AuthUser` so outer middleware can observe
/// which user performed a successful mutation (e.g. for automated GitHub Pages export).
#[derive(Clone, Default)]
pub struct AuthUserIdSlot(pub Arc<OnceLock<String>>);

const USER_SELECT_COLS: &str = "id, username, email, password, avatar, enabled, roles, currency, \
    locale, timezone, date_format, first_day_of_week, disk_space_allowed, visibility, \
    last_date_of_activity, theme, wishlists_feature_enabled, tags_feature_enabled, \
    signs_feature_enabled, albums_feature_enabled, loans_feature_enabled, \
    templates_feature_enabled, history_feature_enabled, statistics_feature_enabled, \
    scraping_feature_enabled, import_feature_enabled, search_in_data_by_default_enabled, \
    display_items_name_in_grid_view, search_results_display_mode, created_at, updated_at";

async fn load_user_from_claims(
    pool: &PgPool,
    claims: &JwtClaims,
    require_enabled: bool,
) -> Result<Option<UserRow>, ApiError> {
    let enabled_clause = if require_enabled {
        " AND enabled = TRUE"
    } else {
        ""
    };

    let sub = claims
        .sub
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let (query, lookup_val) = if let Some(user_id) = sub {
        (
            format!("SELECT {USER_SELECT_COLS} FROM koi_user WHERE id = $1{enabled_clause}"),
            user_id,
        )
    } else {
        // Legacy PHP lexik/jwt-authentication-bundle tokens omit `sub` and identify users by `username`
        (
            format!("SELECT {USER_SELECT_COLS} FROM koi_user WHERE username = $1{enabled_clause}"),
            claims.username.trim(),
        )
    };

    sqlx::query_as::<_, UserRow>(&query)
        .bind(lookup_val)
        .fetch_optional(pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))
}

/// Authenticated user extracted from `Authorization: Bearer <jwt>`.
/// Also updates `koi_user.last_date_of_activity` on authenticated requests (matching `ActivityListener`).
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub user: UserRow,
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = extract_bearer_token(parts)
            .ok_or_else(|| ApiError::unauthorized("JWT Token not found"))?;

        let claims = state
            .jwt
            .verify(token)
            .map_err(|_| ApiError::unauthorized("Invalid JWT Token"))?;

        let user = load_user_from_claims(&state.pool, &claims, false)
            .await?
            .ok_or_else(|| ApiError::unauthorized("User not found"))?;

        // Update last_date_of_activity once per UTC day (ActivityListener parity)
        let today = Utc::now().date_naive();
        if user.last_date_of_activity != Some(today) {
            if let Err(err) =
                sqlx::query("UPDATE koi_user SET last_date_of_activity = $1 WHERE id = $2")
                    .bind(today)
                    .bind(&user.id)
                    .execute(&state.pool)
                    .await
            {
                tracing::warn!(error = %err, user_id = %user.id, "Failed to update last_date_of_activity");
            }
        }

        if let Some(slot) = parts.extensions.get::<AuthUserIdSlot>() {
            let _ = slot.0.set(user.id.trim().to_string());
        }

        Ok(Self { user })
    }
}

/// Authenticated admin user extractor (`ROLE_ADMIN` required).
/// Returns `401 Unauthorized` if unauthenticated, `403 Forbidden` if not an admin.
#[derive(Debug, Clone)]
pub struct AdminUser {
    pub user: UserRow,
}

impl FromRequestParts<AppState> for AdminUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let auth = AuthUser::from_request_parts(parts, state).await?;
        if !auth.user.roles.0.iter().any(|r| r == "ROLE_ADMIN") {
            return Err(ApiError::forbidden("Admin access required."));
        }
        Ok(Self { user: auth.user })
    }
}

/// Optional authenticated user extractor (does not reject unauthenticated requests).
#[derive(Debug, Clone)]
pub struct OptionalAuthUser(pub Option<UserRow>);

impl FromRequestParts<AppState> for OptionalAuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let Some(token) = extract_bearer_token(parts) else {
            return Ok(Self(None));
        };

        let Ok(claims) = state.jwt.verify(token) else {
            return Ok(Self(None));
        };

        let user = load_user_from_claims(&state.pool, &claims, true).await?;

        Ok(Self(user))
    }
}

pub const AUTH_COOKIE_NAME: &str = "koi_token";

pub fn extract_bearer_token(parts: &Parts) -> Option<&str> {
    if let Some(token) = parts
        .headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| {
            s.strip_prefix("Bearer ")
                .or_else(|| s.strip_prefix("bearer "))
        })
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        return Some(token);
    }

    extract_cookie_token(parts)
}

fn extract_cookie_token(parts: &Parts) -> Option<&str> {
    for header_val in parts.headers.get_all(COOKIE) {
        let Ok(cookie_str) = header_val.to_str() else {
            continue;
        };
        for pair in cookie_str.split(';') {
            let trimmed = pair.trim();
            if let Some(val) = trimmed.strip_prefix(&format!("{AUTH_COOKIE_NAME}=")) {
                let token = val.trim();
                if !token.is_empty() {
                    return Some(token);
                }
            }
        }
    }
    None
}
