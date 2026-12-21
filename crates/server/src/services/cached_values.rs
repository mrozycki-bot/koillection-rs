use std::collections::{BTreeMap, HashMap, HashSet};

use koillection_shared::Visibility;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Postgres, Transaction};

use crate::api::error::ApiError;

/// Node in a collection hierarchy used for `CachedValuesCalculator`.
#[derive(Debug, Clone)]
pub struct TreeNode {
    pub id: String,
    pub parent_id: Option<String>,
    pub visibility: String,
}

/// Item count row grouped by `(collection_id, final_visibility)`.
#[derive(Debug, Clone)]
pub struct VisibilityItemCount {
    pub collection_id: String,
    pub visibility: String,
    pub total: i64,
}

/// Price sum row grouped by `(collection_id, final_visibility, label, currency)`.
#[derive(Debug, Clone)]
pub struct VisibilityPriceSum {
    pub collection_id: String,
    pub visibility: String,
    pub label: String,
    pub currency: String,
    pub total: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CounterBucket {
    pub children: i64,
    pub items: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionCachedValues {
    pub counters: BTreeMap<String, CounterBucket>,
    pub prices: BTreeMap<String, BTreeMap<String, BTreeMap<String, f64>>>,
}

impl CollectionCachedValues {
    pub fn empty() -> Self {
        let mut counters = BTreeMap::new();
        let mut prices = BTreeMap::new();
        for vis in Visibility::ALL {
            counters.insert(format!("{vis}Counters"), CounterBucket::default());
            prices.insert(format!("{vis}Prices"), BTreeMap::new());
        }
        Self { counters, prices }
    }

    pub fn merge_child(&mut self, child: &Self) {
        for (bucket_key, child_bucket) in &child.counters {
            let entry = self.counters.entry(bucket_key.clone()).or_default();
            entry.children += child_bucket.children;
            entry.items += child_bucket.items;
        }
        for (price_key, child_labels) in &child.prices {
            let target_labels = self.prices.entry(price_key.clone()).or_default();
            for (label, currencies) in child_labels {
                let target_currencies = target_labels.entry(label.clone()).or_default();
                for (currency, amount) in currencies {
                    *target_currencies.entry(currency.clone()).or_insert(0.0) += amount;
                }
            }
        }
    }
}

/// Pure tree calculation matching Legacy PHP `App\Service\CachedValuesCalculator::computeTree`.
pub fn compute_collection_tree_cached_values(
    tree: &[TreeNode],
    item_counts: &[VisibilityItemCount],
    price_sums: &[VisibilityPriceSum],
) -> HashMap<String, CollectionCachedValues> {
    let mut visibilities: HashMap<String, String> = HashMap::with_capacity(tree.len());
    let mut children: HashMap<String, Vec<String>> = HashMap::with_capacity(tree.len());
    let mut roots: Vec<String> = Vec::new();

    for node in tree {
        visibilities.insert(node.id.clone(), node.visibility.clone());
        children.entry(node.id.clone()).or_default();
        if let Some(ref pid) = node.parent_id {
            children
                .entry(pid.clone())
                .or_default()
                .push(node.id.clone());
        } else {
            roots.push(node.id.clone());
        }
    }

    // DFS pre-order traversal from roots (matches CachedValuesCalculator::getSubtreeIds)
    let mut ordered_ids: Vec<String> = Vec::with_capacity(tree.len());
    let mut seen: HashSet<String> = HashSet::with_capacity(tree.len());
    let mut stack: Vec<String> = roots.into_iter().rev().collect();

    while let Some(id) = stack.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        ordered_ids.push(id.clone());
        if let Some(kids) = children.get(&id) {
            for kid in kids.iter().rev() {
                stack.push(kid.clone());
            }
        }
    }

    let mut values: HashMap<String, CollectionCachedValues> =
        HashMap::with_capacity(ordered_ids.len());

    for id in &ordered_ids {
        let mut cv = CollectionCachedValues::empty();
        if let Some(kids) = children.get(id) {
            for kid in kids {
                if let Some(vis) = visibilities.get(kid) {
                    if let Some(bucket) = cv.counters.get_mut(&format!("{vis}Counters")) {
                        bucket.children += 1;
                    }
                }
            }
        }
        values.insert(id.clone(), cv);
    }

    for ic in item_counts {
        if let Some(cv) = values.get_mut(&ic.collection_id) {
            if let Some(bucket) = cv.counters.get_mut(&format!("{}Counters", ic.visibility)) {
                bucket.items += ic.total;
            }
        }
    }

    for ps in price_sums {
        if let Some(cv) = values.get_mut(&ps.collection_id) {
            if let Some(label_map) = cv.prices.get_mut(&format!("{}Prices", ps.visibility)) {
                label_map
                    .entry(ps.label.clone())
                    .or_default()
                    .insert(ps.currency.clone(), ps.total);
            }
        }
    }

    // Bottom-up merge in reverse DFS order
    for id in ordered_ids.iter().rev() {
        if let Some(kids) = children.get(id) {
            let child_vals: Vec<CollectionCachedValues> = kids
                .iter()
                .filter_map(|kid| values.get(kid).cloned())
                .collect();
            if let Some(parent_val) = values.get_mut(id) {
                for child_val in &child_vals {
                    parent_val.merge_child(child_val);
                }
            }
        }
    }

    values
}

/// Recomputes `cached_values` for all collections owned by `owner_id` inside the active transaction.
pub async fn recompute_user_collections_cached_values(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
) -> Result<(), ApiError> {
    let rows: Vec<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT id, parent_id, final_visibility FROM koi_collection WHERE owner_id = $1",
    )
    .bind(owner_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if rows.is_empty() {
        return Ok(());
    }

    let tree: Vec<TreeNode> = rows
        .into_iter()
        .map(|(id, parent_id, visibility)| TreeNode {
            id: id.trim().to_string(),
            parent_id: parent_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
            visibility,
        })
        .collect();

    let count_rows: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT collection_id, final_visibility, COUNT(*)::bigint \
         FROM koi_item \
         WHERE owner_id = $1 AND collection_id IS NOT NULL \
         GROUP BY collection_id, final_visibility",
    )
    .bind(owner_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let item_counts: Vec<VisibilityItemCount> = count_rows
        .into_iter()
        .map(|(collection_id, visibility, total)| VisibilityItemCount {
            collection_id: collection_id.trim().to_string(),
            visibility,
            total,
        })
        .collect();

    #[derive(sqlx::FromRow)]
    struct PriceRow {
        collection_id: String,
        final_visibility: String,
        label: Option<String>,
        currency: Option<String>,
        total: f64,
    }

    let price_rows = sqlx::query_as::<_, PriceRow>(
        "SELECT i.collection_id, d.final_visibility, d.label, d.currency, \
                COALESCE(SUM(CASE WHEN d.value ~ '^[0-9]+(\\.[0-9]+)?$' THEN d.value::double precision ELSE 0 END), 0) AS total \
         FROM koi_datum d \
         INNER JOIN koi_item i ON d.item_id = i.id \
         WHERE d.owner_id = $1 AND d.type = 'price' AND i.collection_id IS NOT NULL \
         GROUP BY i.collection_id, d.final_visibility, d.label, d.currency",
    )
    .bind(owner_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let price_sums: Vec<VisibilityPriceSum> = price_rows
        .into_iter()
        .map(|row| VisibilityPriceSum {
            collection_id: row.collection_id.trim().to_string(),
            visibility: row.final_visibility,
            label: row.label.unwrap_or_default(),
            currency: row.currency.unwrap_or_default(),
            total: row.total,
        })
        .collect();

    let computed = compute_collection_tree_cached_values(&tree, &item_counts, &price_sums);

    for (id, cv) in computed {
        let json_val: Value = serde_json::to_value(&cv)
            .map_err(|err| ApiError::internal(format!("Serialization error: {err}")))?;
        sqlx::query("UPDATE koi_collection SET cached_values = $1 WHERE id = $2")
            .bind(json_val)
            .bind(&id)
            .execute(&mut **tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregates_nested_children_items_and_prices_by_visibility() {
        let tree = vec![
            TreeNode {
                id: "root".to_string(),
                parent_id: None,
                visibility: "public".to_string(),
            },
            TreeNode {
                id: "child_pub".to_string(),
                parent_id: Some("root".to_string()),
                visibility: "public".to_string(),
            },
            TreeNode {
                id: "child_priv".to_string(),
                parent_id: Some("root".to_string()),
                visibility: "private".to_string(),
            },
            TreeNode {
                id: "grandchild".to_string(),
                parent_id: Some("child_pub".to_string()),
                visibility: "internal".to_string(),
            },
        ];

        let item_counts = vec![
            VisibilityItemCount {
                collection_id: "root".to_string(),
                visibility: "public".to_string(),
                total: 2,
            },
            VisibilityItemCount {
                collection_id: "child_pub".to_string(),
                visibility: "public".to_string(),
                total: 3,
            },
            VisibilityItemCount {
                collection_id: "child_priv".to_string(),
                visibility: "private".to_string(),
                total: 4,
            },
            VisibilityItemCount {
                collection_id: "grandchild".to_string(),
                visibility: "internal".to_string(),
                total: 5,
            },
        ];

        let price_sums = vec![
            VisibilityPriceSum {
                collection_id: "child_pub".to_string(),
                visibility: "public".to_string(),
                label: "Price".to_string(),
                currency: "EUR".to_string(),
                total: 15.5,
            },
            VisibilityPriceSum {
                collection_id: "root".to_string(),
                visibility: "public".to_string(),
                label: "Price".to_string(),
                currency: "EUR".to_string(),
                total: 10.0,
            },
        ];

        let result = compute_collection_tree_cached_values(&tree, &item_counts, &price_sums);

        let root = &result["root"];
        assert_eq!(root.counters["publicCounters"].children, 1);
        assert_eq!(root.counters["privateCounters"].children, 1);
        assert_eq!(root.counters["internalCounters"].children, 1);
        assert_eq!(root.counters["publicCounters"].items, 5);
        assert_eq!(root.counters["privateCounters"].items, 4);
        assert_eq!(root.counters["internalCounters"].items, 5);
        assert!((root.prices["publicPrices"]["Price"]["EUR"] - 25.5).abs() < f64::EPSILON);

        let child_pub = &result["child_pub"];
        assert_eq!(child_pub.counters["internalCounters"].children, 1);
        assert_eq!(child_pub.counters["publicCounters"].items, 3);
        assert_eq!(child_pub.counters["internalCounters"].items, 5);
    }
}
