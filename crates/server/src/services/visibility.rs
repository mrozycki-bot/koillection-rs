use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use koillection_shared::{ConstraintViolation, Visibility};
use sqlx::{Postgres, Transaction};

use crate::api::error::ApiError;

/// Computes `final_visibility` from own visibility and optional parent visibility.
pub fn compute_final_visibility(own: &str, parent: Option<&str>) -> Result<&'static str, String> {
    let own_v = Visibility::from_str(own)?;
    let parent_v = match parent {
        Some(p) => Some(Visibility::from_str(p)?),
        None => None,
    };
    Ok(Visibility::compute_final(own_v, parent_v).as_str())
}

/// Pure cycle detector on an in-memory `id -> parent_id` map.
/// Returns `Err(violation)` if `candidate_parent` is `collection_id` itself or any descendant of `collection_id`.
pub fn detect_parent_cycle(
    collection_id: &str,
    candidate_parent: &str,
    parent_by_id: &HashMap<String, Option<String>>,
) -> Result<(), ConstraintViolation> {
    if candidate_parent == collection_id {
        return Err(ConstraintViolation {
            property_path: "parent".to_string(),
            message: "error.parent.same_as_current_object".to_string(),
            code: None,
        });
    }

    let mut visited = HashSet::new();
    let mut cursor = Some(candidate_parent.to_string());
    while let Some(current) = cursor {
        if !visited.insert(current.clone()) {
            break;
        }
        if let Some(Some(parent)) = parent_by_id.get(&current) {
            if parent == collection_id {
                return Err(ConstraintViolation {
                    property_path: "parent".to_string(),
                    message: "error.parent.is_child_of_current_object".to_string(),
                    code: None,
                });
            }
            cursor = Some(parent.clone());
        } else {
            cursor = None;
        }
    }

    Ok(())
}

/// Validates that `candidate_parent_id` exists, is owned by `owner_id`, and does not create a cycle
/// when assigned as the parent of `collection_id` (if updating an existing collection).
/// Returns the parent's `final_visibility`.
pub async fn validate_collection_parent(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
    collection_id: Option<&str>,
    candidate_parent_id: &str,
) -> Result<String, ApiError> {
    let rows: Vec<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT id, parent_id, final_visibility FROM koi_collection WHERE owner_id = $1",
    )
    .bind(owner_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut parent_by_id: HashMap<String, Option<String>> = HashMap::with_capacity(rows.len());
    let mut parent_final_visibility: Option<String> = None;

    for (id, pid, final_vis) in rows {
        let tid = id.trim().to_string();
        let tpid = pid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        if tid == candidate_parent_id {
            parent_final_visibility = Some(final_vis);
        }
        parent_by_id.insert(tid, tpid);
    }

    let Some(final_vis) = parent_final_visibility else {
        return Err(ApiError::unprocessable(
            "Parent collection not found.",
            vec![ConstraintViolation {
                property_path: "parent".to_string(),
                message: "Parent collection not found.".to_string(),
                code: None,
            }],
        ));
    };

    if let Some(col_id) = collection_id {
        if let Err(violation) = detect_parent_cycle(col_id, candidate_parent_id, &parent_by_id) {
            return Err(ApiError::unprocessable(
                violation.message.clone(),
                vec![violation],
            ));
        }
    }

    Ok(final_vis)
}

