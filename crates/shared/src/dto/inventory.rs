use serde::{Deserialize, Serialize};

/// Snapshot of an individual item inside `koi_inventory.content` (matches Legacy PHP `InventoryHandler`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InventoryItemSnapshot {
    pub id: String,
    pub name: String,
    pub checked: bool,
}

/// Snapshot of a collection node inside `koi_inventory.content` (matches Legacy PHP `InventoryHandler`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InventoryCollectionSnapshot {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub children: Vec<InventoryCollectionSnapshot>,
    #[serde(default)]
    pub items: Vec<InventoryItemSnapshot>,
    #[serde(default)]
    pub total_items: u64,
    #[serde(default)]
    pub total_checked_items: u64,
}

/// Legacy API Platform `/api/inventories` representation (`inventory:read` group).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InventoryDto {
    pub id: String,
    pub name: String,
    pub content: Vec<InventoryCollectionSnapshot>,
    pub owner: String,
    pub created_at: String,
    pub updated_at: Option<String>,
}

/// SPA request for creating an inventory snapshot from selected collections.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryCreateRequest {
    pub name: String,
    /// Collection IDs to include. If empty or containing `"all"`, includes all user collections.
    #[serde(default)]
    pub collection_ids: Vec<String>,
}

/// SPA request for checking/unchecking an item inside an inventory snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryCheckRequest {
    pub item_id: String,
    pub checked: bool,
}
