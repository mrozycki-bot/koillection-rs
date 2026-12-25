use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use chrono::{NaiveDate, NaiveDateTime, Utc};
use futures_util::StreamExt;
use koillection_shared::{
    list_entries, list_value_from_text, ConstraintViolation, DatumType, ImportArchiveEntryDto,
    ImportColumnMapping, ImportDraftDto, ImportJobErrorDto, ImportPreviewDatumDto,
    ImportPreviewRowDto, ImportValidationErrorDto, SearchNormalizer, Visibility,
};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::api::error::ApiError;
use crate::models::user::is_user_enabled;
use crate::services::cached_values::recompute_user_collections_cached_values;
use crate::services::datum_validation::compute_normalized_value;
use crate::services::github_pages::{notify_content_changed, GitHubPagesJobMessage};
use crate::services::image_download::{download_image, IMAGE_DOWNLOAD_LIMITS};
use crate::services::import_archive::ExtractedArchiveEntry;
use crate::services::logging::{log_create, CLASS_ITEM, CLASS_TAG};
use crate::services::ssrf::AllowedLocalServers;
use crate::services::upload::{save_item_image, UploadedImagePaths, IMPORT_DRAFTS_DIR};
use crate::services::visibility::compute_final_visibility;

const DRAFT_TTL: Duration = Duration::from_secs(3600);
const BATCH_SIZE: usize = 20;
const PARALLEL_IMAGE_DOWNLOADS: usize = 4;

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
    state: Mutex<DraftStoreState>,
}

#[derive(Default)]
struct DraftStoreState {
    drafts: HashMap<String, StoredImportDraft>,
    /// Drafts whose import is being started, queued or running. Their files must be kept.
    importing: HashSet<String>,
}

impl DraftStoreState {
    /// The draft, if it belongs to this owner and collection and has not expired.
    fn find(
        &mut self,
        draft_id: &str,
        owner_id: &str,
        collection_id: &str,
    ) -> Option<&mut StoredImportDraft> {
        self.drafts.get_mut(draft_id).filter(|draft| {
            draft.owner_id == owner_id
                && draft.collection_id == collection_id
                && draft.created_at.elapsed() < DRAFT_TTL
        })
    }
}

