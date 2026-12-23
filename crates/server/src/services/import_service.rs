use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{NaiveDate, Utc};
use koillection_shared::{
    DatumType, ImportArchiveEntryDto, ImportColumnMapping, ImportDraftDto, ImportJobErrorDto,
    ImportPreviewDatumDto, ImportPreviewRowDto, ImportValidationErrorDto, SearchNormalizer,
    Visibility,
};
use sqlx::PgPool;
use tokio::sync::{mpsc, RwLock};
use uuid::Uuid;

use crate::api::error::ApiError;
use crate::models::user::is_user_enabled;
use crate::services::cached_values::recompute_user_collections_cached_values;
use crate::services::import_archive::ExtractedArchiveEntry;
use crate::services::logging::{log_create, CLASS_ITEM, CLASS_TAG};
use crate::services::upload::save_item_image;
use crate::services::visibility::compute_final_visibility;

const DRAFT_TTL: Duration = Duration::from_secs(3600);
const BATCH_SIZE: usize = 20;

#[derive(Debug, Clone)]
pub struct StoredImportDraft {
    pub id: String,
    pub collection_id: String,
    pub owner_id: String,
    pub filename: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub name_index: Option<usize>,
    pub quantity_index: Option<usize>,
    pub image_index: Option<usize>,
    pub tags_index: Option<usize>,
    pub visibility_index: Option<usize>,
    pub mapping: Vec<ImportColumnMapping>,
    pub archive_entries: BTreeMap<String, ExtractedArchiveEntry>,
    pub temp_dir: PathBuf,
    pub created_at: Instant,
}

impl StoredImportDraft {
    pub fn to_dto(&self) -> ImportDraftDto {
        let archive_entries = self
            .archive_entries
            .iter()
            .map(|(name, entry)| ImportArchiveEntryDto {
                name: name.clone(),
                valid: entry.error.is_none() && entry.path.is_some(),
                error: entry.error.clone(),
            })
            .collect();

        ImportDraftDto {
            id: self.id.clone(),
            collection_id: self.collection_id.clone(),
            filename: self.filename.clone(),
            headers: self.headers.clone(),
            row_count: self.rows.len(),
            name_index: self.name_index,
            quantity_index: self.quantity_index,
            image_index: self.image_index,
            tags_index: self.tags_index,
            visibility_index: self.visibility_index,
            mapping: self.mapping.clone(),
            archive_entries,
        }
    }

    pub fn remove_temp_files(&self) {
        if self.temp_dir.exists() {
            let _ = fs::remove_dir_all(&self.temp_dir);
        }
    }
}

#[derive(Default)]
pub struct ImportDraftStore {
    drafts: RwLock<HashMap<String, StoredImportDraft>>,
}

impl ImportDraftStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn insert(&self, draft: StoredImportDraft) {
        let mut guard = self.drafts.write().await;
        guard.insert(draft.id.clone(), draft);
    }

    pub async fn get(
        &self,
        draft_id: &str,
        owner_id: &str,
        collection_id: &str,
    ) -> Option<StoredImportDraft> {
        let guard = self.drafts.read().await;
        guard.get(draft_id).and_then(|d| {
            if d.owner_id == owner_id
                && d.collection_id == collection_id
                && d.created_at.elapsed() < DRAFT_TTL
            {
                Some(d.clone())
            } else {
                None
            }
        })
    }

    pub async fn update(
        &self,
        draft_id: &str,
        owner_id: &str,
        collection_id: &str,
        updater: impl FnOnce(&mut StoredImportDraft),
    ) -> Option<StoredImportDraft> {
        let mut guard = self.drafts.write().await;
        let draft = guard.get_mut(draft_id)?;
        if draft.owner_id != owner_id
            || draft.collection_id != collection_id
            || draft.created_at.elapsed() >= DRAFT_TTL
        {
            return None;
        }
        updater(draft);
        Some(draft.clone())
    }

    pub async fn remove(
        &self,
        draft_id: &str,
        owner_id: &str,
        collection_id: &str,
    ) -> Option<StoredImportDraft> {
        let mut guard = self.drafts.write().await;
        let matches = guard
            .get(draft_id)
            .is_some_and(|d| d.owner_id == owner_id && d.collection_id == collection_id);
        if matches {
            guard.remove(draft_id)
        } else {
            None
        }
    }

    /// Removes expired drafts from memory and deletes their temp directories.
    pub async fn cleanup_expired(&self, drafts_root: &Path) -> usize {
        let mut removed = 0usize;
        let expired: Vec<StoredImportDraft> = {
            let mut guard = self.drafts.write().await;
            let keys: Vec<String> = guard
                .iter()
                .filter(|(_, d)| d.created_at.elapsed() >= DRAFT_TTL)
                .map(|(k, _)| k.clone())
                .collect();
            keys.into_iter().filter_map(|k| guard.remove(&k)).collect()
        };

        for draft in expired {
            draft.remove_temp_files();
            removed += 1;
        }

        // Also sweep orphaned temp directories older than DRAFT_TTL on disk
        if let Ok(entries) = fs::read_dir(drafts_root) {
            let active_ids: HashSet<String> = {
                let guard = self.drafts.read().await;
                guard.keys().cloned().collect()
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                if active_ids.contains(&name) {
                    continue;
                }
                if let Ok(meta) = entry.metadata() {
                    if let Ok(modified) = meta.modified() {
                        if modified.elapsed().unwrap_or_default() >= DRAFT_TTL {
                            if path.is_dir() {
                                let _ = fs::remove_dir_all(&path);
                            } else {
                                let _ = fs::remove_file(&path);
                            }
                            removed += 1;
                        }
                    }
                }
            }
        }

        removed
    }
}

