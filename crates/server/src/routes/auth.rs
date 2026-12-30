use axum::extract::State;
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use http::StatusCode;
use koillection_shared::{
    AuthSessionResponse, AuthStatusResponse, AuthTokenRequest, AuthTokenResponse,
    ConstraintViolation, FirstConnectionRequest, LoginRequest,
};
use regex::Regex;
use sqlx::PgExecutor;
use uuid::Uuid;

use crate::api::client_address::ClientAddress;
use crate::api::content_negotiation::MergePatchJson;
use crate::api::error::ApiError;
use crate::auth::cookie::LoginCookies;
use crate::auth::extractor::{AuthUser, OptionalAuthUser};
use crate::auth::jwt::{JwtManager, LoginLifetime, LoginToken};
use crate::auth::login_limit::Account;
use crate::auth::password::{
    hash_password, password_problem, verify_password, HASH_OF_UNKNOWN_USER,
};
use crate::models::user::UserRow;
use crate::services::features::effective_features;
use crate::state::AppState;

/// Issues a token for `user`, bound to their current password. All tokens are issued here, so a
/// disabled user cannot get one.
pub(crate) fn issue_token(
    jwt: &JwtManager,
    user: &UserRow,
    lifetime: LoginLifetime,
) -> Result<LoginToken, ApiError> {
    if !user.enabled {
        return Err(ApiError::forbidden("This account is disabled."));
    }
    jwt.sign(
        &user.id,
        &user.username,
        user.effective_roles(),
        &user.password,
        lifetime,
    )
    .map_err(|err| ApiError::internal(format!("JWT signing error: {err}")))
}

pub(super) const USER_SELECT_COLUMNS: &str =
    "id, username, email, password, avatar, enabled, roles, \
    currency, locale, timezone, date_format, first_day_of_week, disk_space_allowed, visibility, \
    last_date_of_activity, theme, wishlists_feature_enabled, tags_feature_enabled, \
    signs_feature_enabled, albums_feature_enabled, loans_feature_enabled, \
    templates_feature_enabled, history_feature_enabled, statistics_feature_enabled, \
    scraping_feature_enabled, import_feature_enabled, search_in_data_by_default_enabled, \
    display_items_name_in_grid_view, search_results_display_mode, created_at, updated_at";

/// Unknown users get a hash, too, so that checking their password takes as long.
fn stored_hash(user: Option<&UserRow>) -> &str {
    user.map_or(HASH_OF_UNKNOWN_USER, |user| &user.password)
}

/// `POST /api/authentication_token`
/// Legacy API Platform JWT authentication (username only). Unlike Legacy PHP, refuses disabled users.
pub async fn authentication_token(
    State(state): State<AppState>,
    client: ClientAddress,
    MergePatchJson(payload): MergePatchJson<AuthTokenRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let query = format!("SELECT {USER_SELECT_COLUMNS} FROM koi_user WHERE username = $1");
    let user = sqlx::query_as::<_, UserRow>(&query)
        .bind(&payload.username)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let attempt = state
        .login_limiter
        .start(&client, Account::Entered(&payload.username))
        .await?;
    let is_right = verify_password(&payload.password, stored_hash(user.as_ref())).await;
    // A disabled user gets the same answer as for a wrong password
    let Some(user) = user.filter(|user| is_right && user.enabled) else {
        return Err(ApiError::unauthorized("Invalid credentials."));
    };
    attempt.succeeded();

    let login = issue_token(&state.jwt, &user, LoginLifetime::Day)?;

    Ok((
        StatusCode::OK,
        Json(AuthTokenResponse { token: login.token }),
    ))
}

/// `POST /api/auth/login`
/// SPA login accepting username or email and rejecting disabled accounts (`enabled = false`).
pub async fn spa_login(
    State(state): State<AppState>,
    client: ClientAddress,
    cookies: LoginCookies,
    MergePatchJson(payload): MergePatchJson<LoginRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let identifier = payload.login.trim();
    if identifier.is_empty() || payload.password.is_empty() {
        return Err(ApiError::unauthorized("Invalid credentials."));
    }

    let query =
        format!("SELECT {USER_SELECT_COLUMNS} FROM koi_user WHERE username = $1 OR email = $1");
    let user = sqlx::query_as::<_, UserRow>(&query)
        .bind(identifier)
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let attempt = state
        .login_limiter
        .start(&client, Account::Entered(identifier))
        .await?;
    let is_right = verify_password(&payload.password, stored_hash(user.as_ref())).await;
    let Some(user) = user.filter(|_| is_right) else {
        return Err(ApiError::unauthorized("Invalid credentials."));
    };
    attempt.succeeded();

    if !user.enabled {
        return Err(ApiError::forbidden("This account is disabled."));
    }

    let today = Utc::now().date_naive();
    if let Err(err) = sqlx::query("UPDATE koi_user SET last_date_of_activity = $1 WHERE id = $2")
        .bind(today)
        .bind(&user.id)
        .execute(&state.pool)
        .await
    {
        tracing::warn!(error = %err, user_id = %user.id, "Failed to update last_date_of_activity");
    }

    let lifetime = if payload.stay_signed_in {
        LoginLifetime::Month
    } else {
        LoginLifetime::Day
    };
    let login = issue_token(&state.jwt, &user, lifetime)?;

    Ok((
        StatusCode::OK,
        cookies.issue(&login),
        Json(AuthSessionResponse {
            token: login.token,
            user: user.to_summary(effective_features(&state.pool, &user).await?),
        }),
    ))
}

