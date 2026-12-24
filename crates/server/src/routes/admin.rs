use std::fs;

use axum::extract::{Multipart, Path, State};
use axum::response::IntoResponse;
use axum::Json;
use chrono::{NaiveDateTime, Utc};
use http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use http::StatusCode;
use koillection_shared::{
    AdminConfigurationUpdateRequest, AdminDashboardDto, AdminErrorDto, AdminRefreshCachesResultDto,
    AdminUserCreateRequest, AdminUserDto, AdminUserUpdateRequest, ConstraintViolation,
};
use regex::Regex;
use serde_json::Value;
use uuid::Uuid;

use crate::api::content_negotiation::MergePatchJson;
use crate::api::error::ApiError;
use crate::auth::extractor::AdminUser;
use crate::auth::password::{hash_password, password_problem};
use crate::models::user::{format_utc_datetime, UserRow};
use crate::services::cached_values::{
    recompute_user_albums_cached_values, recompute_user_collections_cached_values,
    recompute_user_wishlists_cached_values,
};
use crate::services::configuration::{
    build_admin_config, load_all_configuration, remove_app_logo_files, save_app_logo_files,
    upsert_configuration, ALLOWED_THUMBNAIL_FORMATS, CONFIG_APP_LOGO, CONFIG_APP_NAME,
    CONFIG_CUSTOM_DARK_THEME_CSS, CONFIG_CUSTOM_LIGHT_THEME_CSS, CONFIG_ENABLE_IMPORT,
    CONFIG_ENABLE_METRICS, CONFIG_ENABLE_SCRAPING, CONFIG_GIT_EXPORT_SERVERS,
    CONFIG_THUMBNAILS_FORMAT,
};
use crate::services::export::build_all_images_zip;
use crate::services::github_pages::git_server_rules::GitServerRules;
use crate::services::latest_release::is_newer_version;
use crate::services::upload::user_used_disk_space;
use crate::state::AppState;

const USER_SELECT_COLUMNS: &str = "id, username, email, password, avatar, enabled, roles, \
    currency, locale, timezone, date_format, first_day_of_week, disk_space_allowed, visibility, \
    last_date_of_activity, theme, wishlists_feature_enabled, tags_feature_enabled, \
    signs_feature_enabled, albums_feature_enabled, loans_feature_enabled, \
    templates_feature_enabled, history_feature_enabled, statistics_feature_enabled, \
    scraping_feature_enabled, import_feature_enabled, search_in_data_by_default_enabled, \
    display_items_name_in_grid_view, search_results_display_mode, created_at, updated_at";

const DEFAULT_DISK_SPACE_ALLOWED: i64 = 536_870_912; // 512 MiB

/// Guard forbidding deletion of any user with `ROLE_ADMIN`.
pub fn can_delete_user(roles: &[String]) -> bool {
    !roles.iter().any(|r| r == "ROLE_ADMIN")
}

fn user_row_to_admin_dto(state: &AppState, user: &UserRow) -> AdminUserDto {
    let id = user.id.trim().to_string();
    let roles = user.effective_roles();
    let is_admin = roles.iter().any(|r| r == "ROLE_ADMIN");
    let used_disk_space = user_used_disk_space(&state.config.uploads_dir, &id);

    AdminUserDto {
        id,
        username: user.username.clone(),
        email: user.email.clone(),
        avatar: user.avatar.clone(),
        enabled: user.enabled,
        roles,
        is_admin,
        disk_space_allowed: user.disk_space_allowed,
        used_disk_space,
        visibility: user.visibility.clone(),
        theme: user.theme.clone(),
        locale: user.locale.clone(),
        currency: user.currency.clone(),
        timezone: user.timezone.clone(),
        last_date_of_activity: user
            .last_date_of_activity
            .map(|d| format!("{}T00:00:00+00:00", d.format("%Y-%m-%d"))),
        created_at: format_utc_datetime(user.created_at),
        updated_at: user.updated_at.map(format_utc_datetime),
    }
}