/// Message dispatched to the in-process Tokio import worker.
#[derive(Debug, Clone)]
pub struct ImportJobMessage {
    pub import_id: String,
    pub draft: StoredImportDraft,
    pub selected_rows: Vec<usize>,
    pub owner_currency: String,
    pub disk_space_allowed: i64,
}

/// Parses CSV bytes (with UTF-8 BOM stripping) into `(headers, rows)`.
pub fn parse_csv_bytes(bytes: &[u8]) -> Result<(Vec<String>, Vec<Vec<String>>), ApiError> {
    let trimmed = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(trimmed);

    let headers: Vec<String> = reader
        .headers()
        .map_err(|err| ApiError::unprocessable(format!("Invalid CSV headers: {err}"), vec![]))?
        .iter()
        .map(|h| h.trim().to_string())
        .collect();

    if headers.is_empty() {
        return Err(ApiError::unprocessable(
            "CSV file has no header row.",
            vec![],
        ));
    }

    let mut rows = Vec::new();
    for record in reader.records() {
        let rec = record
            .map_err(|err| ApiError::unprocessable(format!("Invalid CSV row: {err}"), vec![]))?;
        let cells: Vec<String> = rec.iter().map(ToString::to_string).collect();
        if cells.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        rows.push(cells);
    }

    Ok((headers, rows))
}

/// Auto-detected standard column indices and custom datum mappings.
#[derive(Debug, Clone)]
pub struct PrefilledMapping {
    pub name_index: Option<usize>,
    pub quantity_index: Option<usize>,
    pub image_index: Option<usize>,
    pub tags_index: Option<usize>,
    pub visibility_index: Option<usize>,
    pub mapping: Vec<ImportColumnMapping>,
}

/// Auto-maps standard columns (`name`, `image`, `quantity`, `tags`, `visibility`) and maps remaining
/// headers as `text` custom datum columns (matching Legacy PHP `ImportHandler::prefillMapping`).
pub fn prefill_mapping(headers: &[String]) -> PrefilledMapping {
    let normalized: Vec<String> = headers.iter().map(|h| h.trim().to_lowercase()).collect();

    let find = |target: &str| normalized.iter().position(|h| h == target);

    let name_index = find("name");
    let image_index = find("image");
    let quantity_index = find("quantity");
    let tags_index = find("tags");
    let visibility_index = find("visibility");

    let base_indices = [
        name_index,
        image_index,
        quantity_index,
        tags_index,
        visibility_index,
    ];

    let mut mapping = Vec::new();
    for (idx, header) in headers.iter().enumerate() {
        let label = header.trim();
        if label.is_empty() || base_indices.contains(&Some(idx)) {
            continue;
        }
        let position = (mapping.len() + 1) as i32;
        mapping.push(ImportColumnMapping {
            column_index: idx,
            datum_type: DatumType::Text.as_str().to_string(),
            datum_label: label.to_string(),
            datum_visibility: Visibility::Public.as_str().to_string(),
            datum_position: position,
            create_corresponding_tags: false,
        });
    }

    PrefilledMapping {
        name_index,
        quantity_index,
        image_index,
        tags_index,
        visibility_index,
        mapping,
    }
}