async fn refuse_if_users_exist(executor: impl PgExecutor<'_>) -> Result<(), ApiError> {
    let has_users: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM koi_user)")
        .fetch_one(executor)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    if has_users {
        return Err(ApiError::forbidden(
            "First connection setup is no longer available.",
        ));
    }
    Ok(())
}

/// `POST /api/auth/first-connection`
/// Allowed ONLY when 0 users exist. Creates initial `ROLE_ADMIN` user + 3 root `DisplayConfiguration`s.
pub async fn first_connection(
    State(state): State<AppState>,
    cookies: LoginCookies,
    MergePatchJson(payload): MergePatchJson<FirstConnectionRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let violations = validate_first_connection(&payload);
    if !violations.is_empty() {
        let detail = violations
            .iter()
            .map(|v| format!("{}: {}", v.property_path, v.message))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(ApiError::unprocessable(detail, violations));
    }

    // Before hashing, so that visitors cannot keep the server busy with it
    refuse_if_users_exist(&state.pool).await?;
    let password_hash = hash_password(&payload.password)
        .await
        .map_err(|err| ApiError::internal(format!("Password hashing error: {err}")))?;

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    // Nobody else can add a user until the transaction ends. The table is empty, so there are no
    // rows to lock
    sqlx::query("LOCK TABLE koi_user IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to lock users: {err}")))?;
    refuse_if_users_exist(&mut *tx).await?;

    let user_id = Uuid::now_v7().to_string();
    let col_dc_id = Uuid::now_v7().to_string();
    let wish_dc_id = Uuid::now_v7().to_string();
    let album_dc_id = Uuid::now_v7().to_string();
    let now = Utc::now().naive_utc();
    let roles = serde_json::json!(["ROLE_ADMIN", "ROLE_USER"]);

    sqlx::query(
        "INSERT INTO koi_user ( \
            id, username, email, password, enabled, roles, currency, locale, timezone, \
            date_format, first_day_of_week, disk_space_allowed, visibility, theme, \
            wishlists_feature_enabled, tags_feature_enabled, signs_feature_enabled, \
            albums_feature_enabled, loans_feature_enabled, templates_feature_enabled, \
            history_feature_enabled, statistics_feature_enabled, scraping_feature_enabled, \
            import_feature_enabled, search_in_data_by_default_enabled, \
            display_items_name_in_grid_view, search_results_display_mode, created_at \
        ) VALUES ( \
            $1, $2, $3, $4, TRUE, $5, 'EUR', 'en', 'UTC', \
            'Y-m-d', 1, 536870912, 'private', 'browser', \
            TRUE, TRUE, TRUE, TRUE, TRUE, TRUE, TRUE, TRUE, TRUE, TRUE, FALSE, \
            FALSE, 'grid', $6 \
        )",
    )
    .bind(&user_id)
    .bind(payload.username.trim())
    .bind(payload.email.trim())
    .bind(&password_hash)
    .bind(&roles)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Failed to create admin user: {err}")))?;

    for dc_id in [&col_dc_id, &wish_dc_id, &album_dc_id] {
        sqlx::query(
            "INSERT INTO koi_display_configuration ( \
                id, owner_id, display_mode, sorting_direction, \
                show_visibility, show_actions, show_number_of_children, \
                show_number_of_items, show_item_quantities, columns, created_at \
            ) VALUES ($1, $2, 'grid', 'ASC', TRUE, TRUE, TRUE, TRUE, FALSE, '[]'::json, $3)",
        )
        .bind(dc_id)
        .bind(&user_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|err| {
            ApiError::internal(format!("Failed to create display configuration: {err}"))
        })?;
    }

    sqlx::query(
        "UPDATE koi_user \
         SET collections_display_configuration_id = $1, \
             wishlists_display_configuration_id = $2, \
             albums_display_configuration_id = $3 \
         WHERE id = $4",
    )
    .bind(&col_dc_id)
    .bind(&wish_dc_id)
    .bind(&album_dc_id)
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Failed to link display configurations: {err}")))?;

    let select_query = format!("SELECT {USER_SELECT_COLUMNS} FROM koi_user WHERE id = $1");
    let user = sqlx::query_as::<_, UserRow>(&select_query)
        .bind(&user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to fetch created user: {err}")))?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    let login = issue_token(&state.jwt, &user, LoginLifetime::Day)?;

    Ok((
        StatusCode::CREATED,
        cookies.issue(&login),
        Json(AuthSessionResponse {
            token: login.token,
            user: user.to_summary(effective_features(&state.pool, &user).await?),
        }),
    ))
}

