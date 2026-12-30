use std::ops::RangeInclusive;

use axum::extract::{Multipart, State};
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use http::{HeaderMap, StatusCode};
use koillection_shared::{ConstraintViolation, MeDto, MeUpdateRequest, Visibility, DATE_FORMATS};
use regex::Regex;

use crate::api::client_address::ClientAddress;
use crate::api::content_negotiation::MergePatchJson;
use crate::api::error::ApiError;
use crate::auth::cookie::LoginCookies;
use crate::auth::extractor::AuthUser;
use crate::auth::jwt::LoginLifetime;
use crate::auth::login_limit::Account;
use crate::auth::password::{hash_password, password_problem, verify_password};
use crate::models::user::{format_utc_datetime, UserRow};
use crate::routes::auth::issue_token;
use crate::services::configuration::{
    config_bool, load_all_configuration, CONFIG_ENABLE_IMPORT, CONFIG_ENABLE_SCRAPING,
};
use crate::services::currency::is_currency;
use crate::services::github_pages::notify_content_changed;
use crate::services::upload::{save_collection_image, unlink_upload, user_used_disk_space};
use crate::state::AppState;

/// Lengths of the columns of `koi_user`.
const MAX_LOCALE_LENGTH: usize = 5;
const MAX_TIMEZONE_LENGTH: usize = 50;
const MAX_EMAIL_LENGTH: usize = 255;

const USER_SELECT_COLUMNS: &str = "id, username, email, password, avatar, enabled, roles, \
    currency, locale, timezone, date_format, first_day_of_week, disk_space_allowed, visibility, \
    last_date_of_activity, theme, wishlists_feature_enabled, tags_feature_enabled, \
    signs_feature_enabled, albums_feature_enabled, loans_feature_enabled, \
    templates_feature_enabled, history_feature_enabled, statistics_feature_enabled, \
    scraping_feature_enabled, import_feature_enabled, search_in_data_by_default_enabled, \
    display_items_name_in_grid_view, search_results_display_mode, created_at, updated_at";

async fn build_me_dto(state: &AppState, user: &UserRow) -> Result<MeDto, ApiError> {
    let config_map = load_all_configuration(&state.pool).await?;
    let instance_scraping_enabled = config_bool(&config_map, CONFIG_ENABLE_SCRAPING, true);
    let instance_import_enabled = config_bool(&config_map, CONFIG_ENABLE_IMPORT, true);
    let used_disk_space = user_used_disk_space(&state.config.uploads_dir, user.id.trim());

    Ok(MeDto {
        id: user.id.trim().to_string(),
        username: user.username.clone(),
        email: user.email.clone(),
        avatar: user.avatar.clone(),
        enabled: user.enabled,
        roles: user.effective_roles(),
        currency: user.currency.clone(),
        locale: user.locale.clone(),
        timezone: user.timezone.clone(),
        date_format: user.date_format.clone(),
        first_day_of_week: user.first_day_of_week,
        disk_space_allowed: user.disk_space_allowed,
        used_disk_space,
        visibility: user.visibility.clone(),
        theme: user.theme.clone(),
        last_date_of_activity: user
            .last_date_of_activity
            .map(|d| format!("{}T00:00:00+00:00", d.format("%Y-%m-%d"))),
        wishlists_feature_enabled: user.wishlists_feature_enabled,
        tags_feature_enabled: user.tags_feature_enabled,
        signs_feature_enabled: user.signs_feature_enabled,
        albums_feature_enabled: user.albums_feature_enabled,
        loans_feature_enabled: user.loans_feature_enabled,
        templates_feature_enabled: user.templates_feature_enabled,
        history_feature_enabled: user.history_feature_enabled,
        statistics_feature_enabled: user.statistics_feature_enabled,
        scraping_feature_enabled: user.scraping_feature_enabled,
        import_feature_enabled: user.import_feature_enabled,
        instance_scraping_enabled,
        instance_import_enabled,
        search_in_data_by_default_enabled: user.search_in_data_by_default_enabled,
        display_items_name_in_grid_view: user.display_items_name_in_grid_view,
        search_results_display_mode: user.search_results_display_mode.clone(),
        created_at: format_utc_datetime(user.created_at),
        updated_at: user.updated_at.map(format_utc_datetime),
    })
}