fn get_cell(row: &[String], index: Option<usize>) -> &str {
    index
        .and_then(|i| row.get(i))
        .map(|s| s.trim())
        .unwrap_or("")
}

fn is_url(value: &str) -> bool {
    if value.starts_with("//") {
        return true;
    }
    if let Some((scheme, _)) = value.split_once("://") {
        !scheme.is_empty()
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    } else {
        false
    }
}

/// Validates all rows in `draft` against its mapping and extracted archive entries.
/// Matches Legacy PHP `ImportHandler::validate`.
pub fn validate_draft(draft: &StoredImportDraft) -> Vec<ImportValidationErrorDto> {
    let mut errors = Vec::new();

    if draft.name_index.is_none() {
        errors.push(ImportValidationErrorDto {
            line: 1,
            column: "name".to_string(),
            value: String::new(),
            message: "error.import.missing_name_mapping".to_string(),
        });
        return errors;
    }

    let header_at = |idx: Option<usize>| -> String {
        idx.and_then(|i| draft.headers.get(i))
            .cloned()
            .unwrap_or_default()
    };

    for (row_idx, row) in draft.rows.iter().enumerate() {
        let line = row_idx + 2;

        let name = get_cell(row, draft.name_index);
        if name.is_empty() {
            errors.push(ImportValidationErrorDto {
                line,
                column: header_at(draft.name_index),
                value: String::new(),
                message: "error.import.empty_name".to_string(),
            });
        }

        let quantity = get_cell(row, draft.quantity_index);
        if !quantity.is_empty() {
            let valid_qty = quantity.chars().all(|c| c.is_ascii_digit())
                && quantity.parse::<i32>().is_ok_and(|q| q >= 1);
            if !valid_qty {
                errors.push(ImportValidationErrorDto {
                    line,
                    column: header_at(draft.quantity_index),
                    value: quantity.to_string(),
                    message: "error.import.invalid_quantity".to_string(),
                });
            }
        }

        let visibility = get_cell(row, draft.visibility_index);
        if !visibility.is_empty() && Visibility::from_str(&visibility.to_lowercase()).is_err() {
            errors.push(ImportValidationErrorDto {
                line,
                column: header_at(draft.visibility_index),
                value: visibility.to_string(),
                message: "error.import.invalid_visibility".to_string(),
            });
        }

        let image = get_cell(row, draft.image_index);
        if !image.is_empty() && !is_url(image) {
            let err = match draft.archive_entries.get(image) {
                None => Some("error.import.image_not_found"),
                Some(entry) => entry.error.as_deref(),
            };
            if let Some(msg) = err {
                errors.push(ImportValidationErrorDto {
                    line,
                    column: header_at(draft.image_index),
                    value: image.to_string(),
                    message: msg.to_string(),
                });
            }
        }

        for col_map in &draft.mapping {
            let value = get_cell(row, Some(col_map.column_index));
            if value.is_empty() {
                continue;
            }
            if let Some(err_msg) = validate_datum_cell(&col_map.datum_type, value) {
                errors.push(ImportValidationErrorDto {
                    line,
                    column: header_at(Some(col_map.column_index)),
                    value: value.to_string(),
                    message: err_msg,
                });
            }
        }
    }

    errors
}

fn validate_datum_cell(datum_type: &str, value: &str) -> Option<String> {
    let valid = match datum_type {
        "number" => value.parse::<f64>().is_ok(),
        "rating" => {
            value.chars().all(|c| c.is_ascii_digit())
                && value.parse::<u32>().is_ok_and(|n| (1..=10).contains(&n))
        }
        "checkbox" => matches!(value, "0" | "1"),
        "country" => value.len() == 2 && value.chars().all(|c| c.is_ascii_alphabetic()),
        "date" => NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .ok()
            .is_some_and(|d| d.format("%Y-%m-%d").to_string() == value),
        "price" => parse_price_cell(value).is_some(),
        _ => true,
    };

    if valid {
        None
    } else {
        Some(format!(
            "error.import.invalid_{}",
            datum_type.replace('-', "_")
        ))
    }
}

fn parse_price_cell(value: &str) -> Option<(String, String)> {
    let (amount, currency) = value.split_once(' ')?;
    if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let valid_amount = !amount.is_empty()
        && amount.split('.').count() <= 2
        && amount
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()));
    if !valid_amount {
        return None;
    }
    Some((amount.to_string(), currency.to_ascii_uppercase()))
}