/// `GET /api/admin/dashboard`
pub async fn get_dashboard(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> Result<impl IntoResponse, ApiError> {
    let users_count = count_table(&state, "koi_user").await?;
    let collections_count = count_table(&state, "koi_collection").await?;
    let items_count = count_table(&state, "koi_item").await?;
    let data_count = count_table(&state, "koi_datum").await?;
    let tags_count = count_table(&state, "koi_tag").await?;
    let tag_categories_count = count_table(&state, "koi_tag_category").await?;
    let wishlists_count = count_table(&state, "koi_wishlist").await?;
    let wishes_count = count_table(&state, "koi_wish").await?;
    let albums_count = count_table(&state, "koi_album").await?;
    let photos_count = count_table(&state, "koi_photo").await?;
    let templates_count = count_table(&state, "koi_template").await?;
    let scrapers_count = count_table(&state, "koi_scraper").await?;
    let errors_count = count_table(&state, "koi_error").await?;

    let user_rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT id, disk_space_allowed FROM koi_user")
            .fetch_all(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut used_disk_space_bytes = 0u64;
    let mut available_disk_space_bytes = 0i64;
    for (uid, quota) in &user_rows {
        used_disk_space_bytes = used_disk_space_bytes
            .saturating_add(user_used_disk_space(&state.config.uploads_dir, uid.trim()));
        available_disk_space_bytes = available_disk_space_bytes.saturating_add(*quota);
    }

    let current_version = state.release_checker.current_version().to_string();
    let latest_version = state.release_checker.latest_version().await;
    let update_available = latest_version
        .as_deref()
        .is_some_and(|latest| is_newer_version(&current_version, latest));

    let dto = AdminDashboardDto {
        users_count,
        collections_count,
        items_count,
        data_count,
        tags_count,
        tag_categories_count,
        wishlists_count,
        wishes_count,
        albums_count,
        photos_count,
        templates_count,
        scrapers_count,
        errors_count,
        used_disk_space_bytes,
        available_disk_space_bytes,
        current_version,
        latest_version,
        update_available,
    };

    Ok((StatusCode::OK, Json(dto)))
}

async fn count_table(state: &AppState, table: &str) -> Result<i64, ApiError> {
    sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {table}"))
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))
}

