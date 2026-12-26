//! Changes to the content of an inventory, for the server and for the web app.

use crate::InventoryCollectionSnapshot;

/// Updates the `checked` flag of an item inside an inventory snapshot and recomputes all
/// `total_checked_items` counts. Returns `true` if the item was found.
pub fn set_inventory_item_checked(
    content: &mut [InventoryCollectionSnapshot],
    item_id: &str,
    checked: bool,
) -> bool {
    let mut found = false;
    for col in content.iter_mut() {
        if set_in_collection(col, item_id, checked) {
            found = true;
        }
    }
    if found {
        recompute_inventory_counts(content);
    }
    found
}

fn set_in_collection(col: &mut InventoryCollectionSnapshot, item_id: &str, checked: bool) -> bool {
    let mut found = false;
    for item in &mut col.items {
        if item.id == item_id {
            item.checked = checked;
            found = true;
        }
    }
    for child in &mut col.children {
        if set_in_collection(child, item_id, checked) {
            found = true;
        }
    }
    found
}

/// Sets all `total_checked_items` to the number of checked items in and below the collection.
pub fn recompute_inventory_counts(content: &mut [InventoryCollectionSnapshot]) {
    for col in content.iter_mut() {
        recompute_node(col);
    }
}

fn recompute_node(col: &mut InventoryCollectionSnapshot) -> u64 {
    let mut checked_count = col.items.iter().filter(|i| i.checked).count() as u64;
    for child in &mut col.children {
        checked_count += recompute_node(child);
    }
    col.total_checked_items = checked_count;
    checked_count
}