/// Detects row indices whose item name already exists in `existing_names`.
pub fn find_duplicate_rows(
    rows: &[Vec<String>],
    name_index: Option<usize>,
    existing_names: &HashSet<String>,
) -> Vec<usize> {
    let mut duplicates = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        let name = get_cell(row, name_index);
        if !name.is_empty() && existing_names.contains(name) {
            duplicates.push(idx);
        }
    }
    duplicates
}

/// Builds preview rows for the import wizard step 3.
pub fn build_preview_rows(
    draft: &StoredImportDraft,
    collection_visibility: &str,
    owner_currency: &str,
    duplicate_set: &HashSet<usize>,
) -> Vec<ImportPreviewRowDto> {
    draft
        .rows
        .iter()
        .enumerate()
        .map(|(idx, row)| {
            let name = get_cell(row, draft.name_index).to_string();
            let quantity = get_cell(row, draft.quantity_index)
                .parse::<i32>()
                .ok()
                .filter(|&q| q >= 1)
                .unwrap_or(1);
            let vis_cell = get_cell(row, draft.visibility_index);
            let visibility = if vis_cell.is_empty() {
                collection_visibility.to_string()
            } else {
                vis_cell.to_lowercase()
            };

            let image_cell = get_cell(row, draft.image_index);
            let image_preview_url = if image_cell.is_empty() {
                None
            } else if is_url(image_cell) {
                Some(image_cell.to_string())
            } else if draft
                .archive_entries
                .get(image_cell)
                .is_some_and(|e| e.path.is_some() && e.error.is_none())
            {
                Some(format!(
                    "/api/collections/{}/imports/{}/image?name={}",
                    draft.collection_id,
                    draft.id,
                    url_encode_component(image_cell)
                ))
            } else {
                None
            };

            let mut tags = parse_tags(get_cell(row, draft.tags_index));
            let mut data = Vec::new();
            for col_map in &draft.mapping {
                let raw = get_cell(row, Some(col_map.column_index));
                let (val, curr) = if col_map.datum_type == "price" {
                    if let Some((amt, cur)) = parse_price_cell(raw) {
                        (Some(amt), Some(cur))
                    } else {
                        (None, Some(owner_currency.to_string()))
                    }
                } else if col_map.datum_type == "country" && !raw.is_empty() {
                    (Some(raw.to_ascii_uppercase()), None)
                } else if raw.is_empty() {
                    (None, None)
                } else {
                    (Some(raw.to_string()), None)
                };

                if col_map.create_corresponding_tags {
                    if let Some(ref v) = val {
                        for tag in parse_tags(v) {
                            if !tags.contains(&tag) {
                                tags.push(tag);
                            }
                        }
                    }
                }

                data.push(ImportPreviewDatumDto {
                    label: col_map.datum_label.clone(),
                    datum_type: col_map.datum_type.clone(),
                    value: val,
                    currency: curr,
                });
            }

            ImportPreviewRowDto {
                row_index: idx,
                line: idx + 2,
                name,
                quantity,
                visibility,
                image_preview_url,
                tags,
                data,
                is_duplicate: duplicate_set.contains(&idx),
            }
        })
        .collect()
}

fn parse_tags(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
            out.push(trimmed.to_string());
        }
    }
    out
}