impl ImportDraftStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// No code panics while it holds the lock, so a poisoned lock is still fine to use.
    fn lock(&self) -> MutexGuard<'_, DraftStoreState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn insert(&self, draft: StoredImportDraft) {
        self.lock().drafts.insert(draft.id.clone(), draft);
    }

    pub fn get(
        &self,
        draft_id: &str,
        owner_id: &str,
        collection_id: &str,
    ) -> Option<StoredImportDraft> {
        self.lock()
            .find(draft_id, owner_id, collection_id)
            .map(|draft| draft.clone())
    }

    pub fn update(
        &self,
        draft_id: &str,
        owner_id: &str,
        collection_id: &str,
        updater: impl FnOnce(&mut StoredImportDraft),
    ) -> Option<StoredImportDraft> {
        let mut state = self.lock();
        let draft = state.find(draft_id, owner_id, collection_id)?;
        updater(draft);
        Some(draft.clone())
    }

    /// Takes a draft out of the store to import it, so that only one request can. It goes back
    /// into the store unless [`TakenDraft::keep`] is called.
    pub fn take(
        self: &Arc<Self>,
        draft_id: &str,
        owner_id: &str,
        collection_id: &str,
    ) -> Option<TakenDraft> {
        let mut state = self.lock();
        state.find(draft_id, owner_id, collection_id)?;
        let draft = state.drafts.remove(draft_id)?;
        state.importing.insert(draft.id.clone());
        Some(TakenDraft {
            store: Arc::clone(self),
            draft: Some(draft),
        })
    }

    fn put_back(&self, draft: StoredImportDraft) {
        let mut state = self.lock();
        state.importing.remove(&draft.id);
        state.drafts.insert(draft.id.clone(), draft);
    }

    /// The files of the draft are no longer needed.
    pub fn finish_import(&self, draft_id: &str) {
        self.lock().importing.remove(draft_id);
    }

    /// Removes expired drafts from memory and deletes their temp directories.
    pub fn cleanup_expired(&self, drafts_root: &Path) -> usize {
        let mut removed = 0usize;
        let expired: Vec<StoredImportDraft> = self
            .lock()
            .drafts
            .extract_if(|_, draft| draft.created_at.elapsed() >= DRAFT_TTL)
            .map(|(_, draft)| draft)
            .collect();

        for draft in expired {
            draft.remove_temp_files();
            removed += 1;
        }

        // Also sweep orphaned temp directories older than DRAFT_TTL on disk
        if let Ok(entries) = fs::read_dir(drafts_root) {
            let active_ids: HashSet<String> = {
                let state = self.lock();
                state
                    .drafts
                    .keys()
                    .chain(&state.importing)
                    .cloned()
                    .collect()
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

/// A draft that no other request can use. Dropping it puts it back into the store, so that the user
/// can try again after any failure, or when the request is cancelled.
pub struct TakenDraft {
    store: Arc<ImportDraftStore>,
    /// Only empty while it is dropped
    draft: Option<StoredImportDraft>,
}

impl TakenDraft {
    /// Keeps the draft out of the store. Its files stay until
    /// [`ImportDraftStore::finish_import`].
    pub fn keep(mut self) -> StoredImportDraft {
        self.draft.take().expect("the draft is taken only once")
    }
}

impl Deref for TakenDraft {
    type Target = StoredImportDraft;

    fn deref(&self) -> &StoredImportDraft {
        self.draft.as_ref().expect("the draft is taken only once")
    }
}

impl Drop for TakenDraft {
    fn drop(&mut self) {
        if let Some(draft) = self.draft.take() {
            self.store.put_back(draft);
        }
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

/// Whether browsers may load `value` as the preview of an image: only `http`, `https` and `//`.
fn is_web_address(value: &str) -> bool {
    value.starts_with("//")
        || value.split_once("://").is_some_and(|(scheme, _)| {
            scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
        })
}

/// Rejects field types that a CSV column cannot be imported as, such as `image`.
pub fn validate_mapping_types(mapping: &[ImportColumnMapping]) -> Result<(), ApiError> {
    let violations: Vec<ConstraintViolation> = mapping
        .iter()
        .enumerate()
        .filter(|(_, column)| {
            !DatumType::AVAILABLE_FOR_IMPORT
                .iter()
                .any(|datum_type| datum_type.as_str() == column.datum_type)
        })
        .map(|(idx, _)| ConstraintViolation {
            property_path: format!("mapping[{idx}].datumType"),
            message: "This field type cannot be imported from CSV.".to_string(),
            code: None,
        })
        .collect();
    if violations.is_empty() {
        Ok(())
    } else {
        Err(ApiError::unprocessable(
            "This field type cannot be imported from CSV.",
            violations,
        ))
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
                is_web_address(image_cell).then(|| image_cell.to_string())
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
                let field = convert_cell(col_map, row, owner_currency);
                add_tags(&mut tags, field.tags);
                data.push(ImportPreviewDatumDto {
                    label: col_map.datum_label.clone(),
                    datum_type: col_map.datum_type.clone(),
                    value: field.value,
                    currency: field.currency,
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

/// What a cell of a custom field is saved as.
struct ConvertedCell {
    value: Option<String>,
    normalized_value: Option<String>,
    currency: Option<String>,
    /// The tags to add to the item because of this cell
    tags: Vec<String>,
}

/// Both the preview and the import use this, so the preview shows what is saved.
fn convert_cell(
    column: &ImportColumnMapping,
    row: &[String],
    owner_currency: &str,
) -> ConvertedCell {
    let raw = get_cell(row, Some(column.column_index));
    let datum_type = DatumType::from_str(&column.datum_type).unwrap_or(DatumType::Text);
    let mut currency = None;
    let value = match datum_type {
        DatumType::Price => {
            let (amount, code) = parse_price_cell(raw).unzip();
            currency = code.or_else(|| Some(owner_currency.to_string()));
            amount
        }
        _ if raw.is_empty() => None,
        DatumType::Country => Some(raw.to_ascii_uppercase()),
        DatumType::List => list_value_from_text(raw),
        _ => Some(raw.to_string()),
    };

    let tags = match value.as_deref() {
        Some(value) if column.create_corresponding_tags => match datum_type {
            // An entry can contain a comma
            DatumType::List => list_entries(value)
                .unwrap_or_default()
                .iter()
                .map(|entry| entry.trim().to_string())
                .collect(),
            _ => parse_tags(value),
        },
        _ => Vec::new(),
    };

    ConvertedCell {
        normalized_value: compute_normalized_value(datum_type, value.as_deref()),
        value,
        currency,
        tags,
    }
}

fn add_tags(tags: &mut Vec<String>, new: Vec<String>) {
    for tag in new {
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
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

/// What the import worker needs besides the job itself.
pub struct ImportWorker {
    pub pool: PgPool,
    pub uploads_dir: PathBuf,
    pub allowed_local_servers: AllowedLocalServers,
    pub drafts: Arc<ImportDraftStore>,
    pub github_pages_tx: mpsc::Sender<GitHubPagesJobMessage>,
}

impl ImportWorker {
    /// Processes queued bulk import jobs one after another.
    pub async fn run(self, mut rx: mpsc::Receiver<ImportJobMessage>) {
        while let Some(job) = rx.recv().await {
            let job = Arc::new(job);
            process_import_job(&self, &job).await;
            notify_content_changed(&self.pool, &self.github_pages_tx, &job.draft.owner_id).await;
            job.draft.remove_temp_files();
            self.drafts.finish_import(&job.draft.id);
        }
    }
}

/// Marks the imports that an earlier run of the server did not finish as failed. Their uploaded
/// files are gone from memory, so they cannot be resumed. Must run before the worker starts.
pub async fn fail_interrupted_imports(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE koi_import \
         SET status = 'failed', finished_at = $1, errors = (errors::jsonb || $2::jsonb)::json \
         WHERE status IN ('pending', 'processing')",
    )
    .bind(Utc::now().naive_utc())
    .bind(errors_json(&[ImportJobErrorDto {
        lines: Vec::new(),
        message: "The server was restarted before the import finished.".to_string(),
        warning: false,
    }]))
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

/// Spawns the hourly background cleanup task for expired import draft files.
pub async fn run_draft_cleanup_task(store: Arc<ImportDraftStore>, uploads_dir: PathBuf) {
    let mut interval = tokio::time::interval(Duration::from_secs(3600));
    // Skip immediate first tick
    interval.tick().await;
    let drafts_root = uploads_dir.join(IMPORT_DRAFTS_DIR);
    loop {
        interval.tick().await;
        let removed = store.cleanup_expired(&drafts_root);
        if removed > 0 {
            tracing::info!(removed, "Cleaned up expired import draft files");
        }
    }
}

/// Why an import stopped, and the rows that were not imported because of it.
struct ImportFailure {
    rows: Vec<usize>,
    message: String,
}

async fn process_import_job(worker: &ImportWorker, job: &Arc<ImportJobMessage>) {
    let pool = &worker.pool;
    if let Err(err) = sqlx::query("UPDATE koi_import SET status = 'processing' WHERE id = $1")
        .bind(&job.import_id)
        .execute(pool)
        .await
    {
        tracing::error!(import_id = %job.import_id, error = %err, "Failed to mark import as processing");
        return;
    }

    let result = import_rows(worker, job).await;

    // Also after a failure, because earlier batches stay imported
    if let Err(message) = refresh_cached_values(pool, &job.draft.owner_id).await {
        tracing::warn!(import_id = %job.import_id, error = %message, "Failed to refresh cached values after import");
    }

    let (status, errors) = match result {
        Ok(()) => ("done", Vec::new()),
        Err(failure) => (
            "failed",
            vec![ImportJobErrorDto {
                lines: failure.rows.iter().map(|row| row + 2).collect(),
                message: failure.message,
                warning: false,
            }],
        ),
    };
    if let Err(err) = sqlx::query(
        "UPDATE koi_import \
         SET status = $1, finished_at = $2, errors = (errors::jsonb || $3::jsonb)::json \
         WHERE id = $4",
    )
    .bind(status)
    .bind(Utc::now().naive_utc())
    .bind(errors_json(&errors))
    .bind(&job.import_id)
    .execute(pool)
    .await
    {
        tracing::error!(import_id = %job.import_id, error = %err, "Failed to save the import result");
    }
}

fn errors_json(errors: &[ImportJobErrorDto]) -> serde_json::Value {
    serde_json::to_value(errors).unwrap_or_else(|_| serde_json::json!([]))
}

async fn refresh_cached_values(pool: &PgPool, owner_id: &str) -> Result<(), String> {
    let mut tx = pool.begin().await.map_err(|err| err.to_string())?;
    recompute_user_collections_cached_values(&mut tx, owner_id)
        .await
        .map_err(|err| err.detail)?;
    tx.commit().await.map_err(|err| err.to_string())
}

/// Imports the selected rows in batches. Batches before a failed one stay imported.
async fn import_rows(
    worker: &ImportWorker,
    job: &Arc<ImportJobMessage>,
) -> Result<(), ImportFailure> {
    let pool = &worker.pool;
    let collection: Option<(String, String)> = sqlx::query_as(
        "SELECT visibility, final_visibility FROM koi_collection WHERE id = $1 AND owner_id = $2",
    )
    .bind(&job.draft.collection_id)
    .bind(&job.draft.owner_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();
    let Some((visibility, final_visibility)) = collection else {
        return Err(ImportFailure {
            rows: Vec::new(),
            message: "Target collection not found.".to_string(),
        });
    };
    let collection = CollectionVisibility {
        own: visibility,
        effective: final_visibility,
    };

    let thumb_format: Option<String> =
        sqlx::query_scalar("SELECT value FROM koi_configuration WHERE label = 'thumbnails-format'")
            .fetch_optional(pool)
            .await
            .ok()
            .flatten()
            .flatten();

    for chunk in job.selected_rows.chunks(BATCH_SIZE) {
        let failure = |message: String| ImportFailure {
            rows: chunk.to_vec(),
            message,
        };

        // Checked for every batch, because the owner may be disabled while the import runs
        match is_user_enabled(pool, &job.draft.owner_id).await {
            Ok(true) => {}
            Ok(false) => return Err(failure("The account is disabled.".to_string())),
            Err(err) => return Err(failure(format!("Failed to check the account: {err}"))),
        }

        // Before the transaction, so that slow downloads do not keep it open
        let images = save_batch_images(
            &worker.uploads_dir,
            &worker.allowed_local_servers,
            job,
            thumb_format.as_deref(),
            chunk,
        )
        .await;

        if let Err(message) = import_batch(pool, job, &collection, chunk, &images).await {
            for image in images.saved.iter().flatten() {
                image.unlink(&worker.uploads_dir);
            }
            return Err(failure(message));
        }
    }
    Ok(())
}

/// The images of one batch that are on disk, but not in the database yet.
struct BatchImages {
    /// One entry for each row of the batch, in the same order.
    saved: Vec<Option<UploadedImagePaths>>,
    warnings: Vec<ImportJobErrorDto>,
}

/// Downloads or unpacks the images of a batch and saves them. An image that fails only adds a
/// warning, and its item is imported without it.
async fn save_batch_images(
    uploads_dir: &Path,
    allowed_local: &AllowedLocalServers,
    job: &Arc<ImportJobMessage>,
    thumb_format: Option<&str>,
    chunk: &[usize],
) -> BatchImages {
    // Loading runs in tasks of its own, so that downloads go on while an image is saved. At most
    // PARALLEL_IMAGE_DOWNLOADS images are in memory, including the one being saved
    let mut loading = futures_util::stream::iter(chunk.to_vec())
        .map(|row_idx| {
            let job = Arc::clone(job);
            let allowed_local = allowed_local.clone();
            tokio::spawn(async move { load_row_image(&allowed_local, &job, row_idx).await })
        })
        .buffered(PARALLEL_IMAGE_DOWNLOADS);

    let mut images = BatchImages {
        saved: Vec::with_capacity(chunk.len()),
        warnings: Vec::new(),
    };
    // Saved one after the other in row order. Each quota check sees the files saved before it, and
    // the first rows get the space that is left
    for &row_idx in chunk {
        let loaded = match loading.next().await {
            Some(Ok(loaded)) => loaded,
            _ => Err("the image could not be loaded".to_string()),
        };
        let result = match loaded {
            Ok(Some(image)) => save_image(uploads_dir, job, thumb_format, image)
                .await
                .map(Some),
            Ok(None) => Ok(None),
            Err(reason) => Err(reason),
        };
        images.saved.push(result.unwrap_or_else(|reason| {
            images.warnings.push(ImportJobErrorDto {
                lines: vec![row_idx + 2],
                message: format!("The image was not saved: {reason}"),
                warning: true,
            });
            None
        }));
    }
    images
}

struct RowImage {
    bytes: Vec<u8>,
    mime_type: Option<String>,
}

/// Gets the image of a row from its web address or from the uploaded archive.
async fn load_row_image(
    allowed_local: &AllowedLocalServers,
    job: &ImportJobMessage,
    row_idx: usize,
) -> Result<Option<RowImage>, String> {
    let Some((row, _)) = importable_row(job, row_idx) else {
        return Ok(None);
    };
    let cell = get_cell(row, job.draft.image_index);
    if cell.is_empty() {
        return Ok(None);
    }
    if is_url(cell) {
        let image = download_image(cell, IMAGE_DOWNLOAD_LIMITS, allowed_local)
            .await
            .map_err(|err| err.to_string())?;
        return Ok(Some(RowImage {
            bytes: image.bytes,
            mime_type: Some(image.mime_type.to_string()),
        }));
    }

    let entry = job.draft.archive_entries.get(cell);
    let Some((path, mime_type)) =
        entry.and_then(|entry| Some((entry.path.as_ref()?, entry.mime_type.clone())))
    else {
        return Err("it is not in the archive".to_string());
    };
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|_| "it could not be read from the archive".to_string())?;
    Ok(Some(RowImage { bytes, mime_type }))
}

async fn save_image(
    uploads_dir: &Path,
    job: &ImportJobMessage,
    thumb_format: Option<&str>,
    image: RowImage,
) -> Result<UploadedImagePaths, String> {
    let uploads_dir = uploads_dir.to_path_buf();
    let owner_id = job.draft.owner_id.clone();
    let disk_space_allowed = job.disk_space_allowed;
    let thumb_format = thumb_format.map(ToString::to_string);
    // Decoding and resizing are slow. This also turns a panic of the image decoder into an error
    tokio::task::spawn_blocking(move || {
        save_item_image(
            &uploads_dir,
            &owner_id,
            disk_space_allowed,
            &image.bytes,
            None,
            image.mime_type.as_deref(),
            thumb_format.as_deref(),
        )
    })
    .await
    .map_err(|_| "the image could not be processed".to_string())?
    .map_err(|err| err.detail)
}

/// The cells and the item name of a row, or `None` if the row cannot become an item.
fn importable_row(job: &ImportJobMessage, row_idx: usize) -> Option<(&[String], &str)> {
    let row = job.draft.rows.get(row_idx)?;
    let name = get_cell(row, job.draft.name_index);
    (!name.is_empty()).then_some((row.as_slice(), name))
}

struct CollectionVisibility {
    own: String,
    effective: String,
}

/// Creates the items of one batch and updates the progress, all in one transaction. An error
/// message means that nothing of the batch was stored.
async fn import_batch(
    pool: &PgPool,
    job: &ImportJobMessage,
    collection: &CollectionVisibility,
    chunk: &[usize],
    images: &BatchImages,
) -> Result<(), String> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|err| format!("Database transaction error: {err}"))?;

    let mut imported = 0i32;
    for (&row_idx, image) in chunk.iter().zip(&images.saved) {
        if let Some((row, name)) = importable_row(job, row_idx) {
            import_row(&mut tx, job, collection, row, name, image.as_ref()).await?;
            imported += 1;
        }
    }

    sqlx::query(
        "UPDATE koi_import \
         SET processed_rows = processed_rows + $1, imported_items = imported_items + $2, \
             errors = (errors::jsonb || $3::jsonb)::json \
         WHERE id = $4",
    )
    .bind(chunk.len() as i32)
    .bind(imported)
    .bind(errors_json(&images.warnings))
    .bind(&job.import_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| format!("Failed to update import progress: {err}"))?;

    tx.commit()
        .await
        .map_err(|err| format!("Failed to commit import batch: {err}"))
}

/// Creates one item with its custom fields and tags.
async fn import_row(
    tx: &mut Transaction<'_, Postgres>,
    job: &ImportJobMessage,
    collection: &CollectionVisibility,
    row: &[String],
    name: &str,
    image: Option<&UploadedImagePaths>,
) -> Result<(), String> {
    let quantity = get_cell(row, job.draft.quantity_index)
        .parse::<i32>()
        .ok()
        .filter(|&q| q >= 1)
        .unwrap_or(1);

    let vis_cell = get_cell(row, job.draft.visibility_index);
    let item_visibility = if vis_cell.is_empty() {
        collection.own.clone()
    } else {
        vis_cell.to_lowercase()
    };

    let item_final_visibility =
        compute_final_visibility(&item_visibility, Some(&collection.effective))
            .unwrap_or("private")
            .to_string();

    let item_id = Uuid::now_v7().to_string();
    let normalized_name = SearchNormalizer::normalize(name);
    let now = Utc::now().naive_utc();

    sqlx::query(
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
    .bind(image.map(|i| &i.image))
    .bind(image.and_then(|i| i.small_thumbnail.as_ref()))
    .bind(image.and_then(|i| i.large_thumbnail.as_ref()))
    .bind(&item_visibility)
    .bind(&collection.effective)
    .bind(&item_final_visibility)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(|err| format!("Failed to insert item '{name}': {err}"))?;

    log_create(tx, &job.draft.owner_id, &item_id, name, CLASS_ITEM)
        .await
        .map_err(|err| err.detail)?;

    // Collect tags from tags column and custom datum columns
    let mut item_tags = parse_tags(get_cell(row, job.draft.tags_index));

    for col_map in &job.draft.mapping {
        let field = convert_cell(col_map, row, &job.owner_currency);
        add_tags(&mut item_tags, field.tags);

        let datum_vis = if Visibility::from_str(&col_map.datum_visibility).is_ok() {
            col_map.datum_visibility.as_str()
        } else {
            "public"
        };
        let datum_final_vis =
            compute_final_visibility(datum_vis, Some(&item_final_visibility)).unwrap_or("private");
        let datum_id = Uuid::now_v7().to_string();

        sqlx::query(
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
        .bind(&field.value)
        .bind(&field.normalized_value)
        .bind(col_map.datum_position)
        .bind(&field.currency)
        .bind(datum_vis)
        .bind(&item_final_visibility)
        .bind(datum_final_vis)
        .bind(now)
        .execute(&mut **tx)
        .await
        .map_err(|err| format!("Failed to insert datum '{}': {err}", col_map.datum_label))?;
    }

    for tag_label in &item_tags {
        let tag_id = find_or_create_tag(tx, &job.draft.owner_id, tag_label, now).await?;
        sqlx::query(
            "INSERT INTO koi_item_tag (item_id, tag_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
        )
        .bind(&item_id)
        .bind(&tag_id)
        .execute(&mut **tx)
        .await
        .map_err(|err| format!("Failed to attach tag '{tag_label}': {err}"))?;
    }
    Ok(())
}

/// Returns the ID of the owner's tag with this label.
async fn find_or_create_tag(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
    label: &str,
    now: NaiveDateTime,
) -> Result<String, String> {
    let existing_tag_id: Option<String> =
        sqlx::query_scalar("SELECT id FROM koi_tag WHERE owner_id = $1 AND label = $2 LIMIT 1")
            .bind(owner_id)
            .bind(label)
            .fetch_optional(&mut **tx)
            .await
            .ok()
            .flatten();
    if let Some(id) = existing_tag_id {
        return Ok(id.trim().to_string());
    }

    let dc_id = Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO koi_display_configuration ( \
            id, owner_id, display_mode, sorting_direction, \
            show_visibility, show_actions, show_number_of_children, \
            show_number_of_items, show_item_quantities, columns, created_at \
         ) VALUES ($1, $2, 'grid', 'ASC', TRUE, TRUE, TRUE, TRUE, FALSE, '[]'::json, $3)",
    )
    .bind(&dc_id)
    .bind(owner_id)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(|err| format!("Failed to create tag display config: {err}"))?;

    let tag_id = Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO koi_tag ( \
            id, owner_id, category_id, items_display_configuration_id, \
            label, normalized_label, description, image, image_small_thumbnail, \
            seen_counter, visibility, created_at \
         ) VALUES ($1, $2, NULL, $3, $4, $5, NULL, NULL, NULL, 0, 'public', $6)",
    )
    .bind(&tag_id)
    .bind(owner_id)
    .bind(&dc_id)
    .bind(label)
    .bind(SearchNormalizer::normalize(label))
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(|err| format!("Failed to create tag '{label}': {err}"))?;

    log_create(tx, owner_id, &tag_id, label, CLASS_TAG)
        .await
        .map_err(|err| err.detail)?;
    Ok(tag_id)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::SystemTime;

    use axum::{routing, Router};
    use tempfile::tempdir;

    use super::*;
    use crate::services::test_support::{png, serve};
    use crate::services::upload::user_used_disk_space;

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
    fn only_web_addresses_are_previewed() {
        let draft = sample_draft(
            "name,image\n\
             a,http://example.com/a.png\n\
             b,HTTPS://example.com/b.png\n\
             c,//example.com/c.png\n\
             d,ftp://example.com/d.png\n\
             e,javascript://example.com/%0Aalert(1)\n\
             f,file:///etc/passwd\n",
        );
        let previews: Vec<Option<String>> =
            build_preview_rows(&draft, "public", "EUR", &HashSet::new())
                .into_iter()
                .map(|row| row.image_preview_url)
                .collect();
        assert_eq!(
            previews,
            [
                Some("http://example.com/a.png".to_string()),
                Some("HTTPS://example.com/b.png".to_string()),
                Some("//example.com/c.png".to_string()),
                None,
                None,
                None,
            ]
        );
    }

    #[test]
    fn mapping_rejects_types_that_cannot_be_imported() {
        let mapping = |datum_type: &str| {
            let mut mapping = sample_draft("name,Authors,Year\nDune,Frank Herbert,1965\n").mapping;
            mapping[1].datum_type = datum_type.to_string();
            mapping
        };
        for datum_type in ["text", "markdown", "list", "checkbox"] {
            assert!(validate_mapping_types(&mapping(datum_type)).is_ok());
        }
        for datum_type in ["choice-list", "image", "", "unknown"] {
            let violations = validate_mapping_types(&mapping(datum_type))
                .unwrap_err()
                .violations
                .unwrap();
            assert_eq!(violations.len(), 1);
            assert_eq!(violations[0].property_path, "mapping[1].datumType");
        }
    }

    #[test]
    fn cleanup_keeps_the_files_of_queued_and_running_imports() {
        let root = tempdir().unwrap();
        let store = Arc::new(ImportDraftStore::new());
        let old = SystemTime::now() - DRAFT_TTL * 2;
        for id in ["draft-1", "forgotten"] {
            let dir = root.path().join(id);
            fs::create_dir(&dir).unwrap();
            fs::File::open(&dir).unwrap().set_modified(old).unwrap();
        }
        store.insert(sample_draft("name\nDune\n"));
        let taken = store.take("draft-1", "user-1", "col-1").unwrap();

        assert_eq!(store.cleanup_expired(root.path()), 1);
        assert!(root.path().join("draft-1").exists());
        assert!(!root.path().join("forgotten").exists());

        taken.keep();
        assert_eq!(store.cleanup_expired(root.path()), 0);
        store.finish_import("draft-1");
        assert_eq!(store.cleanup_expired(root.path()), 1);
        assert!(!root.path().join("draft-1").exists());
    }

    #[test]
    fn a_draft_is_taken_once_and_only_by_its_owner() {
        let store = Arc::new(ImportDraftStore::new());
        store.insert(sample_draft("name\nDune\n"));
        let take = || store.take("draft-1", "user-1", "col-1");
        let is_there = || store.get("draft-1", "user-1", "col-1").is_some();

        assert!(store.take("draft-1", "somebody-else", "col-1").is_none());
        assert!(store.take("draft-1", "user-1", "another").is_none());
        assert!(is_there());

        let taken = take().unwrap();
        assert!(take().is_none());
        assert!(!is_there());
        drop(taken);
        assert!(is_there());

        take().unwrap().keep();
        assert!(take().is_none());
        assert!(!is_there());
    }

    #[test]
    fn a_draft_that_expires_while_taken_is_cleaned_up_after_its_return() {
        let root = tempdir().unwrap();
        let store = Arc::new(ImportDraftStore::new());
        let mut draft = sample_draft("name\nDune\n");
        draft.temp_dir = root.path().join("draft-1");
        fs::create_dir(&draft.temp_dir).unwrap();
        store.insert(draft);

        let mut taken = store.take("draft-1", "user-1", "col-1").unwrap();
        taken.draft.as_mut().unwrap().created_at = Instant::now().checked_sub(DRAFT_TTL).unwrap();
        assert_eq!(store.cleanup_expired(root.path()), 0);
        assert!(root.path().join("draft-1").exists());

        drop(taken);
        assert!(store.take("draft-1", "user-1", "col-1").is_none());
        assert_eq!(store.cleanup_expired(root.path()), 1);
        assert!(!root.path().join("draft-1").exists());
    }

    fn sample_job(csv: &str, disk_space_allowed: i64) -> Arc<ImportJobMessage> {
        let draft = sample_draft(csv);
        Arc::new(ImportJobMessage {
            import_id: "import-1".to_string(),
            selected_rows: (0..draft.rows.len()).collect(),
            draft,
            owner_currency: "EUR".to_string(),
            disk_space_allowed,
        })
    }

    #[tokio::test]
    async fn failed_images_become_warnings_without_the_address() {
        let router = Router::new()
            .route("/good", routing::get(|| async { png(4, 4) }))
            .route("/text", routing::get(|| async { "secret" }));
        let server = serve(router).await;
        let uploads = tempdir().unwrap();
        let job = sample_job(
            &format!(
                "name,image\n\
                 a,http://{server}/good?token=secret\n\
                 b,http://{server}/text?token=secret\n\
                 c,\n\
                 d,http://localhost:1/?token=secret\n\
                 e,lost.png\n\
                 ,http://{server}/good\n"
            ),
            1_000_000,
        );

        let images = save_batch_images(
            uploads.path(),
            &AllowedLocalServers::parse(&server),
            &job,
            None,
            &job.selected_rows,
        )
        .await;

        let saved: Vec<bool> = images.saved.iter().map(Option::is_some).collect();
        assert_eq!(saved, [true, false, false, false, false, false]);
        let warnings: Vec<(&[usize], &str)> = images
            .warnings
            .iter()
            .map(|w| (w.lines.as_slice(), w.message.as_str()))
            .collect();
        assert_eq!(
            warnings,
            [
                (
                    &[3][..],
                    "The image was not saved: the file is not a supported image"
                ),
                (&[5], "The image was not saved: this URL cannot be reached"),
                (&[6], "The image was not saved: it is not in the archive"),
            ]
        );
        assert!(images.warnings.iter().all(|w| w.warning));

        let image = images.saved[0].as_ref().unwrap();
        assert!(image.image.ends_with(".png"));
        image.unlink(uploads.path());
        assert_eq!(user_used_disk_space(uploads.path(), "user-1"), 0);
    }

    #[tokio::test]
    async fn downloads_run_four_at_a_time_and_respect_the_quota_together() {
        static ACTIVE: AtomicUsize = AtomicUsize::new(0);
        static MOST_ACTIVE: AtomicUsize = AtomicUsize::new(0);
        let router = Router::new().route(
            "/",
            routing::get(|| async {
                let active = ACTIVE.fetch_add(1, Ordering::SeqCst) + 1;
                MOST_ACTIVE.fetch_max(active, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(100)).await;
                ACTIVE.fetch_sub(1, Ordering::SeqCst);
                png(4, 4)
            }),
        );
        let server = serve(router).await;
        let uploads = tempdir().unwrap();
        let rows = format!("item,http://{server}/\n").repeat(10);
        // Room for exactly three images
        let quota = png(4, 4).len() as i64 * 3;
        let job = sample_job(&format!("name,image\n{rows}"), quota);

        let images = save_batch_images(
            uploads.path(),
            &AllowedLocalServers::parse(&server),
            &job,
            None,
            &job.selected_rows,
        )
        .await;

        assert_eq!(MOST_ACTIVE.load(Ordering::SeqCst), PARALLEL_IMAGE_DOWNLOADS);
        assert_eq!(images.saved.iter().flatten().count(), 3);
        assert_eq!(images.warnings.len(), 7);
        assert_eq!(user_used_disk_space(uploads.path(), "user-1"), quota as u64);
    }

    #[tokio::test]
    async fn the_quota_goes_to_the_first_rows_even_if_their_server_is_slow() {
        let router = Router::new()
            .route(
                "/slow",
                routing::get(|| async {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    png(4, 4)
                }),
            )
            .route("/fast", routing::get(|| async { png(4, 4) }));
        let server = serve(router).await;
        let uploads = tempdir().unwrap();
        // Room for exactly one image
        let job = sample_job(
            &format!("name,image\na,http://{server}/slow\nb,http://{server}/fast\n"),
            png(4, 4).len() as i64,
        );

        let images = save_batch_images(
            uploads.path(),
            &AllowedLocalServers::parse(&server),
            &job,
            None,
            &job.selected_rows,
        )
        .await;

        let saved: Vec<bool> = images.saved.iter().map(Option::is_some).collect();
        assert_eq!(saved, [true, false]);
        assert_eq!(images.warnings.len(), 1);
        assert_eq!(images.warnings[0].lines, [3]);
    }

    #[test]
    fn list_cells_become_lists_and_tags() {
        let mut draft = sample_draft(
            "name,tags,Authors\n\
             a,Ann,\"Ann, Bób\"\n\
             b,,\"[\"\"Herbert, F.\"\", \"\"Ann\"\"]\"\n\
             c,,\n",
        );
        draft.mapping[0].datum_type = "list".to_string();
        draft.mapping[0].create_corresponding_tags = true;
        assert!(validate_draft(&draft).is_empty());

        let normalized: Vec<Option<String>> = draft
            .rows
            .iter()
            .map(|row| convert_cell(&draft.mapping[0], row, "EUR").normalized_value)
            .collect();
        assert_eq!(
            normalized,
            [
                Some(r#"["ann","bob"]"#.to_string()),
                Some(r#"["herbert, f.","ann"]"#.to_string()),
                None
            ]
        );

        let rows = build_preview_rows(&draft, "public", "EUR", &HashSet::new());
        let values: Vec<Option<&str>> = rows.iter().map(|r| r.data[0].value.as_deref()).collect();
        assert_eq!(
            values,
            [
                Some(r#"["Ann","Bób"]"#),
                Some(r#"["Herbert, F.","Ann"]"#),
                None
            ]
        );
        assert_eq!(rows[0].tags, ["Ann", "Bób"]);
        assert_eq!(rows[1].tags, ["Herbert, F.", "Ann"]);
        assert!(rows[2].tags.is_empty());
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