/// Cascades `parent_visibility` and `final_visibility` from a collection down to all descendant
/// collections, items, and data rows (matching Legacy PHP `VisibleTrait::updateDescendantsVisibility`).
pub async fn cascade_collection_visibility(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
    root_collection_id: &str,
    root_final_visibility: &str,
) -> Result<(), ApiError> {
    let rows: Vec<(String, Option<String>, String)> =
        sqlx::query_as("SELECT id, parent_id, visibility FROM koi_collection WHERE owner_id = $1")
            .bind(owner_id)
            .fetch_all(&mut **tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut children_map: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for (id, pid, vis) in rows {
        if let Some(p) = pid.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            children_map
                .entry(p.to_string())
                .or_default()
                .push((id.trim().to_string(), vis));
        }
    }

    // BFS from root_collection_id
    let mut queue: Vec<(String, String)> = vec![(
        root_collection_id.to_string(),
        root_final_visibility.to_string(),
    )];
    let mut visited = HashSet::new();
    visited.insert(root_collection_id.to_string());

    while let Some((col_id, col_final_vis)) = queue.pop() {
        // Update items in this collection
        let items: Vec<(String, String)> =
            sqlx::query_as("SELECT id, visibility FROM koi_item WHERE collection_id = $1")
                .bind(&col_id)
                .fetch_all(&mut **tx)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

        for (item_id, item_vis) in items {
            let trimmed_item_id = item_id.trim().to_string();
            let item_final =
                compute_final_visibility(&item_vis, Some(&col_final_vis)).unwrap_or("private");
            sqlx::query(
                "UPDATE koi_item SET parent_visibility = $1, final_visibility = $2 WHERE id = $3",
            )
            .bind(&col_final_vis)
            .bind(item_final)
            .bind(&trimmed_item_id)
            .execute(&mut **tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

            cascade_item_data_visibility(tx, &trimmed_item_id, item_final).await?;
        }

        // Update data attached directly to this collection
        let col_data: Vec<(String, String)> =
            sqlx::query_as("SELECT id, visibility FROM koi_datum WHERE collection_id = $1")
                .bind(&col_id)
                .fetch_all(&mut **tx)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

        for (datum_id, datum_vis) in col_data {
            let datum_final =
                compute_final_visibility(&datum_vis, Some(&col_final_vis)).unwrap_or("private");
            sqlx::query(
                "UPDATE koi_datum SET parent_visibility = $1, final_visibility = $2 WHERE id = $3",
            )
            .bind(&col_final_vis)
            .bind(datum_final)
            .bind(datum_id.trim())
            .execute(&mut **tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
        }

        // Update direct child collections and enqueue them
        if let Some(children) = children_map.get(&col_id) {
            for (child_id, child_vis) in children {
                if !visited.insert(child_id.clone()) {
                    continue;
                }
                let child_final =
                    compute_final_visibility(child_vis, Some(&col_final_vis)).unwrap_or("private");
                sqlx::query(
                    "UPDATE koi_collection SET parent_visibility = $1, final_visibility = $2 WHERE id = $3",
                )
                .bind(&col_final_vis)
                .bind(child_final)
                .bind(child_id)
                .execute(&mut **tx)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

                queue.push((child_id.clone(), child_final.to_string()));
            }
        }
    }

    Ok(())
}

/// Cascades an item's `final_visibility` to its attached `koi_datum` rows.
pub async fn cascade_item_data_visibility(
    tx: &mut Transaction<'_, Postgres>,
    item_id: &str,
    item_final_visibility: &str,
) -> Result<(), ApiError> {
    let data_rows: Vec<(String, String)> =
        sqlx::query_as("SELECT id, visibility FROM koi_datum WHERE item_id = $1")
            .bind(item_id)
            .fetch_all(&mut **tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    for (datum_id, datum_vis) in data_rows {
        let datum_final =
            compute_final_visibility(&datum_vis, Some(item_final_visibility)).unwrap_or("private");
        sqlx::query(
            "UPDATE koi_datum SET parent_visibility = $1, final_visibility = $2 WHERE id = $3",
        )
        .bind(item_final_visibility)
        .bind(datum_final)
        .bind(datum_id.trim())
        .execute(&mut **tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    }

    Ok(())
}

/// Validates that `candidate_parent_id` exists in `koi_wishlist`, is owned by `owner_id`,
/// and does not create a cycle when assigned as the parent of `wishlist_id`.
/// Returns the parent's `final_visibility`.
pub async fn validate_wishlist_parent(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
    wishlist_id: Option<&str>,
    candidate_parent_id: &str,
) -> Result<String, ApiError> {
    let rows: Vec<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT id, parent_id, final_visibility FROM koi_wishlist WHERE owner_id = $1",
    )
    .bind(owner_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut parent_by_id: HashMap<String, Option<String>> = HashMap::with_capacity(rows.len());
    let mut parent_final_visibility: Option<String> = None;

    for (id, pid, final_vis) in rows {
        let tid = id.trim().to_string();
        let tpid = pid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        if tid == candidate_parent_id {
            parent_final_visibility = Some(final_vis);
        }
        parent_by_id.insert(tid, tpid);
    }

    let Some(final_vis) = parent_final_visibility else {
        return Err(ApiError::unprocessable(
            "Parent wishlist not found.",
            vec![ConstraintViolation {
                property_path: "parent".to_string(),
                message: "Parent wishlist not found.".to_string(),
                code: None,
            }],
        ));
    };

    if let Some(wl_id) = wishlist_id {
        if let Err(violation) = detect_parent_cycle(wl_id, candidate_parent_id, &parent_by_id) {
            return Err(ApiError::unprocessable(
                violation.message.clone(),
                vec![violation],
            ));
        }
    }

    Ok(final_vis)
}

/// Cascades `parent_visibility` and `final_visibility` from a wishlist down to all descendant
/// wishlists and wishes.
pub async fn cascade_wishlist_visibility(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
    root_wishlist_id: &str,
    root_final_visibility: &str,
) -> Result<(), ApiError> {
    let rows: Vec<(String, Option<String>, String)> =
        sqlx::query_as("SELECT id, parent_id, visibility FROM koi_wishlist WHERE owner_id = $1")
            .bind(owner_id)
            .fetch_all(&mut **tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut children_map: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for (id, pid, vis) in rows {
        if let Some(p) = pid.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            children_map
                .entry(p.to_string())
                .or_default()
                .push((id.trim().to_string(), vis));
        }
    }

    let mut queue: Vec<(String, String)> = vec![(
        root_wishlist_id.to_string(),
        root_final_visibility.to_string(),
    )];
    let mut visited = HashSet::new();
    visited.insert(root_wishlist_id.to_string());

    while let Some((wl_id, wl_final_vis)) = queue.pop() {
        let wishes: Vec<(String, String)> =
            sqlx::query_as("SELECT id, visibility FROM koi_wish WHERE wishlist_id = $1")
                .bind(&wl_id)
                .fetch_all(&mut **tx)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

        for (wish_id, wish_vis) in wishes {
            let wish_final =
                compute_final_visibility(&wish_vis, Some(&wl_final_vis)).unwrap_or("private");
            sqlx::query(
                "UPDATE koi_wish SET parent_visibility = $1, final_visibility = $2 WHERE id = $3",
            )
            .bind(&wl_final_vis)
            .bind(wish_final)
            .bind(wish_id.trim())
            .execute(&mut **tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
        }

        if let Some(children) = children_map.get(&wl_id) {
            for (child_id, child_vis) in children {
                if !visited.insert(child_id.clone()) {
                    continue;
                }
                let child_final =
                    compute_final_visibility(child_vis, Some(&wl_final_vis)).unwrap_or("private");
                sqlx::query(
                    "UPDATE koi_wishlist SET parent_visibility = $1, final_visibility = $2 WHERE id = $3",
                )
                .bind(&wl_final_vis)
                .bind(child_final)
                .bind(child_id)
                .execute(&mut **tx)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

                queue.push((child_id.clone(), child_final.to_string()));
            }
        }
    }

    Ok(())
}

/// Validates that `candidate_parent_id` exists in `koi_album`, is owned by `owner_id`,
/// and does not create a cycle when assigned as the parent of `album_id`.
/// Returns the parent's `final_visibility`.
pub async fn validate_album_parent(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
    album_id: Option<&str>,
    candidate_parent_id: &str,
) -> Result<String, ApiError> {
    let rows: Vec<(String, Option<String>, String)> =
        sqlx::query_as("SELECT id, parent_id, final_visibility FROM koi_album WHERE owner_id = $1")
            .bind(owner_id)
            .fetch_all(&mut **tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut parent_by_id: HashMap<String, Option<String>> = HashMap::with_capacity(rows.len());
    let mut parent_final_visibility: Option<String> = None;

    for (id, pid, final_vis) in rows {
        let tid = id.trim().to_string();
        let tpid = pid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        if tid == candidate_parent_id {
            parent_final_visibility = Some(final_vis);
        }
        parent_by_id.insert(tid, tpid);
    }

    let Some(final_vis) = parent_final_visibility else {
        return Err(ApiError::unprocessable(
            "Parent album not found.",
            vec![ConstraintViolation {
                property_path: "parent".to_string(),
                message: "Parent album not found.".to_string(),
                code: None,
            }],
        ));
    };

    if let Some(a_id) = album_id {
        if let Err(violation) = detect_parent_cycle(a_id, candidate_parent_id, &parent_by_id) {
            return Err(ApiError::unprocessable(
                violation.message.clone(),
                vec![violation],
            ));
        }
    }

    Ok(final_vis)
}

/// Cascades `parent_visibility` and `final_visibility` from an album down to all descendant
/// albums and photos.
pub async fn cascade_album_visibility(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
    root_album_id: &str,
    root_final_visibility: &str,
) -> Result<(), ApiError> {
    let rows: Vec<(String, Option<String>, String)> =
        sqlx::query_as("SELECT id, parent_id, visibility FROM koi_album WHERE owner_id = $1")
            .bind(owner_id)
            .fetch_all(&mut **tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut children_map: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for (id, pid, vis) in rows {
        if let Some(p) = pid.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            children_map
                .entry(p.to_string())
                .or_default()
                .push((id.trim().to_string(), vis));
        }
    }

    let mut queue: Vec<(String, String)> =
        vec![(root_album_id.to_string(), root_final_visibility.to_string())];
    let mut visited = HashSet::new();
    visited.insert(root_album_id.to_string());

    while let Some((album_id, album_final_vis)) = queue.pop() {
        let photos: Vec<(String, String)> =
            sqlx::query_as("SELECT id, visibility FROM koi_photo WHERE album_id = $1")
                .bind(&album_id)
                .fetch_all(&mut **tx)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

        for (photo_id, photo_vis) in photos {
            let photo_final =
                compute_final_visibility(&photo_vis, Some(&album_final_vis)).unwrap_or("private");
            sqlx::query(
                "UPDATE koi_photo SET parent_visibility = $1, final_visibility = $2 WHERE id = $3",
            )
            .bind(&album_final_vis)
            .bind(photo_final)
            .bind(photo_id.trim())
            .execute(&mut **tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
        }

        if let Some(children) = children_map.get(&album_id) {
            for (child_id, child_vis) in children {
                if !visited.insert(child_id.clone()) {
                    continue;
                }
                let child_final = compute_final_visibility(child_vis, Some(&album_final_vis))
                    .unwrap_or("private");
                sqlx::query(
                    "UPDATE koi_album SET parent_visibility = $1, final_visibility = $2 WHERE id = $3",
                )
                .bind(&album_final_vis)
                .bind(child_final)
                .bind(child_id)
                .execute(&mut **tx)
                .await
                .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

                queue.push((child_id.clone(), child_final.to_string()));
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_self_and_descendant_cycles() {
        let mut parents = HashMap::new();
        parents.insert("root".to_string(), None);
        parents.insert("child".to_string(), Some("root".to_string()));
        parents.insert("grandchild".to_string(), Some("child".to_string()));
        parents.insert("sibling".to_string(), None);

        // Self cycle
        let self_err = detect_parent_cycle("root", "root", &parents).unwrap_err();
        assert_eq!(self_err.property_path, "parent");
        assert_eq!(self_err.message, "error.parent.same_as_current_object");

        // Direct child cycle
        let child_err = detect_parent_cycle("root", "child", &parents).unwrap_err();
        assert_eq!(child_err.message, "error.parent.is_child_of_current_object");

        // Deep descendant cycle
        let grand_err = detect_parent_cycle("root", "grandchild", &parents).unwrap_err();
        assert_eq!(grand_err.message, "error.parent.is_child_of_current_object");

        // Valid reparenting to unrelated sibling
        assert!(detect_parent_cycle("root", "sibling", &parents).is_ok());
        assert!(detect_parent_cycle("grandchild", "sibling", &parents).is_ok());
    }

    #[test]
    fn computes_visibility_cascade_levels() {
        assert_eq!(compute_final_visibility("public", None).unwrap(), "public");
        assert_eq!(
            compute_final_visibility("public", Some("private")).unwrap(),
            "private"
        );
        assert_eq!(
            compute_final_visibility("public", Some("internal")).unwrap(),
            "internal"
        );
        assert_eq!(
            compute_final_visibility("internal", Some("public")).unwrap(),
            "internal"
        );
        assert_eq!(
            compute_final_visibility("private", Some("public")).unwrap(),
            "private"
        );
        assert!(compute_final_visibility("unknown", None).is_err());
    }
}
