use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use koillection_shared::Visibility;
use serde::de::{Error as _, MapAccess, SeqAccess, Visitor};
use serde::ser::{Error as _, SerializeMap};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;
use serde_json::Value;
use sqlx::types::BigDecimal;
use sqlx::{Postgres, Transaction};

use crate::api::error::ApiError;

/// Prices that count, as in Legacy PHP `DatumRepository::sumPricesForCachedValues`.
const PRICE_PATTERN: &str = "^([0-9]+|[0-9]*[.][0-9]+)$";

/// Longer prices count as 0. Their total could exceed the range of a double, and neither PHP nor
/// this server could read the stored JSON again.
const MAX_PRICE_LENGTH: usize = 100;

/// Total of the prices `d` (`koi_datum`) of the items `i`, which counts each copy.
pub fn price_sum_sql() -> String {
    format!(
        "SUM(CASE WHEN d.value ~ '{PRICE_PATTERN}' AND LENGTH(d.value) <= {MAX_PRICE_LENGTH} \
            THEN d.value::numeric ELSE 0 END * i.quantity)"
    )
}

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
    pub total: BigDecimal,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CounterBucket {
    pub children: i64,
    pub items: i64,
}

/// An exact amount of money, written as a plain JSON number: `30.0`, `1.98`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Amount(pub BigDecimal);

impl Serialize for Amount {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut text = self.0.normalized().to_plain_string();
        // PHP writes whole totals like this too. It also makes PHP read long ones as numbers.
        if !text.contains('.') {
            text.push_str(".0");
        }
        RawValue::from_string(text)
            .map_err(S::Error::custom)?
            .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Amount {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Box::<RawValue>::deserialize(deserializer)?;
        raw.get().parse().map(Self).map_err(D::Error::custom)
    }
}

impl Amount {
    /// Whether `stored` is this amount, apart from the rounding errors of PHP, which adds the
    /// totals of nested collections as doubles: 0.1 + 0.2 = 0.30000000000000004.
    fn is_stored_as(&self, stored: &Self) -> bool {
        // Doubles hold 15 digits exactly, so rounding errors only show in the 16th and 17th
        let may_be_rounded = matches!(stored.0.normalized().digits(), 16 | 17);
        let tolerance =
            (self.0.abs() * BigDecimal::new(1.into(), 13)).min(BigDecimal::new(1.into(), 3));
        self == stored || (may_be_rounded && (&self.0 - &stored.0).abs() <= tolerance)
    }
}

/// Totals by label and currency.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PriceTotals(pub BTreeMap<String, BTreeMap<String, Amount>>);