/// `GET /api/me`
pub async fn get_me(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<impl IntoResponse, ApiError> {
    let dto = build_me_dto(&state, &auth.user).await?;
    Ok((StatusCode::OK, Json(dto)))
}

/// Checks the password that a signed-in user entered to confirm a change, `None` if it is right.
/// Wrong ones count for the limit of failed logins. `missing` is the message without a password.
pub(super) async fn wrong_current_password(
    state: &AppState,
    client: &ClientAddress,
    user: &UserRow,
    current_password: &str,
    missing: &str,
) -> Result<Option<ConstraintViolation>, ApiError> {
    if current_password.is_empty() {
        return Ok(Some(violation("currentPassword", missing)));
    }
    let attempt = state
        .login_limiter
        .start(client, Account::SignedIn(&user.id))
        .await?;
    if verify_password(current_password, &user.password).await {
        attempt.succeeded();
        return Ok(None);
    }
    Ok(Some(violation(
        "currentPassword",
        "The current password is incorrect.",
    )))
}

/// `PATCH /api/me` and `PUT /api/me`
/// Changing the password or email needs `currentPassword`. A new password ends all other logins.
pub async fn update_me(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientAddress,
    cookies: LoginCookies,
    MergePatchJson(payload): MergePatchJson<MeUpdateRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let mut violations = Vec::new();
    let user_id = auth.user.id.trim().to_string();

    let username = match payload.username.as_deref().map(str::trim) {
        Some(u) => {
            let re = Regex::new(r"^[a-zA-Z0-9_]{2,32}$").expect("valid static username regex");
            if !re.is_match(u) {
                violations.push(violation(
                    "username",
                    "Username must be 2 to 32 characters (letters, digits, or underscore).",
                ));
            }
            u.to_string()
        }
        None => auth.user.username.clone(),
    };

    // `None` when the email does not change
    let new_email = match payload.email.as_deref().map(str::trim) {
        Some(e) => {
            if !is_valid_email(e) {
                violations.push(violation("email", "Please provide a valid email address."));
            }
            Some(e).filter(|e| *e != auth.user.email)
        }
        None => None,
    };

    let new_password = payload.password.as_deref().filter(|pw| !pw.is_empty());
    if let Some(problem) = new_password.and_then(password_problem) {
        violations.push(violation("password", problem));
    }

    // A session left open must not be enough to take over the account
    let changes_credentials = new_email.is_some() || new_password.is_some();
    if changes_credentials {
        let current_password = payload.current_password.as_deref().unwrap_or_default();
        let missing = "Enter your current password to change your password or email.";
        violations.extend(
            wrong_current_password(&state, &client, &auth.user, current_password, missing).await?,
        );
    }

    let visibility = match payload.visibility.as_deref() {
        Some(v) => {
            if !Visibility::ALL.contains(&v) {
                violations.push(violation("visibility", "Invalid visibility value."));
            }
            v.to_string()
        }
        None => auth.user.visibility.clone(),
    };

    let theme = match payload.theme.as_deref() {
        Some(t) => {
            if !matches!(t, "light" | "dark" | "browser") {
                violations.push(violation("theme", "Invalid theme value."));
            }
            t.to_string()
        }
        None => auth.user.theme.clone(),
    };

    let first_day_of_week = match payload.first_day_of_week {
        Some(d) => {
            if !(0..=6).contains(&d) {
                violations.push(violation(
                    "firstDayOfWeek",
                    "First day of week must be between 0 and 6.",
                ));
            }
            d
        }
        None => auth.user.first_day_of_week,
    };

    let search_results_display_mode = match payload.search_results_display_mode.as_deref() {
        Some(m) => {
            if !matches!(m, "grid" | "list") {
                violations.push(violation(
                    "searchResultsDisplayMode",
                    "Invalid display mode.",
                ));
            }
            m.to_string()
        }
        None => auth.user.search_results_display_mode.clone(),
    };

    let date_format = setting(
        payload.date_format.as_deref(),
        &auth.user.date_format,
        |format| DATE_FORMATS.contains(&format),
        || violations.push(violation("dateFormat", "Invalid date format.")),
    );
    let mut currency = setting(
        payload.currency.as_deref(),
        &auth.user.currency,
        is_currency,
        || {
            violations.push(violation("currency", "This value is not a valid currency."));
        },
    );
    if currency != auth.user.currency {
        currency.make_ascii_uppercase();
    }
    let locale = setting(
        payload.locale.as_deref(),
        &auth.user.locale,
        is_locale,
        || violations.push(violation("locale", "This value is not a valid language.")),
    );
    let timezone = setting(
        payload.timezone.as_deref(),
        &auth.user.timezone,
        // Unknown names count as UTC
        |name| name.chars().count() <= MAX_TIMEZONE_LENGTH && !name.contains(char::is_control),
        || {
            violations.push(violation("timezone", "This value is not a valid timezone."));
        },
    );

    if !violations.is_empty() {
        let detail = violations
            .iter()
            .map(|v| format!("{}: {}", v.property_path, v.message))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(ApiError::unprocessable(detail, violations));
    }

    // Check username / email uniqueness when changed
    if username != auth.user.username {
        let taken: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM koi_user WHERE username = $1 AND id <> $2")
                .bind(&username)
                .bind(&user_id)
                .fetch_one(&state.pool)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
        if taken > 0 {
            return Err(ApiError::unprocessable(
                "Username is already taken.",
                vec![violation("username", "This username is already taken.")],
            ));
        }
    }

    if let Some(email) = new_email {
        let taken: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM koi_user WHERE email = $1 AND id <> $2")
                .bind(email)
                .bind(&user_id)
                .fetch_one(&state.pool)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
        if taken > 0 {
            return Err(ApiError::unprocessable(
                "Email is already taken.",
                vec![violation("email", "This email is already taken.")],
            ));
        }
    }

    let new_password_hash = match new_password {
        Some(pw) => Some(
            hash_password(pw)
                .await
                .map_err(|err| ApiError::internal(format!("Password hashing error: {err}")))?,
        ),
        None => None,
    };
    let now = Utc::now().naive_utc();

    // The password and email are written only when they change, so that a request running at the
    // same time cannot restore the old ones. When they do change, the password that was checked
    // above must still be the stored one.
    let update_query = format!(
        "UPDATE koi_user SET \
            username = $1, email = COALESCE($2, email), password = COALESCE($3, password), \
            visibility = $4, currency = $5, \
            locale = $6, timezone = $7, date_format = $8, first_day_of_week = $9, theme = $10, \
            wishlists_feature_enabled = $11, tags_feature_enabled = $12, \
            signs_feature_enabled = $13, albums_feature_enabled = $14, \
            loans_feature_enabled = $15, templates_feature_enabled = $16, \
            history_feature_enabled = $17, statistics_feature_enabled = $18, \
            scraping_feature_enabled = $19, import_feature_enabled = $20, \
            search_in_data_by_default_enabled = $21, display_items_name_in_grid_view = $22, \
            search_results_display_mode = $23, updated_at = $24 \
         WHERE id = $25 AND ($26::text IS NULL OR password = $26) \
         RETURNING {USER_SELECT_COLUMNS}"
    );
    let updated = sqlx::query_as::<_, UserRow>(&update_query)
        .bind(&username)
        .bind(new_email)
        .bind(&new_password_hash)
        .bind(&visibility)
        .bind(&currency)
        .bind(&locale)
        .bind(&timezone)
        .bind(&date_format)
        .bind(first_day_of_week)
        .bind(&theme)
        .bind(
            payload
                .wishlists_feature_enabled
                .unwrap_or(auth.user.wishlists_feature_enabled),
        )
        .bind(
            payload
                .tags_feature_enabled
                .unwrap_or(auth.user.tags_feature_enabled),
        )
        .bind(
            payload
                .signs_feature_enabled
                .unwrap_or(auth.user.signs_feature_enabled),
        )
        .bind(
            payload
                .albums_feature_enabled
                .unwrap_or(auth.user.albums_feature_enabled),
        )
        .bind(
            payload
                .loans_feature_enabled
                .unwrap_or(auth.user.loans_feature_enabled),
        )
        .bind(
            payload
                .templates_feature_enabled
                .unwrap_or(auth.user.templates_feature_enabled),
        )
        .bind(
            payload
                .history_feature_enabled
                .unwrap_or(auth.user.history_feature_enabled),
        )
        .bind(
            payload
                .statistics_feature_enabled
                .unwrap_or(auth.user.statistics_feature_enabled),
        )
        .bind(
            payload
                .scraping_feature_enabled
                .unwrap_or(auth.user.scraping_feature_enabled),
        )
        .bind(
            payload
                .import_feature_enabled
                .unwrap_or(auth.user.import_feature_enabled),
        )
        .bind(
            payload
                .search_in_data_by_default_enabled
                .unwrap_or(auth.user.search_in_data_by_default_enabled),
        )
        .bind(
            payload
                .display_items_name_in_grid_view
                .unwrap_or(auth.user.display_items_name_in_grid_view),
        )
        .bind(&search_results_display_mode)
        .bind(now)
        .bind(&user_id)
        .bind(changes_credentials.then_some(&auth.user.password))
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::unauthorized("Invalid JWT Token"))?;

    // An export leaves out what is switched off, so the published site may have to change
    let exported = |user: &UserRow| {
        let features = user.features();
        (features.tags, features.wishlists, features.albums)
    };
    if exported(&updated) != exported(&auth.user) {
        notify_content_changed(&state.pool, &state.github_pages_tx, &user_id).await;
    }

    // The new password ended every login of this user; keep the one that made the change
    let mut headers = HeaderMap::new();
    if new_password_hash.is_some() {
        let login = issue_token(&state.jwt, &updated, LoginLifetime::of(&auth.claims))?;
        headers = cookies.issue(&login);
    }

    let dto = build_me_dto(&state, &updated).await?;
    Ok((StatusCode::OK, headers, Json(dto)))
}