/// `GET /api/admin/users`
pub async fn list_users(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> Result<impl IntoResponse, ApiError> {
    let query = format!("SELECT {USER_SELECT_COLUMNS} FROM koi_user ORDER BY username ASC, id ASC");
    let rows = sqlx::query_as::<_, UserRow>(&query)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let users: Vec<AdminUserDto> = rows
        .iter()
        .map(|u| user_row_to_admin_dto(&state, u))
        .collect();
    Ok((StatusCode::OK, Json(users)))
}

/// `GET /api/admin/users/{id}`
pub async fn get_user(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let query = format!("SELECT {USER_SELECT_COLUMNS} FROM koi_user WHERE id = $1");
    let row = sqlx::query_as::<_, UserRow>(&query)
        .bind(id.trim())
        .fetch_optional(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("User not found"))?;

    Ok((StatusCode::OK, Json(user_row_to_admin_dto(&state, &row))))
}

/// `POST /api/admin/users`
pub async fn create_user(
    State(state): State<AppState>,
    _admin: AdminUser,
    MergePatchJson(payload): MergePatchJson<AdminUserCreateRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let username = payload.username.trim();
    let email = payload.email.trim();
    let password = payload.password.as_str();

    let mut violations = Vec::new();
    let username_re = Regex::new(r"^[a-zA-Z0-9_]{2,32}$").expect("valid static username regex");
    if !username_re.is_match(username) {
        violations.push(violation(
            "username",
            "Username must be 2 to 32 characters (letters, digits, or underscore).",
        ));
    }
    if !is_valid_email(email) {
        violations.push(violation("email", "Please provide a valid email address."));
    }
    if let Some(problem) = password_problem(password) {
        violations.push(violation("password", problem));
    }
    if let Some(quota) = payload.disk_space_allowed {
        if quota < 0 {
            violations.push(violation(
                "diskSpaceAllowed",
                "Disk space allowed must be non-negative.",
            ));
        }
    }
    if !violations.is_empty() {
        return Err(violations_error(violations));
    }

    let dup_username: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM koi_user WHERE username = $1")
        .bind(username)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    if dup_username > 0 {
        return Err(violations_error(vec![violation(
            "username",
            "This username is already taken.",
        )]));
    }

    let dup_email: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM koi_user WHERE email = $1")
        .bind(email)
        .fetch_one(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    if dup_email > 0 {
        return Err(violations_error(vec![violation(
            "email",
            "This email is already taken.",
        )]));
    }

    let password_hash = hash_password(password)
        .await
        .map_err(|err| ApiError::internal(format!("Password hashing error: {err}")))?;

    let mut roles = payload.roles.unwrap_or_default();
    if !roles.iter().any(|r| r == "ROLE_USER") {
        roles.push("ROLE_USER".to_string());
    }
    let roles_json = serde_json::json!(roles);
    let enabled = payload.enabled.unwrap_or(true);
    let disk_space_allowed = payload
        .disk_space_allowed
        .unwrap_or(DEFAULT_DISK_SPACE_ALLOWED);

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let user_id = Uuid::now_v7().to_string();
    let col_dc_id = Uuid::now_v7().to_string();
    let wish_dc_id = Uuid::now_v7().to_string();
    let album_dc_id = Uuid::now_v7().to_string();
    let now = Utc::now().naive_utc();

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
            $1, $2, $3, $4, $5, $6, 'EUR', 'en', 'UTC', \
            'Y-m-d', 1, $7, 'private', 'browser', \
            TRUE, TRUE, TRUE, TRUE, TRUE, TRUE, TRUE, TRUE, TRUE, TRUE, FALSE, \
            FALSE, 'grid', $8 \
        )",
    )
    .bind(&user_id)
    .bind(username)
    .bind(email)
    .bind(&password_hash)
    .bind(enabled)
    .bind(&roles_json)
    .bind(disk_space_allowed)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Failed to create user: {err}")))?;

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
    let created = sqlx::query_as::<_, UserRow>(&select_query)
        .bind(&user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to fetch created user: {err}")))?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    Ok((
        StatusCode::CREATED,
        Json(user_row_to_admin_dto(&state, &created)),
    ))
}

