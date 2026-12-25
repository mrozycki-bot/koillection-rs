use std::collections::{HashMap, HashSet};

use axum::extract::{Path, Query, RawQuery, State};
use axum::response::Response;
use axum::Json;
use chrono::Utc;
use http::StatusCode;
use koillection_shared::{
    extract_id_from_iri, inventory_iri, ConstraintViolation, InventoryCheckRequest,
    InventoryCollectionSnapshot, InventoryCreateRequest, InventoryItemSnapshot,
};
use sqlx::types::Json as SqlxJson;
use uuid::Uuid;

use crate::api::content_negotiation::{
    collection_response, item_response, PageMeta, PaginationParams, ResponseFormat,
};
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::inventory::InventoryRow;
use crate::services::logging::{log_create, log_delete, CLASS_INVENTORY};
use crate::state::AppState;

pub const INVENTORY_SELECT_COLUMNS: &str = "id, owner_id, name, content, created_at, updated_at";

/// Minimal collection record used by pure snapshot builder.
#[derive(Debug, Clone)]
pub struct SnapshotCollectionInput {
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
}

/// Minimal item record used by pure snapshot builder.
#[derive(Debug, Clone)]
pub struct SnapshotItemInput {
    pub id: String,
    pub collection_id: String,
    pub name: String,
}

/// Builds the nested `koi_inventory.content` JSON snapshot matching Legacy PHP `InventoryHandler::buildInventory`.
pub fn build_inventory_snapshot(
    collections: &[SnapshotCollectionInput],
    items: &[SnapshotItemInput],
    selected_collection_ids: &HashSet<String>,
) -> Vec<InventoryCollectionSnapshot> {
    let mut children_by_parent: HashMap<Option<String>, Vec<&SnapshotCollectionInput>> =
        HashMap::new();
    for col in collections {
        children_by_parent
            .entry(col.parent_id.clone())
            .or_default()
            .push(col);
    }

    let mut items_by_collection: HashMap<String, Vec<&SnapshotItemInput>> = HashMap::new();
    for item in items {
        items_by_collection
            .entry(item.collection_id.clone())
            .or_default()
            .push(item);
    }

    let mut content = Vec::new();
    if let Some(roots) = children_by_parent.get(&None) {
        for root in roots {
            if let Some(node) = build_collection_node(
                root,
                &children_by_parent,
                &items_by_collection,
                selected_collection_ids,
                &mut HashSet::new(),
            ) {
                content.push(node);
            }
        }
    }

    recompute_checked_counts(&mut content);
    content
}

fn build_collection_node(
    col: &SnapshotCollectionInput,
    children_by_parent: &HashMap<Option<String>, Vec<&SnapshotCollectionInput>>,
    items_by_collection: &HashMap<String, Vec<&SnapshotItemInput>>,
    selected_ids: &HashSet<String>,
    visited: &mut HashSet<String>,
) -> Option<InventoryCollectionSnapshot> {
    if !visited.insert(col.id.clone()) {
        return None;
    }

    let mut node: Option<InventoryCollectionSnapshot> = if selected_ids.contains(&col.id) {
        let mut item_snaps = Vec::new();
        if let Some(col_items) = items_by_collection.get(&col.id) {
            for item in col_items {
                item_snaps.push(InventoryItemSnapshot {
                    id: item.id.clone(),
                    name: item.name.clone(),
                    checked: false,
                });
            }
        }
        let total_items = item_snaps.len() as u64;
        Some(InventoryCollectionSnapshot {
            id: col.id.clone(),
            title: col.title.clone(),
            children: Vec::new(),
            items: item_snaps,
            total_items,
            total_checked_items: 0,
        })
    } else {
        None
    };

    if let Some(children) = children_by_parent.get(&Some(col.id.clone())) {
        for child in children {
            if let Some(child_node) = build_collection_node(
                child,
                children_by_parent,
                items_by_collection,
                selected_ids,
                visited,
            ) {
                let target = node.get_or_insert_with(|| InventoryCollectionSnapshot {
                    id: col.id.clone(),
                    title: col.title.clone(),
                    children: Vec::new(),
                    items: Vec::new(),
                    total_items: 0,
                    total_checked_items: 0,
                });
                target.total_items += child_node.total_items;
                target.children.push(child_node);
            }
        }
    }

    node
}

/// Updates the `checked` flag of an item inside an inventory snapshot and recomputes all
/// `totalCheckedItems` counts recursively. Returns `true` if the item was found.
pub fn toggle_inventory_item(
    content: &mut [InventoryCollectionSnapshot],
    item_id: &str,
    checked: bool,
) -> bool {
    let mut found = false;
    for col in content.iter_mut() {
        if toggle_in_collection(col, item_id, checked) {
            found = true;
        }
    }
    if found {
        recompute_checked_counts(content);
    }
    found
}