/// `POST /api/auth/refresh`
/// Issues a fresh JWT for a user authenticated with a token of this server, with the same lifetime.
pub async fn refresh(
    State(state): State<AppState>,
    auth: AuthUser,
    cookies: LoginCookies,
) -> Result<impl IntoResponse, ApiError> {
    // Legacy PHP tokens may be used until they expire, but not exchanged for a longer login
    if auth.claims.pwf.is_none() {
        return Err(ApiError::unauthorized("Invalid JWT Token"));
    }

    let login = issue_token(&state.jwt, &auth.user, LoginLifetime::of(&auth.claims))?;

    Ok((
        StatusCode::OK,
        cookies.issue(&login),
        Json(AuthSessionResponse {
            token: login.token,
            user: auth
                .user
                .to_summary(effective_features(&state.pool, &auth.user).await?),
        }),
    ))
}

/// `POST /api/auth/logout`
/// Clears the login cookie for SPA logout.
pub async fn logout(cookies: LoginCookies) -> impl IntoResponse {
    (StatusCode::NO_CONTENT, cookies.clear())
}

/// `GET /api/auth/status`
/// Public status endpoint so the Yew SPA knows whether to show First Connection, Login, or Dashboard.
pub async fn status(
    State(state): State<AppState>,
    OptionalAuthUser(user): OptionalAuthUser,
) -> Result<impl IntoResponse, ApiError> {
    let user_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM koi_user")
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let authenticated = user.is_some();
    let summary = match user {
        Some(user) => Some(user.to_summary(effective_features(&state.pool, &user).await?)),
        None => None,
    };

    Ok((
        StatusCode::OK,
        Json(AuthStatusResponse {
            has_users: user_count > 0,
            authenticated,
            user: summary,
            oidc: state.oidc.as_ref().map(|provider| provider.login_dto()),
        }),
    ))
}

pub fn validate_first_connection(payload: &FirstConnectionRequest) -> Vec<ConstraintViolation> {
    let mut violations = Vec::new();
    let username = payload.username.trim();
    let email = payload.email.trim();
    let password = payload.password.as_str();

    let username_re = Regex::new(r"^[a-zA-Z0-9_]{2,32}$").expect("valid static username regex");
    if !username_re.is_match(username) {
        violations.push(ConstraintViolation {
            property_path: "username".to_string(),
            message: "Username must be 2 to 32 characters (letters, digits, or underscore)."
                .to_string(),
            code: None,
        });
    }

    if !is_valid_email(email) {
        violations.push(ConstraintViolation {
            property_path: "email".to_string(),
            message: "Please provide a valid email address.".to_string(),
            code: None,
        });
    }

    if let Some(problem) = password_problem(password) {
        violations.push(ConstraintViolation {
            property_path: "password".to_string(),
            message: problem.to_string(),
            code: None,
        });
    }

    violations
}

fn is_valid_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !email.chars().any(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::jwt::password_fingerprint;
    use crate::models::user::test_user;
    use rand::rngs::OsRng;
    use rsa::RsaPrivateKey;

    #[test]
    fn issues_tokens_for_the_current_password_and_refuses_disabled_users() {
        let key = RsaPrivateKey::new(&mut OsRng, 2048).expect("generate rsa key");
        let jwt = JwtManager::from_private_key(&key).expect("jwt manager");
        let mut user = test_user("alice");

        let login = issue_token(&jwt, &user, LoginLifetime::Day).expect("issue token");
        let claims = jwt.verify(&login.token).expect("verify token");
        assert_eq!(claims.pwf, Some(password_fingerprint(&user.password)));

        user.enabled = false;
        let err = issue_token(&jwt, &user, LoginLifetime::Day).expect_err("disabled user");
        assert_eq!(err.status, StatusCode::FORBIDDEN);
    }

    #[test]
    fn validates_first_connection_payloads() {
        let valid = FirstConnectionRequest {
            username: "admin_1".to_string(),
            email: "admin@example.com".to_string(),
            password: "Password123!".to_string(),
        };
        assert!(validate_first_connection(&valid).is_empty());

        let invalid = FirstConnectionRequest {
            username: "a".to_string(),
            email: "not-an-email".to_string(),
            password: "short".to_string(),
        };
        let violations = validate_first_connection(&invalid);
        assert_eq!(violations.len(), 3);
        assert_eq!(violations[0].property_path, "username");
        assert_eq!(violations[1].property_path, "email");
        assert_eq!(violations[2].property_path, "password");
    }
}
