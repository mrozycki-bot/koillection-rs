use std::sync::{Arc, OnceLock};

use axum::extract::FromRequestParts;
use chrono::Utc;
use http::header::{AUTHORIZATION, COOKIE};
use http::request::Parts;

use crate::api::error::ApiError;
use crate::auth::jwt::{password_fingerprint, JwtClaims};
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

/// Longest lifetime of a token issued by Legacy PHP (the lexik/jwt-authentication-bundle default).
const LEGACY_PHP_MAX_TTL_SECONDS: i64 = 3600;

/// Decides whether a token with a valid signature may still be used for `user`.
///
/// The user must be enabled, and the token must have been issued for their current password.
/// Legacy PHP tokens name no password; they are recognised by the missing `sub` and their short
/// lifetime, and stay valid until they expire. Everything else without `pwf` was issued before
/// this check existed and is refused.
fn is_token_valid_for(claims: &JwtClaims, user: &UserRow) -> bool {
    if !user.enabled {
        return false;
    }
    match &claims.pwf {
        Some(fingerprint) => *fingerprint == password_fingerprint(&user.password),
        None => {
            claims.sub.is_none()
                && claims.exp.saturating_sub(claims.iat) <= LEGACY_PHP_MAX_TTL_SECONDS
        }
    }
}

/// Resolves a token to its user, or `None` if it must not be accepted. Every request that accepts
/// a token goes through here.
async fn authenticate(state: &AppState, token: &str) -> Result<Option<AuthUser>, ApiError> {
    let Ok(claims) = state.jwt.verify(token) else {
        return Ok(None);
    };

    // Legacy PHP lexik/jwt-authentication-bundle tokens omit `sub` and identify users by `username`
    let (column, lookup_val) = match claims.sub.as_deref() {
        Some(user_id) => ("id", user_id),
        None => ("username", claims.username.as_str()),
    };
    let user = sqlx::query_as::<_, UserRow>(&format!(
        "SELECT {USER_SELECT_COLS} FROM koi_user WHERE {column} = $1"
    ))
    .bind(lookup_val.trim())
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok(user
        .filter(|user| is_token_valid_for(&claims, user))
        .map(|user| AuthUser { user, claims }))
}

/// Authenticated user extracted from `Authorization: Bearer <jwt>` or the session cookie.
/// Also updates `koi_user.last_date_of_activity` on authenticated requests (matching `ActivityListener`).
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub user: UserRow,
    pub claims: JwtClaims,
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = extract_bearer_token(parts)
            .ok_or_else(|| ApiError::unauthorized("JWT Token not found"))?;

        let auth = authenticate(state, token)
            .await?
            .ok_or_else(|| ApiError::unauthorized("Invalid JWT Token"))?;
        let user = &auth.user;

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

        Ok(auth)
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
        if !auth.user.is_admin() {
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

        let auth = authenticate(state, token).await?;

        Ok(Self(auth.map(|auth| auth.user)))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::user::test_user;

    fn rust_claims(user: &UserRow) -> JwtClaims {
        JwtClaims {
            sub: Some(user.id.clone()),
            username: user.username.clone(),
            roles: user.effective_roles(),
            iat: 1_000,
            exp: 1_000 + 86_400,
            pwf: Some(password_fingerprint(&user.password)),
        }
    }

    fn php_claims(user: &UserRow) -> JwtClaims {
        JwtClaims {
            sub: None,
            pwf: None,
            exp: 1_000 + LEGACY_PHP_MAX_TTL_SECONDS,
            ..rust_claims(user)
        }
    }

    #[test]
    fn accepts_a_token_issued_for_the_current_password() {
        let user = test_user("alice");
        assert!(is_token_valid_for(&rust_claims(&user), &user));
    }

    #[test]
    fn rejects_a_token_issued_for_an_earlier_password() {
        let mut user = test_user("alice");
        let claims = rust_claims(&user);
        user.password = "$2y$10$another-hash".to_string();
        assert!(!is_token_valid_for(&claims, &user));
    }

    #[test]
    fn rejects_earlier_rust_tokens_without_fingerprint() {
        let user = test_user("alice");
        for exp in [1_000 + 86_400, 1_000 + 60] {
            let claims = JwtClaims {
                pwf: None,
                exp,
                ..rust_claims(&user)
            };
            assert!(!is_token_valid_for(&claims, &user));
        }
    }

    #[test]
    fn accepts_php_tokens_with_their_short_lifetime_only() {
        let user = test_user("alice");
        assert!(is_token_valid_for(&php_claims(&user), &user));

        let long_lived = JwtClaims {
            exp: 1_001 + LEGACY_PHP_MAX_TTL_SECONDS,
            ..php_claims(&user)
        };
        assert!(!is_token_valid_for(&long_lived, &user));
    }

    #[test]
    fn rejects_every_token_of_a_disabled_user() {
        let mut user = test_user("alice");
        user.enabled = false;
        assert!(!is_token_valid_for(&rust_claims(&user), &user));
        assert!(!is_token_valid_for(&php_claims(&user), &user));
    }
}
