use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::time::Instant;

use axum::extract::{Multipart, Path, Query, State};
use axum::response::IntoResponse;
use axum::Json;
use chrono::{NaiveDateTime, Utc};
use http::header::{HeaderValue, CONTENT_TYPE};
use http::StatusCode;
use koillection_shared::{
    ImportExecuteRequest, ImportJobDto, ImportMappingRequest, ImportPreviewDto,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::api::content_negotiation::MergePatchJson;
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::import::ImportWithCollectionRow;
use crate::models::user::UserRow;
use crate::services::import_archive::extract_images_zip;
use crate::services::import_service::{
    build_preview_rows, find_duplicate_rows, parse_csv_bytes, prefill_mapping, validate_draft,
    validate_mapping_types, ImportJobMessage, StoredImportDraft, TakenDraft,
};
use crate::services::upload::IMPORT_DRAFTS_DIR;
use crate::state::AppState;

/// Enforces BOTH instance configuration (`enable-import = '1'`) AND user flag (`import_feature_enabled = true`).
async fn require_import_enabled(state: &AppState, user: &UserRow) -> Result<(), ApiError> {
    if !user.import_feature_enabled {
        return Err(ApiError::forbidden(
            "Import feature is disabled for this user.",
        ));
    }

    let instance_flag: Option<String> =
        sqlx::query_scalar("SELECT value FROM koi_configuration WHERE label = 'enable-import'")
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();

    if instance_flag.as_deref() != Some("1") {
        return Err(ApiError::forbidden(
            "Import feature is disabled by instance configuration.",
        ));
    }

    Ok(())
}

async fn verify_collection_ownership(
    state: &AppState,
    collection_id: &str,
    owner_id: &str,
) -> Result<(String, String), ApiError> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT title, visibility FROM koi_collection WHERE id = $1 AND owner_id = $2",
    )
    .bind(collection_id)
    .bind(owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    row.ok_or_else(|| ApiError::not_found("Collection not found"))
}

/// `POST /api/collections/{id}/imports/upload`
/// Accepts two separate multipart file inputs:
/// - `file` (required CSV file)
/// - `archive` (optional separate images-only ZIP archive)
pub async fn upload_import(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(collection_id): Path<String>,
    mut multipart: Multipart,
) -> Result<impl IntoResponse, ApiError> {
    require_import_enabled(&state, &auth.user).await?;
    let owner_id = auth.user.id.trim().to_string();
    verify_collection_ownership(&state, &collection_id, &owner_id).await?;

    let mut csv_bytes: Option<Vec<u8>> = None;
    let mut csv_filename = String::from("items.csv");
    let mut archive_bytes: Option<Vec<u8>> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|err| ApiError::bad_request(format!("Invalid multipart payload: {err}")))?
    {
        let field_name = field.name().unwrap_or_default().to_string();
        let file_name = field.file_name().map(ToString::to_string);
        let data = field
            .bytes()
            .await
            .map_err(|err| ApiError::bad_request(format!("Failed to read upload field: {err}")))?;

        match field_name.as_str() {
            "file" | "csv" | "fileFile" => {
                if !data.is_empty() {
                    if let Some(name) = file_name.filter(|n| !n.trim().is_empty()) {
                        csv_filename = name;
                    }
                    csv_bytes = Some(data.to_vec());
                }
            }
            "archive" | "images" | "archiveFile" if !data.is_empty() => {
                archive_bytes = Some(data.to_vec());
            }
            _ => {}
        }
    }

    let Some(csv_data) = csv_bytes else {
        return Err(ApiError::unprocessable("A CSV file is required.", vec![]));
    };

    let (headers, rows) = parse_csv_bytes(&csv_data)?;
    let prefilled = prefill_mapping(&headers);

    let draft_id = Uuid::now_v7().to_string();
    let temp_dir = state
        .config
        .uploads_dir
        .join(IMPORT_DRAFTS_DIR)
        .join(&draft_id);

    let archive_entries = if let Some(zip_data) = archive_bytes {
        let dest = temp_dir.clone();
        tokio::task::spawn_blocking(move || extract_images_zip(&zip_data, &dest))
            .await
            .map_err(|err| ApiError::internal(format!("Task join error: {err}")))?
    } else {
        BTreeMap::new()
    };

    let draft = StoredImportDraft {
        id: draft_id,
        collection_id,
        owner_id,
        filename: csv_filename,
        headers,
        rows,
        name_index: prefilled.name_index,
        quantity_index: prefilled.quantity_index,
        image_index: prefilled.image_index,
        tags_index: prefilled.tags_index,
        visibility_index: prefilled.visibility_index,
        mapping: prefilled.mapping,
        archive_entries,
        temp_dir,
        created_at: Instant::now(),
    };

    let dto = draft.to_dto();
    state.import_drafts.insert(draft);

    Ok((StatusCode::CREATED, Json(dto)))
}