fn toggle_in_collection(
    col: &mut InventoryCollectionSnapshot,
    item_id: &str,
    checked: bool,
) -> bool {
    let mut found = false;
    for item in &mut col.items {
        if item.id == item_id {
            item.checked = checked;
            found = true;
        }
    }
    for child in &mut col.children {
        if toggle_in_collection(child, item_id, checked) {
            found = true;
        }
    }
    found
}

fn recompute_checked_counts(content: &mut [InventoryCollectionSnapshot]) {
    for col in content.iter_mut() {
        recompute_node_checked(col);
    }
}

fn recompute_node_checked(col: &mut InventoryCollectionSnapshot) -> u64 {
    let mut checked_count = col.items.iter().filter(|i| i.checked).count() as u64;
    for child in &mut col.children {
        checked_count += recompute_node_checked(child);
    }
    col.total_checked_items = checked_count;
    checked_count
}

/// `GET /api/inventories`
pub async fn list_inventories(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Query(pagination): Query<PaginationParams>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();

    let total: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM koi_inventory WHERE owner_id = $1")
            .bind(&owner_id)
            .fetch_one(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let rows: Vec<InventoryRow> = sqlx::query_as(&format!(
        "SELECT {INVENTORY_SELECT_COLUMNS} FROM koi_inventory WHERE owner_id = $1 \
         ORDER BY created_at DESC, id DESC LIMIT $2 OFFSET $3"
    ))
    .bind(&owner_id)
    .bind(pagination.items_per_page() as i64)
    .bind(pagination.offset() as i64)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos = rows.iter().map(InventoryRow::to_dto).collect();
    Ok(collection_response(
        format,
        "Inventory",
        "/api/inventories",
        dtos,
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: total.max(0) as u64,
            query: raw_query.as_deref(),
        },
        |inv| inventory_iri(&inv.id),
    ))
}

/// `POST /api/inventories` (SPA endpoint creating an inventory snapshot from selected collections)
pub async fn create_inventory(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Json(payload): Json<InventoryCreateRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::unprocessable(
            "name: This value should not be blank.",
            vec![ConstraintViolation {
                property_path: "name".to_string(),
                message: "This value should not be blank.".to_string(),
                code: None,
            }],
        ));
    }

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let col_rows: Vec<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT id, parent_id, title FROM koi_collection WHERE owner_id = $1 ORDER BY title COLLATE koi_natural ASC, id ASC",
    )
    .bind(&owner_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let item_rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT id, collection_id, name FROM koi_item WHERE owner_id = $1 ORDER BY name COLLATE koi_natural ASC, id ASC",
    )
    .bind(&owner_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let collections: Vec<SnapshotCollectionInput> = col_rows
        .into_iter()
        .map(|(id, parent_id, title)| SnapshotCollectionInput {
            id: id.trim().to_string(),
            parent_id: parent_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
            title,
        })
        .collect();

    let items: Vec<SnapshotItemInput> = item_rows
        .into_iter()
        .map(|(id, collection_id, name)| SnapshotItemInput {
            id: id.trim().to_string(),
            collection_id: collection_id.trim().to_string(),
            name,
        })
        .collect();

    let include_all = payload.collection_ids.is_empty()
        || payload
            .collection_ids
            .iter()
            .any(|id| id.trim().eq_ignore_ascii_case("all"));

    let selected_ids: HashSet<String> = if include_all {
        collections.iter().map(|c| c.id.clone()).collect()
    } else {
        payload
            .collection_ids
            .iter()
            .map(|raw| extract_id_from_iri(raw.trim()).to_string())
            .filter(|s| !s.is_empty())
            .collect()
    };

    let content = build_inventory_snapshot(&collections, &items, &selected_ids);
    let id = Uuid::now_v7().to_string();
    let now = Utc::now().naive_utc();

    let row = sqlx::query_as::<_, InventoryRow>(&format!(
        "INSERT INTO koi_inventory (id, owner_id, name, content, created_at) \
         VALUES ($1, $2, $3, $4, $5) RETURNING {INVENTORY_SELECT_COLUMNS}"
    ))
    .bind(&id)
    .bind(&owner_id)
    .bind(&name)
    .bind(SqlxJson(&content))
    .bind(now)
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Failed to create inventory: {err}")))?;

    log_create(&mut tx, &owner_id, &id, &name, CLASS_INVENTORY).await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    let dto = row.to_dto();
    let iri = inventory_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::CREATED,
        "Inventory",
        &iri,
        &dto,
    ))
}

/// `GET /api/inventories/{id}`
pub async fn get_inventory(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let row = sqlx::query_as::<_, InventoryRow>(&format!(
        "SELECT {INVENTORY_SELECT_COLUMNS} FROM koi_inventory WHERE id = $1 AND owner_id = $2"
    ))
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let dto = row.to_dto();
    let iri = inventory_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::OK,
        "Inventory",
        &iri,
        &dto,
    ))
}