/// `POST /api/me/avatar`
pub async fn upload_avatar(
    State(state): State<AppState>,
    auth: AuthUser,
    mut multipart: Multipart,
) -> Result<impl IntoResponse, ApiError> {
    let mut file_bytes: Option<Vec<u8>> = None;
    let mut filename: Option<String> = None;
    let mut content_type: Option<String> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|err| ApiError::bad_request(format!("Invalid multipart payload: {err}")))?
    {
        if matches!(field.name(), Some("file" | "avatar")) {
            filename = field.file_name().map(ToString::to_string);
            content_type = field.content_type().map(ToString::to_string);
            let data = field
                .bytes()
                .await
                .map_err(|err| ApiError::bad_request(format!("Failed to read file: {err}")))?;
            file_bytes = Some(data.to_vec());
            break;
        }
    }

    let bytes = file_bytes.ok_or_else(|| ApiError::bad_request("Missing 'file' upload field."))?;
    let user_id = auth.user.id.trim().to_string();

    let new_path = save_collection_image(
        &state.config.uploads_dir,
        &user_id,
        auth.user.disk_space_allowed,
        &bytes,
        filename.as_deref(),
        content_type.as_deref(),
    )?;

    unlink_upload(&state.config.uploads_dir, auth.user.avatar.as_deref());

    let now = Utc::now().naive_utc();
    sqlx::query("UPDATE koi_user SET avatar = $1, updated_at = $2 WHERE id = $3")
        .bind(&new_path)
        .bind(now)
        .bind(&user_id)
        .execute(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let query = format!("SELECT {USER_SELECT_COLUMNS} FROM koi_user WHERE id = $1");
    let updated = sqlx::query_as::<_, UserRow>(&query)
        .bind(&user_id)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dto = build_me_dto(&state, &updated).await?;
    Ok((StatusCode::OK, Json(dto)))
}