impl Serialize for PriceTotals {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // PHP stores an empty array as a list
        if self.0.is_empty() {
            return serializer.collect_seq(std::iter::empty::<()>());
        }
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (label, currencies) in &self.0 {
            map.serialize_entry(label, currencies)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for PriceTotals {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Totals;

        impl<'de> Visitor<'de> for Totals {
            type Value = PriceTotals;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("totals by label")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<PriceTotals, A::Error> {
                let mut totals = PriceTotals::default();
                while let Some((label, currencies)) = map.next_entry()? {
                    totals.0.insert(label, currencies);
                }
                Ok(totals)
            }

            // PHP also stores the labels "0", "1", ... as a list
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<PriceTotals, A::Error> {
                let mut totals = PriceTotals::default();
                while let Some(currencies) = seq.next_element()? {
                    totals.0.insert(totals.0.len().to_string(), currencies);
                }
                Ok(totals)
            }
        }

        deserializer.deserialize_any(Totals)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionCachedValues {
    pub counters: BTreeMap<String, CounterBucket>,
    pub prices: BTreeMap<String, PriceTotals>,
}

impl CollectionCachedValues {
    pub fn empty() -> Self {
        let mut counters = BTreeMap::new();
        let mut prices = BTreeMap::new();
        for vis in Visibility::ALL {
            counters.insert(format!("{vis}Counters"), CounterBucket::default());
            prices.insert(format!("{vis}Prices"), PriceTotals::default());
        }
        Self { counters, prices }
    }

    /// Whether the stored JSON, written by PHP or this server, already has these values.
    fn is_stored_as(&self, json: &str) -> bool {
        let Ok(stored) = serde_json::from_str::<Self>(json) else {
            return false;
        };
        fn flat(values: &CollectionCachedValues) -> impl Iterator<Item = ([&String; 3], &Amount)> {
            values.prices.iter().flat_map(|(bucket, labels)| {
                labels.0.iter().flat_map(move |(label, currencies)| {
                    currencies
                        .iter()
                        .map(move |(currency, amount)| ([bucket, label, currency], amount))
                })
            })
        }
        self.counters == stored.counters
            && flat(self).count() == flat(&stored).count()
            && flat(self)
                .zip(flat(&stored))
                .all(|((key, new), (stored_key, old))| key == stored_key && new.is_stored_as(old))
    }

    pub fn merge_child(&mut self, child: &Self) {
        for (bucket_key, child_bucket) in &child.counters {
            let entry = self.counters.entry(bucket_key.clone()).or_default();
            entry.children += child_bucket.children;
            entry.items += child_bucket.items;
        }
        for (price_key, child_labels) in &child.prices {
            let target_labels = self.prices.entry(price_key.clone()).or_default();
            for (label, currencies) in &child_labels.0 {
                let target_currencies = target_labels.0.entry(label.clone()).or_default();
                for (currency, amount) in currencies {
                    target_currencies.entry(currency.clone()).or_default().0 += &amount.0;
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
                    .0
                    .entry(ps.label.clone())
                    .or_default()
                    .insert(ps.currency.clone(), Amount(ps.total.clone()));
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
/// Writes only the collections whose values changed.
pub async fn recompute_user_collections_cached_values(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
) -> Result<(), ApiError> {
    let rows: Vec<(String, Option<String>, String, String)> = sqlx::query_as(
        "SELECT id, parent_id, final_visibility, cached_values::text \
         FROM koi_collection WHERE owner_id = $1",
    )
    .bind(owner_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if rows.is_empty() {
        return Ok(());
    }

    let stored: HashMap<String, String> = rows
        .iter()
        .map(|(id, _, _, values)| (id.trim().to_string(), values.clone()))
        .collect();

    let tree: Vec<TreeNode> = rows
        .into_iter()
        .map(|(id, parent_id, visibility, _)| TreeNode {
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
        total: BigDecimal,
    }

    let price_sql = format!(
        "SELECT i.collection_id, d.final_visibility, d.label, d.currency, {} AS total \
         FROM koi_datum d \
         INNER JOIN koi_item i ON d.item_id = i.id \
         WHERE i.owner_id = $1 AND d.type = 'price' AND i.collection_id IS NOT NULL \
         GROUP BY i.collection_id, d.final_visibility, d.label, d.currency",
        price_sum_sql()
    );
    let price_rows = sqlx::query_as::<_, PriceRow>(&price_sql)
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
        if stored.get(&id).is_some_and(|json| cv.is_stored_as(json)) {
            continue;
        }
        // Sent as text: `Value` would turn the amounts into floating point numbers
        let json = serde_json::to_string(&cv)
            .map_err(|err| ApiError::internal(format!("Serialization error: {err}")))?;
        sqlx::query("UPDATE koi_collection SET cached_values = $1::json WHERE id = $2")
            .bind(json)
            .bind(&id)
            .execute(&mut **tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    }

    Ok(())
}

/// Leaf count row grouped by `(parent_id, final_visibility)` for wishlists (`wishes`) or albums (`photos`).
#[derive(Debug, Clone)]
pub struct VisibilityLeafCount {
    pub parent_id: String,
    pub visibility: String,
    pub total: i64,
}

/// Pure tree calculation for Wishlist (`counter_key = "wishes"`) and Album (`counter_key = "photos"`)
/// matching Legacy PHP `CachedValuesCalculator::computeTree(..., $withPrices = false)`.
pub fn compute_counter_tree_cached_values(
    tree: &[TreeNode],
    leaf_counts: &[VisibilityLeafCount],
    counter_key: &str,
) -> HashMap<String, Value> {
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

    // Map: id -> (bucket_key -> (children_count, leaf_count))
    let mut counters: HashMap<String, BTreeMap<String, (i64, i64)>> =
        HashMap::with_capacity(ordered_ids.len());

    for id in &ordered_ids {
        let mut buckets: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        for vis in Visibility::ALL {
            buckets.insert(format!("{vis}Counters"), (0, 0));
        }
        if let Some(kids) = children.get(id) {
            for kid in kids {
                if let Some(vis) = visibilities.get(kid) {
                    if let Some(entry) = buckets.get_mut(&format!("{vis}Counters")) {
                        entry.0 += 1;
                    }
                }
            }
        }
        counters.insert(id.clone(), buckets);
    }

    for lc in leaf_counts {
        if let Some(buckets) = counters.get_mut(&lc.parent_id) {
            if let Some(entry) = buckets.get_mut(&format!("{}Counters", lc.visibility)) {
                entry.1 += lc.total;
            }
        }
    }

    for id in ordered_ids.iter().rev() {
        if let Some(kids) = children.get(id) {
            let child_buckets: Vec<BTreeMap<String, (i64, i64)>> = kids
                .iter()
                .filter_map(|kid| counters.get(kid).cloned())
                .collect();
            if let Some(parent_buckets) = counters.get_mut(id) {
                for cb in &child_buckets {
                    for (k, (c_children, c_leaves)) in cb {
                        let entry = parent_buckets.entry(k.clone()).or_insert((0, 0));
                        entry.0 += c_children;
                        entry.1 += c_leaves;
                    }
                }
            }
        }
    }

    counters
        .into_iter()
        .map(|(id, buckets)| {
            let mut counters_obj = serde_json::Map::new();
            for (bucket_key, (c_children, c_leaves)) in buckets {
                let mut inner = serde_json::Map::new();
                inner.insert("children".to_string(), Value::from(c_children));
                inner.insert(counter_key.to_string(), Value::from(c_leaves));
                counters_obj.insert(bucket_key, Value::Object(inner));
            }
            let mut root_obj = serde_json::Map::new();
            root_obj.insert("counters".to_string(), Value::Object(counters_obj));
            (id, Value::Object(root_obj))
        })
        .collect()
}

/// Builds an empty `cached_values` JSON object for a newly created Wishlist (`"wishes"`) or Album (`"photos"`).
pub fn empty_counter_cached_values(counter_key: &str) -> Value {
    let mut counters_obj = serde_json::Map::new();
    for vis in Visibility::ALL {
        let mut inner = serde_json::Map::new();
        inner.insert("children".to_string(), Value::from(0));
        inner.insert(counter_key.to_string(), Value::from(0));
        counters_obj.insert(format!("{vis}Counters"), Value::Object(inner));
    }
    let mut root_obj = serde_json::Map::new();
    root_obj.insert("counters".to_string(), Value::Object(counters_obj));
    Value::Object(root_obj)
}

/// Recomputes `cached_values` for all wishlists owned by `owner_id` inside the active transaction.
pub async fn recompute_user_wishlists_cached_values(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
) -> Result<(), ApiError> {
    let rows: Vec<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT id, parent_id, final_visibility FROM koi_wishlist WHERE owner_id = $1",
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
        "SELECT wishlist_id, final_visibility, COUNT(*)::bigint \
         FROM koi_wish \
         WHERE owner_id = $1 AND wishlist_id IS NOT NULL \
         GROUP BY wishlist_id, final_visibility",
    )
    .bind(owner_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let leaf_counts: Vec<VisibilityLeafCount> = count_rows
        .into_iter()
        .map(|(wishlist_id, visibility, total)| VisibilityLeafCount {
            parent_id: wishlist_id.trim().to_string(),
            visibility,
            total,
        })
        .collect();

    let computed = compute_counter_tree_cached_values(&tree, &leaf_counts, "wishes");

    for (id, json_val) in computed {
        sqlx::query("UPDATE koi_wishlist SET cached_values = $1 WHERE id = $2")
            .bind(json_val)
            .bind(&id)
            .execute(&mut **tx)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    }

    Ok(())
}

/// Recomputes `cached_values` for all albums owned by `owner_id` inside the active transaction.
pub async fn recompute_user_albums_cached_values(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
) -> Result<(), ApiError> {
    let rows: Vec<(String, Option<String>, String)> =
        sqlx::query_as("SELECT id, parent_id, final_visibility FROM koi_album WHERE owner_id = $1")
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
        "SELECT album_id, final_visibility, COUNT(*)::bigint \
         FROM koi_photo \
         WHERE owner_id = $1 AND album_id IS NOT NULL \
         GROUP BY album_id, final_visibility",
    )
    .bind(owner_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let leaf_counts: Vec<VisibilityLeafCount> = count_rows
        .into_iter()
        .map(|(album_id, visibility, total)| VisibilityLeafCount {
            parent_id: album_id.trim().to_string(),
            visibility,
            total,
        })
        .collect();

    let computed = compute_counter_tree_cached_values(&tree, &leaf_counts, "photos");

    for (id, json_val) in computed {
        sqlx::query("UPDATE koi_album SET cached_values = $1 WHERE id = $2")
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

    fn amount(text: &str) -> BigDecimal {
        text.parse().unwrap()
    }

    #[test]
    fn writes_exact_totals_in_the_format_of_php() {
        let mut parent = CollectionCachedValues::empty();
        let mut child = CollectionCachedValues::empty();
        let set = |values: &mut CollectionCachedValues, label: &str, total: &str| {
            let prices = values.prices.get_mut("publicPrices").unwrap();
            let currencies = prices.0.entry(label.to_string()).or_default();
            currencies.insert("EUR".to_string(), Amount(amount(total)));
        };
        set(&mut parent, "Price", "0.10");
        set(&mut child, "Price", "0.20");
        set(&mut child, "Whole", "30.00");
        set(&mut child, "Zero", "0");
        set(&mut child, "Long", "12345678901234567890.01");
        set(&mut child, "Round", &format!("1{}", "0".repeat(30)));
        set(&mut child, "Tiny", &format!("0.{}1", "0".repeat(30)));
        parent.merge_child(&child);

        let zeros = "0".repeat(30);
        assert_eq!(
            serde_json::to_string(&parent.prices).unwrap(),
            format!(
                r#"{{"internalPrices":[],"privatePrices":[],"publicPrices":{{"Long":{{"EUR":12345678901234567890.01}},"Price":{{"EUR":0.3}},"Round":{{"EUR":1{zeros}.0}},"Tiny":{{"EUR":0.{zeros}1}},"Whole":{{"EUR":30.0}},"Zero":{{"EUR":0.0}}}}}}"#
            )
        );
    }

    #[test]
    fn recognizes_unchanged_values_written_by_php() {
        let stored = |prices: &str| {
            format!(
                r#"{{"counters":{{"publicCounters":{{"children":0,"items":2}},"internalCounters":{{"children":0,"items":0}},"privateCounters":{{"children":0,"items":0}}}},"prices":{{"publicPrices":{prices},"internalPrices":[],"privatePrices":[]}}}}"#
            )
        };
        let values = |totals: &[(&str, &str)]| {
            let mut values = CollectionCachedValues::empty();
            values.counters.get_mut("publicCounters").unwrap().items = 2;
            let prices = values.prices.get_mut("publicPrices").unwrap();
            for (label, total) in totals {
                let currencies = prices.0.entry((*label).to_string()).or_default();
                currencies.insert("EUR".to_string(), Amount(amount(total)));
            }
            values
        };

        let same = [
            (values(&[]), "[]"),
            (values(&[]), "{}"),
            (values(&[("Price", "30.00")]), r#"{"Price":{"EUR":30.0}}"#),
            (values(&[("0", "2")]), r#"[{"EUR":2.0}]"#),
            (
                values(&[("Price", "0.3")]),
                r#"{"Price":{"EUR":0.30000000000000004}}"#,
            ),
            (
                values(&[("Price", "32.48")]),
                r#"{"Price":{"EUR":32.480000000000004}}"#,
            ),
            (
                values(&[("Price", "10000000000000000000000000")]),
                r#"{"Price":{"EUR":1.0e+25}}"#,
            ),
        ];
        for (computed, json) in &same {
            assert!(computed.is_stored_as(&stored(json)), "{json}");
            let own = serde_json::to_string(computed).unwrap();
            assert!(computed.is_stored_as(&own), "{own}");
        }

        let different = [
            (values(&[("Price", "0")]), "[]"),
            (values(&[]), r#"{"Price":{"EUR":0.0}}"#),
            (values(&[("Price", "1.98")]), r#"{"Price":{"EUR":1.97}}"#),
            (values(&[("Price", "1.98")]), r#"{"Price":{"USD":1.98}}"#),
            (values(&[("Price", "1.98")]), r#"{"Paid":{"EUR":1.98}}"#),
            (
                values(&[("Price", "0.30000001")]),
                r#"{"Price":{"EUR":0.30000000000000004}}"#,
            ),
            (
                values(&[("Price", "12345678901234567.90")]),
                r#"{"Price":{"EUR":12345678901234567.89}}"#,
            ),
            (
                values(&[("Price", "123456789012345.68")]),
                r#"{"Price":{"EUR":123456789012345.67}}"#,
            ),
            (values(&[("Price", "1")]), r#"{"Price":{"EUR":"1"}}"#),
        ];
        for (computed, json) in &different {
            assert!(!computed.is_stored_as(&stored(json)), "{json}");
        }
        assert!(!CollectionCachedValues::empty().is_stored_as(&stored("[]")));
        assert!(!CollectionCachedValues::empty().is_stored_as("[]"));
    }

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
                total: amount("15.5"),
            },
            VisibilityPriceSum {
                collection_id: "root".to_string(),
                visibility: "public".to_string(),
                label: "Price".to_string(),
                currency: "EUR".to_string(),
                total: amount("10.0"),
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
        assert_eq!(
            root.prices["publicPrices"].0["Price"]["EUR"].0,
            amount("25.5")
        );

        let child_pub = &result["child_pub"];
        assert_eq!(child_pub.counters["internalCounters"].children, 1);
        assert_eq!(child_pub.counters["publicCounters"].items, 3);
        assert_eq!(child_pub.counters["internalCounters"].items, 5);
    }

    #[test]
    fn aggregates_wishlist_and_album_counter_trees_without_prices() {
        let tree = vec![
            TreeNode {
                id: "wl_root".to_string(),
                parent_id: None,
                visibility: "public".to_string(),
            },
            TreeNode {
                id: "wl_child".to_string(),
                parent_id: Some("wl_root".to_string()),
                visibility: "internal".to_string(),
            },
        ];
        let leaf_counts = vec![
            VisibilityLeafCount {
                parent_id: "wl_root".to_string(),
                visibility: "public".to_string(),
                total: 2,
            },
            VisibilityLeafCount {
                parent_id: "wl_child".to_string(),
                visibility: "internal".to_string(),
                total: 3,
            },
        ];

        let wl_res = compute_counter_tree_cached_values(&tree, &leaf_counts, "wishes");
        let root_val = &wl_res["wl_root"];
        assert!(root_val.get("prices").is_none());
        assert_eq!(root_val["counters"]["publicCounters"]["wishes"], 2);
        assert_eq!(root_val["counters"]["internalCounters"]["wishes"], 3);
        assert_eq!(root_val["counters"]["internalCounters"]["children"], 1);
        assert_eq!(root_val["counters"]["privateCounters"]["wishes"], 0);

        let album_res = compute_counter_tree_cached_values(&tree, &leaf_counts, "photos");
        let album_root = &album_res["wl_root"];
        assert!(album_root.get("prices").is_none());
        assert_eq!(album_root["counters"]["publicCounters"]["photos"], 2);
        assert_eq!(album_root["counters"]["internalCounters"]["photos"], 3);
    }
}
