//! The field values that lists of items and collections show in their columns.

use std::collections::HashMap;

use koillection_shared::{CollectionDto, ColumnValueDto, DatumType, ItemDto};
use sqlx::PgPool;

use crate::api::error::ApiError;

/// An entry of a list that can have columns.
pub trait ListEntry {
    /// Column of `koi_datum` that refers to the entry.
    const PARENT_ID: &'static str;

    fn id(&self) -> &str;
    fn values(&self) -> &[ColumnValueDto];
    fn set_values(&mut self, values: Vec<ColumnValueDto>);
}

impl ListEntry for ItemDto {
    const PARENT_ID: &'static str = "item_id";

    fn id(&self) -> &str {
        &self.id
    }

    fn values(&self) -> &[ColumnValueDto] {
        self.column_values.as_deref().unwrap_or_default()
    }

    fn set_values(&mut self, values: Vec<ColumnValueDto>) {
        self.column_values = Some(values);
    }
}

impl ListEntry for CollectionDto {
    const PARENT_ID: &'static str = "collection_id";

    fn id(&self) -> &str {
        &self.id
    }

    fn values(&self) -> &[ColumnValueDto] {
        self.column_values.as_deref().unwrap_or_default()
    }

    fn set_values(&mut self, values: Vec<ColumnValueDto>) {
        self.column_values = Some(values);
    }
}

#[derive(sqlx::FromRow)]
struct ColumnValueRow {
    parent_id: String,
    label: String,
    #[sqlx(rename = "type")]
    datum_type: String,
    value: Option<String>,
    currency: Option<String>,
    file: Option<String>,
    original_filename: Option<String>,
}

/// Adds the values of `columns` to the entries, with one query for all of them. Of several fields
/// with the same name, the first one counts.
///
/// `visibilities` limits the fields to those that a visitor may see; `None` is for the owner.
pub async fn add_column_values<T: ListEntry>(
    pool: &PgPool,
    owner_id: &str,
    entries: &mut [T],
    columns: &[String],
    visibilities: Option<&[String]>,
) -> Result<(), ApiError> {
    // PostgreSQL rejects texts with this character
    let columns: Vec<&str> = columns
        .iter()
        .map(String::as_str)
        .filter(|name| !name.contains('\0'))
        .collect();
    if columns.is_empty() || entries.is_empty() {
        return Ok(());
    }
    let ids: Vec<&str> = entries.iter().map(ListEntry::id).collect();
    let parent = T::PARENT_ID;
    // The type of the ids matters: with `text[]` the index could not be used
    let rows: Vec<ColumnValueRow> = sqlx::query_as(&format!(
        "SELECT DISTINCT ON ({parent}, label) {parent} AS parent_id, label, type, value, \
                currency, file, original_filename \
         FROM koi_datum \
         WHERE {parent} = ANY($1::bpchar[]) AND owner_id = $2 AND label = ANY($3) \
           AND type = ANY($4) AND ($5::text[] IS NULL OR final_visibility = ANY($5)) \
         ORDER BY {parent}, label, position ASC NULLS LAST, id ASC"
    ))
    .bind(&ids)
    .bind(owner_id)
    .bind(&columns)
    .bind(DatumType::AVAILABLE_AS_COLUMN.as_slice())
    .bind(visibilities)
    .fetch_all(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut by_entry: HashMap<String, Vec<ColumnValueDto>> = HashMap::new();
    for row in rows {
        by_entry
            .entry(row.parent_id)
            .or_default()
            .push(ColumnValueDto {
                label: row.label,
                datum_type: row.datum_type,
                value: row.value,
                currency: row.currency,
                file: row.file,
                original_filename: row.original_filename,
            });
    }
    for entry in entries {
        let values = by_entry.remove(entry.id()).unwrap_or_default();
        entry.set_values(values);
    }
    Ok(())
}

/// The columns for which at least one of the entries has a field. The name of any other column could
/// tell a visitor about a private field.
pub fn columns_in_use<T: ListEntry>(columns: &[String], entries: &[T]) -> Vec<String> {
    let in_use = |name: &&String| {
        entries
            .iter()
            .flat_map(ListEntry::values)
            .any(|value| value.label == **name)
    };
    columns.iter().filter(in_use).cloned().collect()
}

/// Names of all fields that the items of a collection could show in columns.
pub async fn available_item_columns(
    pool: &PgPool,
    owner_id: &str,
    collection_id: &str,
) -> Result<Vec<String>, ApiError> {
    let items = "koi_item e ON e.id = d.item_id AND e.collection_id = $3::bpchar";
    available_columns(pool, owner_id, items, Some(collection_id)).await
}

/// The same for the subcollections of a collection, or for the root collections.
pub async fn available_collection_columns(
    pool: &PgPool,
    owner_id: &str,
    parent_id: Option<&str>,
) -> Result<Vec<String>, ApiError> {
    let collections = "koi_collection e \
        ON e.id = d.collection_id AND e.parent_id IS NOT DISTINCT FROM $3::bpchar";
    available_columns(pool, owner_id, collections, parent_id).await
}

async fn available_columns(
    pool: &PgPool,
    owner_id: &str,
    entries: &str,
    parent_id: Option<&str>,
) -> Result<Vec<String>, ApiError> {
    sqlx::query_scalar(&format!(
        "SELECT d.label FROM koi_datum d INNER JOIN {entries} \
         WHERE d.owner_id = $1 AND d.type = ANY($2) AND d.label != '' \
         GROUP BY d.label ORDER BY LOWER(d.label), d.label"
    ))
    .bind(owner_id)
    .bind(DatumType::AVAILABLE_AS_COLUMN.as_slice())
    .bind(parent_id)
    .fetch_all(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))
}