fn url_encode_component(input: &str) -> String {
    let mut encoded = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            _ => {
                encoded.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    encoded
}

/// Spawns the background Tokio worker that processes queued bulk import jobs.
pub async fn run_import_worker(
    pool: PgPool,
    uploads_dir: PathBuf,
    mut rx: mpsc::Receiver<ImportJobMessage>,
    github_pages_tx: mpsc::Sender<crate::services::github_pages::GitHubPagesJobMessage>,
) {
    while let Some(job) = rx.recv().await {
        process_import_job(&pool, &uploads_dir, &job).await;
        crate::services::github_pages::notify_content_changed(
            &github_pages_tx,
            &job.draft.owner_id,
        );
        job.draft.remove_temp_files();
    }
}

/// Spawns the hourly background cleanup task for expired import draft files.
pub async fn run_draft_cleanup_task(store: Arc<ImportDraftStore>, uploads_dir: PathBuf) {
    let mut interval = tokio::time::interval(Duration::from_secs(3600));
    // Skip immediate first tick
    interval.tick().await;
    let drafts_root = uploads_dir.join(".import_drafts");
    loop {
        interval.tick().await;
        let removed = store.cleanup_expired(&drafts_root).await;
        if removed > 0 {
            tracing::info!(removed, "Cleaned up expired import draft files");
        }
    }
}

async fn process_import_job(pool: &PgPool, uploads_dir: &Path, job: &ImportJobMessage) {
    if let Err(err) = sqlx::query("UPDATE koi_import SET status = 'processing' WHERE id = $1")
        .bind(&job.import_id)
        .execute(pool)
        .await
    {
        tracing::error!(import_id = %job.import_id, error = %err, "Failed to mark import as processing");
        return;
    }

    // Fetch collection visibility & thumbnails format
    let col_info: Option<(String, String)> = sqlx::query_as(
        "SELECT visibility, final_visibility FROM koi_collection WHERE id = $1 AND owner_id = $2",
    )
    .bind(&job.draft.collection_id)
    .bind(&job.draft.owner_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();

    let Some((collection_visibility, collection_final_visibility)) = col_info else {
        mark_import_failed(pool, &job.import_id, &[], "Target collection not found.").await;
        return;
    };

    let thumb_format: Option<String> =
        sqlx::query_scalar("SELECT value FROM koi_configuration WHERE label = 'thumbnails-format'")
            .fetch_optional(pool)
            .await
            .ok()
            .flatten()
            .flatten();

    let mut processed_rows: i32 = 0;
    let mut imported_items: i32 = 0;

    for chunk in job.selected_rows.chunks(BATCH_SIZE) {
        // Checked for every batch, because the owner may be disabled while the import runs
        match is_user_enabled(pool, &job.draft.owner_id).await {
            Ok(true) => {}
            Ok(false) => {
                mark_import_failed(pool, &job.import_id, chunk, "The account is disabled.").await;
                return;
            }
            Err(err) => {
                mark_import_failed(
                    pool,
                    &job.import_id,
                    chunk,
                    &format!("Failed to check the account: {err}"),
                )
                .await;
                return;
            }
        }

        let mut tx = match pool.begin().await {
            Ok(tx) => tx,
            Err(err) => {
                mark_import_failed(
                    pool,
                    &job.import_id,
                    chunk,
                    &format!("Database transaction error: {err}"),
                )
                .await;
                return;
            }
        };

        let mut batch_imported = 0i32;

        for &row_idx in chunk {
            let Some(row) = job.draft.rows.get(row_idx) else {
                continue;
            };

            let name = get_cell(row, job.draft.name_index);
            if name.is_empty() {
                continue;
            }

            let quantity = get_cell(row, job.draft.quantity_index)
                .parse::<i32>()
                .ok()
                .filter(|&q| q >= 1)
                .unwrap_or(1);

            let vis_cell = get_cell(row, job.draft.visibility_index);
            let item_visibility = if vis_cell.is_empty() {
                collection_visibility.clone()
            } else {
                vis_cell.to_lowercase()
            };

            let item_final_visibility =
                compute_final_visibility(&item_visibility, Some(&collection_final_visibility))
                    .unwrap_or("private")
                    .to_string();

            // Process optional archive image
            let image_cell = get_cell(row, job.draft.image_index);
            let mut image_path: Option<String> = None;
            let mut small_thumb: Option<String> = None;
            let mut large_thumb: Option<String> = None;

            if !image_cell.is_empty() && !is_url(image_cell) {
                if let Some(entry) = job.draft.archive_entries.get(image_cell) {
                    if let Some(ref disk_path) = entry.path {
                        match fs::read(disk_path) {
                            Ok(bytes) => {
                                match save_item_image(
                                    uploads_dir,
                                    &job.draft.owner_id,
                                    job.disk_space_allowed,
                                    &bytes,
                                    Some(image_cell),
                                    entry.mime_type.as_deref(),
                                    thumb_format.as_deref(),
                                ) {
                                    Ok(saved) => {
                                        image_path = Some(saved.image);
                                        small_thumb = saved.small_thumbnail;
                                        large_thumb = saved.large_thumbnail;
                                    }
                                    Err(err) => {
                                        let _ = tx.rollback().await;
                                        mark_import_failed(
                                            pool,
                                            &job.import_id,
                                            chunk,
                                            &err.detail,
                                        )
                                        .await;
                                        return;
                                    }
                                }
                            }
                            Err(err) => {
                                let _ = tx.rollback().await;
                                mark_import_failed(
                                    pool,
                                    &job.import_id,
                                    chunk,
                                    &format!("Failed to read extracted image: {err}"),
                                )
                                .await;
                                return;
                            }
                        }
                    }
                }
            }

            let item_id = Uuid::now_v7().to_string();
            let normalized_name = SearchNormalizer::normalize(name);
            let now = Utc::now().naive_utc();

            if let Err(err) = sqlx::query(
                "INSERT INTO koi_item ( \
                    id, collection_id, owner_id, name, normalized_name, quantity, description, \
                    image, image_small_thumbnail, image_large_thumbnail, seen_counter, \
                    visibility, parent_visibility, final_visibility, scraped_from_url, created_at \
                 ) VALUES ($1, $2, $3, $4, $5, $6, NULL, $7, $8, $9, 0, $10, $11, $12, NULL, $13)",
            )
            .bind(&item_id)
            .bind(&job.draft.collection_id)
            .bind(&job.draft.owner_id)
            .bind(name)
            .bind(&normalized_name)
            .bind(quantity)
            .bind(&image_path)
            .bind(&small_thumb)
            .bind(&large_thumb)
            .bind(&item_visibility)
            .bind(&collection_final_visibility)
            .bind(&item_final_visibility)
            .bind(now)
            .execute(&mut *tx)
            .await
            {
                let _ = tx.rollback().await;
                mark_import_failed(
                    pool,
                    &job.import_id,
                    chunk,
                    &format!("Failed to insert item '{name}': {err}"),
                )
                .await;
                return;
            }

            if let Err(err) =
                log_create(&mut tx, &job.draft.owner_id, &item_id, name, CLASS_ITEM).await
            {
                let _ = tx.rollback().await;
                mark_import_failed(pool, &job.import_id, chunk, &err.detail).await;
                return;
            }

            // Collect tags from tags column and custom datum columns
            let mut item_tags = parse_tags(get_cell(row, job.draft.tags_index));

            for col_map in &job.draft.mapping {
                let raw = get_cell(row, Some(col_map.column_index));
                let (datum_value, currency) = if col_map.datum_type == "price" {
                    if let Some((amt, cur)) = parse_price_cell(raw) {
                        (Some(amt), Some(cur))
                    } else {
                        (None, Some(job.owner_currency.clone()))
                    }
                } else if col_map.datum_type == "country" && !raw.is_empty() {
                    (Some(raw.to_ascii_uppercase()), None)
                } else if raw.is_empty() {
                    (None, None)
                } else {
                    (Some(raw.to_string()), None)
                };

                let datum_vis = if Visibility::from_str(&col_map.datum_visibility).is_ok() {
                    col_map.datum_visibility.as_str()
                } else {
                    "public"
                };
                let datum_final_vis =
                    compute_final_visibility(datum_vis, Some(&item_final_visibility))
                        .unwrap_or("private");
                let norm_val = datum_value.as_deref().map(SearchNormalizer::normalize);
                let datum_id = Uuid::now_v7().to_string();

                if let Err(err) = sqlx::query(
                    "INSERT INTO koi_datum ( \
                        id, item_id, collection_id, choice_list_id, owner_id, type, label, \
                        value, normalized_value, position, currency, \
                        visibility, parent_visibility, final_visibility, created_at \
                     ) VALUES ($1, $2, NULL, NULL, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
                )
                .bind(&datum_id)
                .bind(&item_id)
                .bind(&job.draft.owner_id)
                .bind(&col_map.datum_type)
                .bind(&col_map.datum_label)
                .bind(&datum_value)
                .bind(&norm_val)
                .bind(col_map.datum_position)
                .bind(&currency)
                .bind(datum_vis)
                .bind(&item_final_visibility)
                .bind(datum_final_vis)
                .bind(now)
                .execute(&mut *tx)
                .await
                {
                    let _ = tx.rollback().await;
                    mark_import_failed(
                        pool,
                        &job.import_id,
                        chunk,
                        &format!("Failed to insert datum '{}': {err}", col_map.datum_label),
                    )
                    .await;
                    return;
                }

                if col_map.create_corresponding_tags {
                    if let Some(ref val) = datum_value {
                        for tag in parse_tags(val) {
                            if !item_tags.contains(&tag) {
                                item_tags.push(tag);
                            }
                        }
                    }
                }
            }

            // Link or create tags
            for tag_label in &item_tags {
                let existing_tag_id: Option<String> = sqlx::query_scalar(
                    "SELECT id FROM koi_tag WHERE owner_id = $1 AND label = $2 LIMIT 1",
                )
                .bind(&job.draft.owner_id)
                .bind(tag_label)
                .fetch_optional(&mut *tx)
                .await
                .ok()
                .flatten();

                let tag_id = if let Some(tid) = existing_tag_id {
                    tid.trim().to_string()
                } else {
                    let dc_id = Uuid::now_v7().to_string();
                    if let Err(err) = sqlx::query(
                        "INSERT INTO koi_display_configuration ( \
                            id, owner_id, display_mode, sorting_direction, \
                            show_visibility, show_actions, show_number_of_children, \
                            show_number_of_items, show_item_quantities, columns, created_at \
                         ) VALUES ($1, $2, 'grid', 'ASC', TRUE, TRUE, TRUE, TRUE, FALSE, '[]'::json, $3)",
                    )
                    .bind(&dc_id)
                    .bind(&job.draft.owner_id)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    {
                        let _ = tx.rollback().await;
                        mark_import_failed(
                            pool,
                            &job.import_id,
                            chunk,
                            &format!("Failed to create tag display config: {err}"),
                        )
                        .await;
                        return;
                    }

                    let new_tag_id = Uuid::now_v7().to_string();
                    let norm_label = SearchNormalizer::normalize(tag_label);
                    if let Err(err) = sqlx::query(
                        "INSERT INTO koi_tag ( \
                            id, owner_id, category_id, items_display_configuration_id, \
                            label, normalized_label, description, image, image_small_thumbnail, \
                            seen_counter, visibility, created_at \
                         ) VALUES ($1, $2, NULL, $3, $4, $5, NULL, NULL, NULL, 0, 'public', $6)",
                    )
                    .bind(&new_tag_id)
                    .bind(&job.draft.owner_id)
                    .bind(&dc_id)
                    .bind(tag_label)
                    .bind(&norm_label)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    {
                        let _ = tx.rollback().await;
                        mark_import_failed(
                            pool,
                            &job.import_id,
                            chunk,
                            &format!("Failed to create tag '{tag_label}': {err}"),
                        )
                        .await;
                        return;
                    }

                    if let Err(err) = log_create(
                        &mut tx,
                        &job.draft.owner_id,
                        &new_tag_id,
                        tag_label,
                        CLASS_TAG,
                    )
                    .await
                    {
                        let _ = tx.rollback().await;
                        mark_import_failed(pool, &job.import_id, chunk, &err.detail).await;
                        return;
                    }

                    new_tag_id
                };

                if let Err(err) = sqlx::query(
                    "INSERT INTO koi_item_tag (item_id, tag_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
                )
                .bind(&item_id)
                .bind(&tag_id)
                .execute(&mut *tx)
                .await
                {
                    let _ = tx.rollback().await;
                    mark_import_failed(
                        pool,
                        &job.import_id,
                        chunk,
                        &format!("Failed to attach tag '{tag_label}': {err}"),
                    )
                    .await;
                    return;
                }
            }

            batch_imported += 1;
        }

        processed_rows += chunk.len() as i32;
        imported_items += batch_imported;

        if let Err(err) = sqlx::query(
            "UPDATE koi_import SET processed_rows = $1, imported_items = $2 WHERE id = $3",
        )
        .bind(processed_rows)
        .bind(imported_items)
        .bind(&job.import_id)
        .execute(&mut *tx)
        .await
        {
            let _ = tx.rollback().await;
            mark_import_failed(
                pool,
                &job.import_id,
                chunk,
                &format!("Failed to update import progress: {err}"),
            )
            .await;
            return;
        }

        if let Err(err) = tx.commit().await {
            mark_import_failed(
                pool,
                &job.import_id,
                chunk,
                &format!("Failed to commit import batch: {err}"),
            )
            .await;
            return;
        }
    }

    // Recompute cached_values for owner's collections and mark import done
    if let Ok(mut tx) = pool.begin().await {
        if let Err(err) =
            recompute_user_collections_cached_values(&mut tx, &job.draft.owner_id).await
        {
            tracing::warn!(import_id = %job.import_id, error = %err.detail, "Failed to refresh cached values after import");
        }
        let finished_at = Utc::now().naive_utc();
        let _ =
            sqlx::query("UPDATE koi_import SET status = 'done', finished_at = $1 WHERE id = $2")
                .bind(finished_at)
                .bind(&job.import_id)
                .execute(&mut *tx)
                .await;
        let _ = tx.commit().await;
    }
}

async fn mark_import_failed(pool: &PgPool, import_id: &str, rows: &[usize], message: &str) {
    let lines: Vec<usize> = rows.iter().map(|r| r + 2).collect();
    let error_entry = vec![ImportJobErrorDto {
        lines,
        message: message.to_string(),
    }];
    let errors_json = serde_json::to_value(&error_entry).unwrap_or_else(|_| serde_json::json!([]));
    let finished_at = Utc::now().naive_utc();

    let _ = sqlx::query(
        "UPDATE koi_import SET status = 'failed', errors = $1, finished_at = $2 WHERE id = $3",
    )
    .bind(errors_json)
    .bind(finished_at)
    .bind(import_id)
    .execute(pool)
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_draft(csv: &str) -> StoredImportDraft {
        let (headers, rows) = parse_csv_bytes(csv.as_bytes()).unwrap();
        let prefilled = prefill_mapping(&headers);
        StoredImportDraft {
            id: "draft-1".to_string(),
            collection_id: "col-1".to_string(),
            owner_id: "user-1".to_string(),
            filename: "items.csv".to_string(),
            headers,
            rows,
            name_index: prefilled.name_index,
            quantity_index: prefilled.quantity_index,
            image_index: prefilled.image_index,
            tags_index: prefilled.tags_index,
            visibility_index: prefilled.visibility_index,
            mapping: prefilled.mapping,
            archive_entries: BTreeMap::new(),
            temp_dir: PathBuf::from("/tmp/nonexistent-draft-test"),
            created_at: Instant::now(),
        }
    }

    #[test]
    fn parses_csv_and_prefills_standard_and_custom_mappings() {
        let draft = sample_draft(
            "Name,Quantity,Tags,Author,Year\nDune,2,\"sci-fi, classic\",Frank Herbert,1965\n",
        );
        assert_eq!(draft.name_index, Some(0));
        assert_eq!(draft.quantity_index, Some(1));
        assert_eq!(draft.tags_index, Some(2));
        assert_eq!(draft.image_index, None);
        assert_eq!(draft.visibility_index, None);
        assert_eq!(draft.mapping.len(), 2);
        assert_eq!(draft.mapping[0].datum_label, "Author");
        assert_eq!(draft.mapping[0].column_index, 3);
        assert_eq!(draft.mapping[1].datum_label, "Year");
        assert_eq!(draft.mapping[1].column_index, 4);
    }

    #[test]
    fn validates_mapping_errors_and_datum_types() {
        let mut draft = sample_draft(
            "name,quantity,visibility,rating,price,date,image\n\
             ,0,secret,15,badprice,2026-99-99,missing.png\n\
             Valid Book,2,public,8,19.99 EUR,2026-01-15,\n",
        );
        draft.mapping[0].datum_type = "rating".to_string();
        draft.mapping[1].datum_type = "price".to_string();
        draft.mapping[2].datum_type = "date".to_string();

        let errors = validate_draft(&draft);
        assert_eq!(errors.len(), 7);
        assert!(errors.iter().all(|e| e.line == 2));
        let codes: Vec<&str> = errors.iter().map(|e| e.message.as_str()).collect();
        assert!(codes.contains(&"error.import.empty_name"));
        assert!(codes.contains(&"error.import.invalid_quantity"));
        assert!(codes.contains(&"error.import.invalid_visibility"));
        assert!(codes.contains(&"error.import.image_not_found"));
        assert!(codes.contains(&"error.import.invalid_rating"));
        assert!(codes.contains(&"error.import.invalid_price"));
        assert!(codes.contains(&"error.import.invalid_date"));
    }

    #[test]
    fn detects_duplicate_rows_against_existing_collection_items() {
        let draft =
            sample_draft("name,quantity\nExisting Item,1\nBrand New Item,1\nExisting Item,2\n");
        let existing: HashSet<String> = ["Existing Item".to_string()].into_iter().collect();
        let dups = find_duplicate_rows(&draft.rows, draft.name_index, &existing);
        assert_eq!(dups, vec![0, 2]);
    }
}