/// `DELETE /api/me/avatar`
pub async fn delete_avatar(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<impl IntoResponse, ApiError> {
    let user_id = auth.user.id.trim().to_string();
    unlink_upload(&state.config.uploads_dir, auth.user.avatar.as_deref());

    let now = Utc::now().naive_utc();
    sqlx::query("UPDATE koi_user SET avatar = NULL, updated_at = $1 WHERE id = $2")
        .bind(now)
        .bind(&user_id)
        .execute(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let query = format!("SELECT {USER_SELECT_COLUMNS} FROM koi_user WHERE id = $1");
    let updated = sqlx::query_as::<_, UserRow>(&query)
        .bind(&user_id)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dto = build_me_dto(&state, &updated).await?;
    Ok((StatusCode::OK, Json(dto)))
}

fn violation(property_path: &str, message: &str) -> ConstraintViolation {
    ConstraintViolation {
        property_path: property_path.to_string(),
        message: message.to_string(),
        code: None,
    }
}

/// The value of a setting after an update. A blank one keeps the saved value. The saved value may be
/// older than the check, and clients may send it back.
fn setting(
    sent: Option<&str>,
    saved: &str,
    is_valid: impl Fn(&str) -> bool,
    refuse: impl FnOnce(),
) -> String {
    let value = sent.map(str::trim).filter(|value| !value.is_empty());
    let Some(value) = value.filter(|value| *value != saved) else {
        return saved.to_string();
    };
    if !is_valid(value) {
        refuse();
    }
    value.to_string()
}

/// Whether `code` looks like a language with an optional country, such as `pl`, `pt-BR` or `pt_BR`,
/// and fits into its column. Any language is fine, because it also decides how numbers are written.
fn is_locale(code: &str) -> bool {
    let is_letters = |text: &str, lengths: RangeInclusive<usize>| {
        lengths.contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphabetic())
    };
    let (language, country) = match code.split_once(['-', '_']) {
        Some((language, country)) => (language, Some(country)),
        None => (code, None),
    };
    code.len() <= MAX_LOCALE_LENGTH
        && is_letters(language, 2..=3)
        && country.is_none_or(|country| is_letters(country, 2..=2))
}

fn is_valid_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !email.contains(|c: char| c.is_whitespace() || c.is_control())
        && email.chars().count() <= MAX_EMAIL_LENGTH
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locales_are_a_language_and_maybe_a_country() {
        for code in ["en", "fil", "pt", "pt_BR", "pt-BR", "zh-CN", "en-us"] {
            assert!(is_locale(code), "{code}");
        }
        for code in [
            "", "e", "!?", "en-", "en-U", "fil-PH", "zh-Hans", "english", "żó",
        ] {
            assert!(!is_locale(code), "{code}");
        }
    }

    #[test]
    fn emails_fit_into_their_column() {
        let email = |length: usize| format!("{}@example.com", "a".repeat(length - 12));
        assert!(is_valid_email(&email(255)));
        assert!(!is_valid_email(&email(256)));
        assert!(!is_valid_email("a\0b@example.com"));
        assert!(!is_valid_email("alice@example"));
    }
}
