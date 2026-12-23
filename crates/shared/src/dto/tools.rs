use serde::{Deserialize, Serialize};

/// Printable list export payload (`GET /api/exports/printable-list`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintableListDto {
    pub collections: Vec<PrintableCollectionDto>,
    pub total_collections: i64,
    pub total_items: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintableCollectionDto {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub items: Vec<PrintableItemDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintableItemDto {
    pub id: String,
    pub name: String,
    pub quantity: i32,
    pub visibility: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Custom datum column mapping inside an import draft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportColumnMapping {
    pub column_index: usize,
    pub datum_type: String,
    pub datum_label: String,
    pub datum_visibility: String,
    pub datum_position: i32,
    #[serde(default)]
    pub create_corresponding_tags: bool,
}

/// Status of an image file extracted from an optional import ZIP archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportArchiveEntryDto {
    pub name: String,
    pub valid: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Import draft state returned after CSV (+ optional images ZIP) upload or mapping fetch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportDraftDto {
    pub id: String,
    pub collection_id: String,
    pub filename: String,
    pub headers: Vec<String>,
    pub row_count: usize,
    #[serde(default)]
    pub name_index: Option<usize>,
    #[serde(default)]
    pub quantity_index: Option<usize>,
    #[serde(default)]
    pub image_index: Option<usize>,
    #[serde(default)]
    pub tags_index: Option<usize>,
    #[serde(default)]
    pub visibility_index: Option<usize>,
    #[serde(default)]
    pub mapping: Vec<ImportColumnMapping>,
    #[serde(default)]
    pub archive_entries: Vec<ImportArchiveEntryDto>,
}

/// Request payload for `PUT /api/collections/{id}/imports/{draftId}/mapping`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportMappingRequest {
    #[serde(default)]
    pub name_index: Option<usize>,
    #[serde(default)]
    pub quantity_index: Option<usize>,
    #[serde(default)]
    pub image_index: Option<usize>,
    #[serde(default)]
    pub tags_index: Option<usize>,
    #[serde(default)]
    pub visibility_index: Option<usize>,
    #[serde(default)]
    pub mapping: Vec<ImportColumnMapping>,
}

/// Validation issue on a CSV row/column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportValidationErrorDto {
    pub line: usize,
    pub column: String,
    pub value: String,
    pub message: String,
}

/// Preview datum entry for a single import row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreviewDatumDto {
    pub label: String,
    pub datum_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
}

/// Preview of a single item that would be created by the import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreviewRowDto {
    pub row_index: usize,
    pub line: usize,
    pub name: String,
    pub quantity: i32,
    pub visibility: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_preview_url: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub data: Vec<ImportPreviewDatumDto>,
    pub is_duplicate: bool,
}

/// Response payload for `GET /api/collections/{id}/imports/{draftId}/preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreviewDto {
    pub draft_id: String,
    pub collection_id: String,
    pub filename: String,
    #[serde(default)]
    pub errors: Vec<ImportValidationErrorDto>,
    #[serde(default)]
    pub rows: Vec<ImportPreviewRowDto>,
    #[serde(default)]
    pub duplicate_row_indices: Vec<usize>,
}

/// Request payload for `POST /api/collections/{id}/imports/{draftId}/execute`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportExecuteRequest {
    pub selected_rows: Vec<usize>,
}

/// Batch error or warning recorded inside `koi_import.errors`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportJobErrorDto {
    #[serde(default)]
    pub lines: Vec<usize>,
    pub message: String,
    /// The rows were imported, but something in them was left out. Legacy PHP ignores this field.
    #[serde(default)]
    pub warning: bool,
}

/// Import job status DTO matching `koi_import`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportJobDto {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection_title: Option<String>,
    pub filename: String,
    pub status: String,
    pub total_rows: i32,
    pub processed_rows: i32,
    pub imported_items: i32,
    #[serde(default)]
    pub errors: Vec<ImportJobErrorDto>,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
}