/// `DELETE /api/inventories/{id}`
pub async fn delete_inventory(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    let existing = sqlx::query_as::<_, InventoryRow>(&format!(
        "SELECT {INVENTORY_SELECT_COLUMNS} FROM koi_inventory WHERE id = $1 AND owner_id = $2"
    ))
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    sqlx::query("DELETE FROM koi_inventory WHERE id = $1 AND owner_id = $2")
        .bind(&trimmed_id)
        .bind(&owner_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to delete inventory: {err}")))?;

    log_delete(
        &mut tx,
        &owner_id,
        &trimmed_id,
        &existing.name,
        CLASS_INVENTORY,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/inventories/{id}/check` (SPA action toggling checked state of an item in snapshot)
pub async fn check_inventory_item(
    State(state): State<AppState>,
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
    Json(payload): Json<InventoryCheckRequest>,
) -> Result<Response, ApiError> {
    let owner_id = auth.user.id.trim().to_string();
    let trimmed_id = id.trim().to_string();
    let target_item_id = payload.item_id.trim().to_string();

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to start transaction: {err}")))?;

    // Locked, because the whole list is written back and would undo a check saved in the meantime
    let existing = sqlx::query_as::<_, InventoryRow>(&format!(
        "SELECT {INVENTORY_SELECT_COLUMNS} FROM koi_inventory WHERE id = $1 AND owner_id = $2 \
         FOR UPDATE"
    ))
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let mut content = existing.content.0;
    if !toggle_inventory_item(&mut content, &target_item_id, payload.checked) {
        return Err(ApiError::not_found("Item not found in inventory"));
    }

    let now = Utc::now().naive_utc();
    let updated = sqlx::query_as::<_, InventoryRow>(&format!(
        "UPDATE koi_inventory SET content = $1, updated_at = $2 \
         WHERE id = $3 AND owner_id = $4 RETURNING {INVENTORY_SELECT_COLUMNS}"
    ))
    .bind(SqlxJson(&content))
    .bind(now)
    .bind(&trimmed_id)
    .bind(&owner_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Failed to update inventory: {err}")))?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Failed to commit transaction: {err}")))?;

    let dto = updated.to_dto();
    let iri = inventory_iri(&dto.id);
    Ok(item_response(
        format,
        StatusCode::OK,
        "Inventory",
        &iri,
        &dto,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_nested_snapshot_and_toggles_checked_counts() {
        let collections = vec![
            SnapshotCollectionInput {
                id: "c1".to_string(),
                parent_id: None,
                title: "Games".to_string(),
            },
            SnapshotCollectionInput {
                id: "c2".to_string(),
                parent_id: Some("c1".to_string()),
                title: "Board Games".to_string(),
            },
            SnapshotCollectionInput {
                id: "c3".to_string(),
                parent_id: None,
                title: "Books".to_string(),
            },
        ];
        let items = vec![
            SnapshotItemInput {
                id: "i1".to_string(),
                collection_id: "c1".to_string(),
                name: "Zelda".to_string(),
            },
            SnapshotItemInput {
                id: "i2".to_string(),
                collection_id: "c2".to_string(),
                name: "Catan".to_string(),
            },
            SnapshotItemInput {
                id: "i3".to_string(),
                collection_id: "c3".to_string(),
                name: "Dune".to_string(),
            },
        ];

        // Select only c2 (child of c1): c1 should appear as wrapper without i1, c2 with i2
        let mut only_c2 = HashSet::new();
        only_c2.insert("c2".to_string());
        let mut snap = build_inventory_snapshot(&collections, &items, &only_c2);
        assert_eq!(snap.len(), 1);
        assert_eq!(snap[0].id, "c1");
        assert!(snap[0].items.is_empty());
        assert_eq!(snap[0].total_items, 1);
        assert_eq!(snap[0].total_checked_items, 0);
        assert_eq!(snap[0].children.len(), 1);
        assert_eq!(snap[0].children[0].id, "c2");
        assert_eq!(snap[0].children[0].items[0].name, "Catan");

        // Toggle i2 -> checked = true
        assert!(toggle_inventory_item(&mut snap, "i2", true));
        assert_eq!(snap[0].total_checked_items, 1);
        assert_eq!(snap[0].children[0].total_checked_items, 1);
        assert!(snap[0].children[0].items[0].checked);

        // Toggle missing item returns false
        assert!(!toggle_inventory_item(&mut snap, "missing", true));

        // Toggle i2 -> checked = false
        assert!(toggle_inventory_item(&mut snap, "i2", false));
        assert_eq!(snap[0].total_checked_items, 0);
        assert_eq!(snap[0].children[0].total_checked_items, 0);
    }
}