/// `PUT /api/admin/users/{id}` and `PATCH /api/admin/users/{id}`
/// Refuses to disable the acting admin or to remove their admin role, so there is always an enabled
/// admin left to undo a change.
pub async fn update_user(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
    MergePatchJson(payload): MergePatchJson<AdminUserUpdateRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let target_id = id.trim().to_string();

    // Hashing takes a while, so it happens before other requests have to wait for the lock
    let new_password = payload.password.as_deref().filter(|pw| !pw.is_empty());
    let password_problem = new_password.and_then(password_problem);
    let new_password_hash = match new_password {
        Some(pw) if password_problem.is_none() => Some(
            hash_password(pw)
                .await
                .map_err(|err| ApiError::internal(format!("Password hashing error: {err}")))?,
        ),
        _ => None,
    };

    // Lock the target together with all admins, so that requests changing who is an enabled admin
    // run one after the other. The fixed order keeps them from deadlocking.
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;
    let locked = sqlx::query_as::<_, UserRow>(&format!(
        "SELECT {USER_SELECT_COLUMNS} FROM koi_user \
         WHERE id = $1 OR roles::text LIKE '%\"ROLE_ADMIN\"%' ORDER BY id FOR UPDATE"
    ))
    .bind(&target_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    // The acting admin may have been disabled or demoted while this request waited for the lock
    if !locked
        .iter()
        .any(|u| u.id == admin.user.id && u.enabled && u.is_admin())
    {
        return Err(ApiError::forbidden("Admin access required."));
    }
    let existing = locked
        .iter()
        .find(|u| u.id.trim() == target_id)
        .ok_or_else(|| ApiError::not_found("User not found"))?;

    let mut violations = Vec::new();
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
        None => existing.username.clone(),
    };

    let email = match payload.email.as_deref().map(str::trim) {
        Some(e) => {
            if !is_valid_email(e) {
                violations.push(violation("email", "Please provide a valid email address."));
            }
            e.to_string()
        }
        None => existing.email.clone(),
    };

    if let Some(problem) = password_problem {
        violations.push(violation("password", problem));
    }

    let disk_space_allowed = match payload.disk_space_allowed {
        Some(q) => {
            if q < 0 {
                violations.push(violation(
                    "diskSpaceAllowed",
                    "Disk space allowed must be non-negative.",
                ));
            }
            q
        }
        None => existing.disk_space_allowed,
    };

    let enabled = payload.enabled.unwrap_or(existing.enabled);
    let roles = match payload.roles {
        Some(mut r) => {
            if !r.iter().any(|x| x == "ROLE_USER") {
                r.push("ROLE_USER".to_string());
            }
            r
        }
        None => existing.effective_roles(),
    };
    // This also protects the last enabled admin: whoever disables or demotes another admin is, as
    // checked under the lock above, an enabled admin who remains.
    if existing.id == admin.user.id {
        if !enabled {
            violations.push(violation("enabled", "You cannot disable your own account."));
        }
        if !roles.iter().any(|r| r == "ROLE_ADMIN") {
            violations.push(violation(
                "roles",
                "You cannot remove your own administrator role.",
            ));
        }
    }

    if !violations.is_empty() {
        return Err(violations_error(violations));
    }

    if username != existing.username {
        let taken: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM koi_user WHERE username = $1 AND id <> $2")
                .bind(&username)
                .bind(&target_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
        if taken > 0 {
            return Err(violations_error(vec![violation(
                "username",
                "This username is already taken.",
            )]));
        }
    }

    if email != existing.email {
        let taken: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM koi_user WHERE email = $1 AND id <> $2")
                .bind(&email)
                .bind(&target_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
        if taken > 0 {
            return Err(violations_error(vec![violation(
                "email",
                "This email is already taken.",
            )]));
        }
    }

    let roles_json = serde_json::json!(roles);
    let now = Utc::now().naive_utc();

    // The password is written only when it changes, so that an edit of other fields cannot restore
    // an old one
    let updated = sqlx::query_as::<_, UserRow>(&format!(
        "UPDATE koi_user SET \
            username = $1, email = $2, password = COALESCE($3, password), \
            disk_space_allowed = $4, enabled = $5, roles = $6, updated_at = $7 \
         WHERE id = $8 \
         RETURNING {USER_SELECT_COLUMNS}"
    ))
    .bind(&username)
    .bind(&email)
    .bind(&new_password_hash)
    .bind(disk_space_allowed)
    .bind(enabled)
    .bind(&roles_json)
    .bind(now)
    .bind(&target_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    Ok((
        StatusCode::OK,
        Json(user_row_to_admin_dto(&state, &updated)),
    ))
}

/// `DELETE /api/admin/users/{id}`
/// Forbids deleting any user with `ROLE_ADMIN`.
/// Nulls the 3 root `DisplayConfiguration` FKs on `koi_user` before deleting (matching `UserListener::preRemove`)
/// and removes `uploads/{user_id}/` from disk.
pub async fn delete_user(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let target_id = id.trim().to_string();
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    // The lock keeps the user from becoming an admin during the delete. It is the only user row
    // locked here, so this cannot deadlock with `update_user`, which locks several.
    let select_query =
        format!("SELECT {USER_SELECT_COLUMNS} FROM koi_user WHERE id = $1 FOR UPDATE");
    let target = sqlx::query_as::<_, UserRow>(&select_query)
        .bind(&target_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
        .ok_or_else(|| ApiError::not_found("User not found"))?;

    if !can_delete_user(&target.roles.0) {
        return Err(ApiError::forbidden("Admin users cannot be deleted."));
    }

    // 1. Break circular FK with koi_display_configuration (UserListener::preRemove)
    sqlx::query(
        "UPDATE koi_user SET \
            collections_display_configuration_id = NULL, \
            wishlists_display_configuration_id = NULL, \
            albums_display_configuration_id = NULL \
         WHERE id = $1",
    )
    .bind(&target_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    // 2. Delete dependent rows owned by this user in FK-safe order
    sqlx::query(
        "DELETE FROM koi_search_filter WHERE block_id IN \
         (SELECT id FROM koi_search_block WHERE search_id IN \
          (SELECT id FROM koi_search WHERE owner_id = $1))",
    )
    .bind(&target_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query(
        "DELETE FROM koi_search_block WHERE search_id IN \
         (SELECT id FROM koi_search WHERE owner_id = $1)",
    )
    .bind(&target_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    for stmt in [
        "DELETE FROM koi_search WHERE owner_id = $1",
        "DELETE FROM koi_import WHERE owner_id = $1",
        "DELETE FROM koi_path WHERE owner_id = $1",
        "DELETE FROM koi_scraper WHERE owner_id = $1",
        "DELETE FROM koi_log WHERE owner_id = $1",
        "DELETE FROM koi_inventory WHERE owner_id = $1",
        "DELETE FROM koi_loan WHERE owner_id = $1",
        "DELETE FROM koi_photo WHERE owner_id = $1",
        "UPDATE koi_album SET parent_id = NULL WHERE owner_id = $1",
        "DELETE FROM koi_album WHERE owner_id = $1",
        "DELETE FROM koi_wish WHERE owner_id = $1",
        "UPDATE koi_wishlist SET parent_id = NULL WHERE owner_id = $1",
        "DELETE FROM koi_wishlist WHERE owner_id = $1",
        "DELETE FROM koi_datum WHERE owner_id = $1",
        "DELETE FROM koi_item_tag WHERE item_id IN (SELECT id FROM koi_item WHERE owner_id = $1)",
        "DELETE FROM koi_item_related_item WHERE item_id IN (SELECT id FROM koi_item WHERE owner_id = $1) OR related_item_id IN (SELECT id FROM koi_item WHERE owner_id = $1)",
        "DELETE FROM koi_item WHERE owner_id = $1",
        "UPDATE koi_collection SET parent_id = NULL, items_default_template_id = NULL WHERE owner_id = $1",
        "DELETE FROM koi_collection WHERE owner_id = $1",
        "DELETE FROM koi_tag WHERE owner_id = $1",
        "DELETE FROM koi_tag_category WHERE owner_id = $1",
        "DELETE FROM koi_field WHERE owner_id = $1",
        "DELETE FROM koi_template WHERE owner_id = $1",
        "DELETE FROM koi_choice_list WHERE owner_id = $1",
        "DELETE FROM koi_display_configuration WHERE owner_id = $1",
        "DELETE FROM koi_user WHERE id = $1",
    ] {
        sqlx::query(stmt)
            .bind(&target_id)
            .execute(&mut *tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error during user delete: {err}")))?;
    }

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    // 3. Remove user's uploads directory from disk
    let user_uploads_dir = state.config.uploads_dir.join(&target_id);
    if user_uploads_dir.exists() {
        let _ = fs::remove_dir_all(&user_uploads_dir);
    }

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/admin/configuration`
pub async fn get_configuration(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> Result<impl IntoResponse, ApiError> {
    let map = load_all_configuration(&state.pool).await?;
    Ok((StatusCode::OK, Json(build_admin_config(&map))))
}

/// `PUT /api/admin/configuration`
pub async fn update_configuration(
    State(state): State<AppState>,
    _admin: AdminUser,
    MergePatchJson(payload): MergePatchJson<AdminConfigurationUpdateRequest>,
) -> Result<impl IntoResponse, ApiError> {
    if let Some(ref fmt) = payload.thumbnails_format {
        let trimmed = fmt.trim();
        if !trimmed.is_empty() && !ALLOWED_THUMBNAIL_FORMATS.contains(&trimmed) {
            return Err(violations_error(vec![violation(
                "thumbnailsFormat",
                "Invalid thumbnails format.",
            )]));
        }
    }

    let git_export_servers = match &payload.git_export_servers {
        Some(servers) => {
            let rules = GitServerRules::from_dto(servers).map_err(|errors| {
                violations_error(
                    errors
                        .iter()
                        .map(|error| violation(error.field, &error.message))
                        .collect(),
                )
            })?;
            Some(rules.to_stored())
        }
        None => None,
    };

    if let Some(ref app_name) = payload.app_name {
        let trimmed = app_name.trim();
        upsert_configuration(
            &state.pool,
            CONFIG_APP_NAME,
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            },
        )
        .await?;
    }

    if let Some(ref thumb_fmt) = payload.thumbnails_format {
        let trimmed = thumb_fmt.trim();
        upsert_configuration(
            &state.pool,
            CONFIG_THUMBNAILS_FORMAT,
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            },
        )
        .await?;
    }

    if let Some(ref light_css) = payload.custom_light_theme_css {
        let trimmed = light_css.trim();
        upsert_configuration(
            &state.pool,
            CONFIG_CUSTOM_LIGHT_THEME_CSS,
            if trimmed.is_empty() {
                None
            } else {
                Some(light_css.as_str())
            },
        )
        .await?;
    }

    if let Some(ref dark_css) = payload.custom_dark_theme_css {
        let trimmed = dark_css.trim();
        upsert_configuration(
            &state.pool,
            CONFIG_CUSTOM_DARK_THEME_CSS,
            if trimmed.is_empty() {
                None
            } else {
                Some(dark_css.as_str())
            },
        )
        .await?;
    }

    if let Some(enable_metrics) = payload.enable_metrics {
        upsert_configuration(
            &state.pool,
            CONFIG_ENABLE_METRICS,
            Some(if enable_metrics { "1" } else { "0" }),
        )
        .await?;
    }

    if let Some(enable_scraping) = payload.enable_scraping {
        upsert_configuration(
            &state.pool,
            CONFIG_ENABLE_SCRAPING,
            Some(if enable_scraping { "1" } else { "0" }),
        )
        .await?;
    }

    if let Some(enable_import) = payload.enable_import {
        upsert_configuration(
            &state.pool,
            CONFIG_ENABLE_IMPORT,
            Some(if enable_import { "1" } else { "0" }),
        )
        .await?;
    }

    if let Some(stored) = &git_export_servers {
        upsert_configuration(&state.pool, CONFIG_GIT_EXPORT_SERVERS, Some(stored)).await?;
    }

    let map = load_all_configuration(&state.pool).await?;
    Ok((StatusCode::OK, Json(build_admin_config(&map))))
}

/// `POST /api/admin/configuration/logo`
pub async fn upload_logo(
    State(state): State<AppState>,
    _admin: AdminUser,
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
        if matches!(field.name(), Some("file" | "logo")) {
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

    // Remove previous logo files if any
    let old_val: Option<String> =
        sqlx::query_scalar("SELECT value FROM koi_configuration WHERE label = $1")
            .bind(CONFIG_APP_LOGO)
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();

    let uploads_dir = state.config.uploads_dir.clone();
    let new_json = tokio::task::spawn_blocking(move || {
        let json = save_app_logo_files(
            &uploads_dir,
            &bytes,
            filename.as_deref(),
            content_type.as_deref(),
        )?;
        remove_app_logo_files(&uploads_dir, old_val.as_deref());
        Ok::<String, ApiError>(json)
    })
    .await
    .map_err(|err| ApiError::internal(format!("Task join error: {err}")))??;

    upsert_configuration(&state.pool, CONFIG_APP_LOGO, Some(&new_json)).await?;

    let map = load_all_configuration(&state.pool).await?;
    Ok((StatusCode::OK, Json(build_admin_config(&map))))
}

/// `DELETE /api/admin/configuration/logo`
pub async fn delete_logo(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> Result<impl IntoResponse, ApiError> {
    let old_val: Option<String> =
        sqlx::query_scalar("SELECT value FROM koi_configuration WHERE label = $1")
            .bind(CONFIG_APP_LOGO)
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();

    remove_app_logo_files(&state.config.uploads_dir, old_val.as_deref());
    upsert_configuration(&state.pool, CONFIG_APP_LOGO, None).await?;

    let map = load_all_configuration(&state.pool).await?;
    Ok((StatusCode::OK, Json(build_admin_config(&map))))
}

#[derive(Debug, sqlx::FromRow)]
struct ErrorRow {
    id: String,
    message: String,
    level: i16,
    level_name: String,
    trace: sqlx::types::Json<Value>,
    count: i32,
    last_occurrence_at: NaiveDateTime,
    created_at: NaiveDateTime,
}

impl ErrorRow {
    fn to_dto(&self) -> AdminErrorDto {
        AdminErrorDto {
            id: self.id.trim().to_string(),
            message: self.message.clone(),
            level: self.level,
            level_name: self.level_name.clone(),
            trace: self.trace.0.clone(),
            count: self.count,
            last_occurrence_at: format_utc_datetime(self.last_occurrence_at),
            created_at: format_utc_datetime(self.created_at),
        }
    }
}

/// `GET /api/admin/errors`
pub async fn list_errors(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> Result<impl IntoResponse, ApiError> {
    let rows = sqlx::query_as::<_, ErrorRow>(
        "SELECT id, message, level, level_name, trace, count, last_occurrence_at, created_at \
         FROM koi_error ORDER BY last_occurrence_at DESC, id DESC",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos: Vec<AdminErrorDto> = rows.iter().map(ErrorRow::to_dto).collect();
    Ok((StatusCode::OK, Json(dtos)))
}

/// `GET /api/admin/errors/{id}`
pub async fn get_error(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let row = sqlx::query_as::<_, ErrorRow>(
        "SELECT id, message, level, level_name, trace, count, last_occurrence_at, created_at \
         FROM koi_error WHERE id = $1",
    )
    .bind(id.trim())
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Error entry not found"))?;

    Ok((StatusCode::OK, Json(row.to_dto())))
}

/// `POST /api/admin/refresh-caches`
pub async fn refresh_caches(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> Result<impl IntoResponse, ApiError> {
    let user_ids: Vec<String> = sqlx::query_scalar("SELECT id FROM koi_user")
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    for uid in &user_ids {
        let trimmed = uid.trim();
        recompute_user_collections_cached_values(&mut tx, trimmed).await?;
        recompute_user_wishlists_cached_values(&mut tx, trimmed).await?;
        recompute_user_albums_cached_values(&mut tx, trimmed).await?;
    }

    let collections_refreshed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM koi_collection")
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    let wishlists_refreshed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM koi_wishlist")
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    let albums_refreshed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM koi_album")
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    Ok((
        StatusCode::OK,
        Json(AdminRefreshCachesResultDto {
            users_refreshed: user_ids.len(),
            collections_refreshed,
            wishlists_refreshed,
            albums_refreshed,
        }),
    ))
}

/// `GET /api/admin/export/images`
pub async fn export_all_images(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> Result<impl IntoResponse, ApiError> {
    let uploads_dir = state.config.uploads_dir.clone();
    let zip_bytes = tokio::task::spawn_blocking(move || build_all_images_zip(&uploads_dir))
        .await
        .map_err(|err| ApiError::internal(format!("Task join error: {err}")))??;

    let filename = format!(
        "{}-koillection-all-images.zip",
        Utc::now().format("%Y%m%d%H%M%S")
    );

    Ok((
        StatusCode::OK,
        [
            (CONTENT_TYPE, "application/zip".to_string()),
            (
                CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
        ],
        zip_bytes,
    ))
}

fn violation(property_path: &str, message: &str) -> ConstraintViolation {
    ConstraintViolation {
        property_path: property_path.to_string(),
        message: message.to_string(),
        code: None,
    }
}

fn violations_error(violations: Vec<ConstraintViolation>) -> ApiError {
    let detail = violations
        .iter()
        .map(|v| format!("{}: {}", v.property_path, v.message))
        .collect::<Vec<_>>()
        .join("; ");
    ApiError::unprocessable(detail, violations)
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

    #[test]
    fn forbids_deleting_admin_users_but_allows_regular_users() {
        assert!(!can_delete_user(&[
            "ROLE_ADMIN".to_string(),
            "ROLE_USER".to_string()
        ]));
        assert!(!can_delete_user(&["ROLE_ADMIN".to_string()]));
        assert!(can_delete_user(&["ROLE_USER".to_string()]));
        assert!(can_delete_user(&[]));
    }
}