/// `GET /api/collections/{id}/imports/{draft_id}`
pub async fn get_import_draft(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((collection_id, draft_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    require_import_enabled(&state, &auth.user).await?;
    let owner_id = auth.user.id.trim().to_string();
    verify_collection_ownership(&state, &collection_id, &owner_id).await?;

    let draft = state
        .import_drafts
        .get(&draft_id, &owner_id, &collection_id)
        .ok_or_else(|| ApiError::not_found("Import draft not found or expired"))?;

    Ok((StatusCode::OK, Json(draft.to_dto())))
}

/// `PUT /api/collections/{id}/imports/{draft_id}/mapping`
pub async fn update_import_mapping(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((collection_id, draft_id)): Path<(String, String)>,
    MergePatchJson(payload): MergePatchJson<ImportMappingRequest>,
) -> Result<impl IntoResponse, ApiError> {
    require_import_enabled(&state, &auth.user).await?;
    let owner_id = auth.user.id.trim().to_string();
    verify_collection_ownership(&state, &collection_id, &owner_id).await?;

    validate_mapping_types(&payload.mapping)?;

    let updated = state
        .import_drafts
        .update(&draft_id, &owner_id, &collection_id, |draft| {
            draft.name_index = payload.name_index;
            draft.quantity_index = payload.quantity_index;
            draft.image_index = payload.image_index;
            draft.tags_index = payload.tags_index;
            draft.visibility_index = payload.visibility_index;
            draft.mapping = payload.mapping;
        })
        .ok_or_else(|| ApiError::not_found("Import draft not found or expired"))?;

    Ok((StatusCode::OK, Json(updated.to_dto())))
}

/// `GET /api/collections/{id}/imports/{draft_id}/preview`
pub async fn preview_import(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((collection_id, draft_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    require_import_enabled(&state, &auth.user).await?;
    let owner_id = auth.user.id.trim().to_string();
    let (_, collection_visibility) =
        verify_collection_ownership(&state, &collection_id, &owner_id).await?;

    let draft = state
        .import_drafts
        .get(&draft_id, &owner_id, &collection_id)
        .ok_or_else(|| ApiError::not_found("Import draft not found or expired"))?;

    let errors = validate_draft(&draft);

    let existing_names_vec: Vec<String> =
        sqlx::query_scalar("SELECT name FROM koi_item WHERE collection_id = $1 AND owner_id = $2")
            .bind(&collection_id)
            .bind(&owner_id)
            .fetch_all(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let existing_names: HashSet<String> = existing_names_vec.into_iter().collect();
    let duplicate_row_indices = find_duplicate_rows(&draft.rows, draft.name_index, &existing_names);
    let dup_set: HashSet<usize> = duplicate_row_indices.iter().copied().collect();

    let rows = if errors.is_empty() {
        build_preview_rows(
            &draft,
            &collection_visibility,
            &auth.user.currency,
            &dup_set,
        )
    } else {
        Vec::new()
    };

    Ok((
        StatusCode::OK,
        Json(ImportPreviewDto {
            draft_id: draft.id,
            collection_id: draft.collection_id,
            filename: draft.filename,
            errors,
            rows,
            duplicate_row_indices,
        }),
    ))
}

#[derive(Deserialize)]
pub struct DraftImageQuery {
    pub name: String,
}

/// `GET /api/collections/{id}/imports/{draft_id}/image?name=...`
pub async fn get_import_draft_image(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((collection_id, draft_id)): Path<(String, String)>,
    Query(query): Query<DraftImageQuery>,
) -> Result<impl IntoResponse, ApiError> {
    require_import_enabled(&state, &auth.user).await?;
    let owner_id = auth.user.id.trim().to_string();
    verify_collection_ownership(&state, &collection_id, &owner_id).await?;

    let draft = state
        .import_drafts
        .get(&draft_id, &owner_id, &collection_id)
        .ok_or_else(|| ApiError::not_found("Import draft not found or expired"))?;

    let entry = draft
        .archive_entries
        .get(&query.name)
        .ok_or_else(|| ApiError::not_found("Draft image not found"))?;

    let Some(ref path) = entry.path else {
        return Err(ApiError::not_found("Draft image not available"));
    };

    let bytes = fs::read(path).map_err(|_| ApiError::not_found("Draft image file missing"))?;
    let content_type = entry
        .mime_type
        .as_deref()
        .and_then(|m| HeaderValue::from_str(m).ok())
        .unwrap_or_else(|| HeaderValue::from_static("application/octet-stream"));

    Ok((StatusCode::OK, [(CONTENT_TYPE, content_type)], bytes))
}

/// `POST /api/collections/{id}/imports/{draft_id}/execute`
pub async fn execute_import(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((collection_id, draft_id)): Path<(String, String)>,
    MergePatchJson(payload): MergePatchJson<ImportExecuteRequest>,
) -> Result<impl IntoResponse, ApiError> {
    require_import_enabled(&state, &auth.user).await?;
    let owner_id = auth.user.id.trim().to_string();
    let (collection_title, _) =
        verify_collection_ownership(&state, &collection_id, &owner_id).await?;

    // Taken before anything else, so that a second request cannot import it, too. Every return
    // before `keep` puts it back
    let draft = state
        .import_drafts
        .take(&draft_id, &owner_id, &collection_id)
        .ok_or_else(|| ApiError::not_found("Import draft not found or expired"))?;

    let errors = validate_draft(&draft);
    if !errors.is_empty() {
        return Err(ApiError::unprocessable(
            "Import draft has validation errors.",
            vec![],
        ));
    }

    let valid_selected: Vec<usize> = payload
        .selected_rows
        .into_iter()
        .filter(|&idx| idx < draft.rows.len())
        .collect();

    if valid_selected.is_empty() {
        return Err(ApiError::unprocessable(
            "No rows selected for import.",
            vec![],
        ));
    }

    let import_id = Uuid::now_v7().to_string();
    let now = Utc::now().naive_utc();
    let total_rows = valid_selected.len() as i32;
    let filename = draft.filename.clone();

    // In a task of its own, because a request can be cancelled at any time. That must not leave a
    // job without its message to the worker
    tokio::spawn(start_job(
        state,
        draft,
        import_id.clone(),
        now,
        valid_selected,
        auth.user,
    ))
    .await
    .map_err(|err| ApiError::internal(format!("Task join error: {err}")))??;

    let dto = ImportJobDto {
        id: import_id,
        collection_id: Some(collection_id),
        collection_title: Some(collection_title),
        filename,
        status: "pending".to_string(),
        total_rows,
        processed_rows: 0,
        imported_items: 0,
        errors: vec![],
        created_at: crate::models::user::format_utc_datetime(now),
        finished_at: None,
    };

    Ok((StatusCode::ACCEPTED, Json(dto)))
}

/// Creates the import job and hands it to the worker.
async fn start_job(
    state: AppState,
    draft: TakenDraft,
    import_id: String,
    created_at: NaiveDateTime,
    selected_rows: Vec<usize>,
    user: UserRow,
) -> Result<(), ApiError> {
    // Before the job is created, because nothing may fail afterwards
    let queue = state
        .import_tx
        .reserve()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to enqueue import job: {err}")))?;

    sqlx::query(
        "INSERT INTO koi_import ( \
            id, collection_id, owner_id, filename, status, \
            total_rows, processed_rows, imported_items, errors, created_at, finished_at \
         ) VALUES ($1, $2, $3, $4, 'pending', $5, 0, 0, '[]'::json, $6, NULL)",
    )
    .bind(&import_id)
    .bind(&draft.collection_id)
    .bind(&draft.owner_id)
    .bind(&draft.filename)
    .bind(selected_rows.len() as i32)
    .bind(created_at)
    .execute(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Failed to create import job: {err}")))?;

    queue.send(ImportJobMessage {
        import_id,
        // From here on, the worker cleans up its files
        draft: draft.keep(),
        selected_rows,
        owner_currency: user.currency,
        disk_space_allowed: user.disk_space_allowed,
    });
    Ok(())
}

/// `GET /api/imports`
pub async fn list_imports(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<impl IntoResponse, ApiError> {
    require_import_enabled(&state, &auth.user).await?;
    let owner_id = auth.user.id.trim().to_string();

    let rows = sqlx::query_as::<_, ImportWithCollectionRow>(
        "SELECT i.id, i.collection_id, c.title AS collection_title, i.owner_id, \
                i.filename, i.status, i.total_rows, i.processed_rows, i.imported_items, \
                i.errors, i.created_at, i.finished_at \
         FROM koi_import i \
         LEFT JOIN koi_collection c ON c.id = i.collection_id \
         WHERE i.owner_id = $1 \
         ORDER BY i.created_at DESC, i.id DESC",
    )
    .bind(&owner_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos: Vec<ImportJobDto> = rows.iter().map(ImportWithCollectionRow::to_dto).collect();
    Ok((StatusCode::OK, Json(dtos)))
}

/// `GET /api/imports/{id}`
pub async fn get_import(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    require_import_enabled(&state, &auth.user).await?;
    let owner_id = auth.user.id.trim().to_string();

    let row = sqlx::query_as::<_, ImportWithCollectionRow>(
        "SELECT i.id, i.collection_id, c.title AS collection_title, i.owner_id, \
                i.filename, i.status, i.total_rows, i.processed_rows, i.imported_items, \
                i.errors, i.created_at, i.finished_at \
         FROM koi_import i \
         LEFT JOIN koi_collection c ON c.id = i.collection_id \
         WHERE i.id = $1 AND i.owner_id = $2",
    )
    .bind(&id)
    .bind(&owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Import job not found"))?;

    Ok((StatusCode::OK, Json(row.to_dto())))
}
