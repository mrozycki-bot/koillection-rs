//! Numbers of entries and price totals of collections, as a viewer may see them.
//!
//! They are counted anew instead of read from `cached_values`, which can be missing or out of date
//! and does not tell in which subcollection something was counted. So nothing inside a hidden
//! collection reaches a visitor, whatever the visibility of the entry itself.

use std::collections::HashMap;

use koillection_shared::{
    CollectionCountersDto, CollectionDto, CollectionTotalsDto, PriceAmountDto, PriceTotalDto,
};
use sqlx::types::BigDecimal;
use sqlx::PgPool;

use crate::api::error::ApiError;
use crate::services::cached_values::price_sum_sql;

/// The collections `$1` of the user `$2` and everything below them that has one of the
/// visibilities `$3`, or everything if that is NULL. `UNION` also ends at a cycle.
const TREE: &str = "WITH RECURSIVE tree (root_id, id) AS ( \
        SELECT id, id FROM koi_collection WHERE id = ANY($1::bpchar[]) AND owner_id = $2 \
        UNION \
        SELECT tree.root_id, c.id FROM tree INNER JOIN koi_collection c ON c.parent_id = tree.id \
        WHERE c.owner_id = $2 AND ($3::text[] IS NULL OR c.final_visibility = ANY($3)) \
    )";

/// Adds the numbers of nested collections and items, with one query for all collections.
///
/// `visibilities` limits them to what a visitor may see; `None` is for the owner.
pub async fn add_counters(
    pool: &PgPool,
    owner_id: &str,
    collections: &mut [CollectionDto],
    visibilities: Option<&[String]>,
) -> Result<(), ApiError> {
    let ids: Vec<&str> = collections.iter().map(|c| c.id.as_str()).collect();
    let mut counters = count(pool, owner_id, &ids, visibilities).await?;
    for collection in collections {
        collection.counters = Some(counters.remove(&collection.id).unwrap_or_default());
    }
    Ok(())
}

/// The numbers and price totals of one collection, including its nested collections.
pub async fn collection_totals(
    pool: &PgPool,
    owner_id: &str,
    collection_id: &str,
    visibilities: Option<&[String]>,
) -> Result<CollectionTotalsDto, ApiError> {
    let counters = count(pool, owner_id, &[collection_id], visibilities).await?;
    let sum = price_sum_sql();
    let rows: Vec<(String, String, BigDecimal)> = sqlx::query_as(&format!(
        "{TREE} SELECT label, currency, total FROM ( \
             SELECT COALESCE(d.label, '') AS label, TRIM(COALESCE(d.currency, '')) AS currency, \
                    {sum} AS total \
             FROM tree \
             INNER JOIN koi_item i ON i.collection_id = tree.id \
             INNER JOIN koi_datum d ON d.item_id = i.id \
             WHERE d.type = 'price' AND ($3::text[] IS NULL \
                 OR (i.final_visibility = ANY($3) AND d.final_visibility = ANY($3))) \
             GROUP BY 1, 2 \
         ) totals \
         ORDER BY LOWER(label), label, currency = '', currency"
    ))
    .bind([collection_id])
    .bind(owner_id)
    .bind(visibilities)
    .fetch_all(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    Ok(CollectionTotalsDto {
        counters: counters.into_values().next().unwrap_or_default(),
        prices: group_by_label(rows),
    })
}

/// A kind of list besides collections: its table, the table of its entries, and their parent.
#[derive(Debug, Clone, Copy)]
pub enum CountedLists {
    Wishlists,
    Albums,
}

/// The numbers of nested lists and of entries of the lists `ids`, as far as they have one of the
/// `visibilities`.
pub async fn count_in_lists(
    pool: &PgPool,
    owner_id: &str,
    lists: CountedLists,
    ids: &[&str],
    visibilities: &[String],
) -> Result<HashMap<String, CollectionCountersDto>, ApiError> {
    let (list, entry, parent) = match lists {
        CountedLists::Wishlists => ("koi_wishlist", "koi_wish", "wishlist_id"),
        CountedLists::Albums => ("koi_album", "koi_photo", "album_id"),
    };
    let rows: Vec<(String, i64, i64)> = sqlx::query_as(&format!(
        "WITH RECURSIVE tree (root_id, id) AS ( \
             SELECT id, id FROM {list} WHERE id = ANY($1::bpchar[]) AND owner_id = $2 \
             UNION \
             SELECT tree.root_id, l.id FROM tree INNER JOIN {list} l ON l.parent_id = tree.id \
             WHERE l.owner_id = $2 AND l.final_visibility = ANY($3) \
         ) \
         SELECT tree.root_id, COUNT(*) - 1, SUM(( \
             SELECT COUNT(*) FROM {entry} e \
             WHERE e.{parent} = tree.id AND e.final_visibility = ANY($3) \
         ))::bigint \
         FROM tree GROUP BY tree.root_id"
    ))
    .bind(ids)
    .bind(owner_id)
    .bind(visibilities)
    .fetch_all(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    Ok(counters_by_id(rows))
}

/// The numbers of all collections and items of a user.
pub async fn count_all(pool: &PgPool, owner_id: &str) -> Result<CollectionCountersDto, ApiError> {
    let (collections, items) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM koi_collection WHERE owner_id = $1), \
                (SELECT COUNT(*) FROM koi_item WHERE owner_id = $1 AND collection_id IS NOT NULL)",
    )
    .bind(owner_id)
    .fetch_one(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    Ok(CollectionCountersDto { collections, items })
}

async fn count(
    pool: &PgPool,
    owner_id: &str,
    ids: &[&str],
    visibilities: Option<&[String]>,
) -> Result<HashMap<String, CollectionCountersDto>, ApiError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(String, i64, i64)> = sqlx::query_as(&format!(
        "{TREE} SELECT tree.root_id, COUNT(*) - 1, SUM(( \
             SELECT COUNT(*) FROM koi_item i WHERE i.collection_id = tree.id \
                 AND ($3::text[] IS NULL OR i.final_visibility = ANY($3)) \
         ))::bigint \
         FROM tree GROUP BY tree.root_id"
    ))
    .bind(ids)
    .bind(owner_id)
    .bind(visibilities)
    .fetch_all(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    Ok(counters_by_id(rows))
}

fn counters_by_id(rows: Vec<(String, i64, i64)>) -> HashMap<String, CollectionCountersDto> {
    rows.into_iter()
        .map(|(id, collections, items)| (id, CollectionCountersDto { collections, items }))
        .collect()
}

/// `rows` are labels, currencies and totals, sorted by label.
fn group_by_label(rows: Vec<(String, String, BigDecimal)>) -> Vec<PriceTotalDto> {
    let mut totals: Vec<PriceTotalDto> = Vec::new();
    for (label, currency, total) in rows {
        let amount = PriceAmountDto {
            currency: (!currency.is_empty()).then_some(currency),
            value: total.normalized().to_plain_string(),
        };
        match totals.last_mut().filter(|last| last.label == label) {
            Some(last) => last.amounts.push(amount),
            None => totals.push(PriceTotalDto {
                label,
                amounts: vec![amount],
            }),
        }
    }
    totals
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_with_the_same_label_belong_together() {
        let rows = [
            ("Paid", "EUR", "1137.00"),
            ("Paid", "USD", "0.30"),
            ("Paid", "", "100"),
            ("Value", "EUR", "-2.5"),
        ]
        .map(|(label, currency, total)| (label.into(), currency.into(), total.parse().unwrap()));
        let amount = |currency: Option<&str>, value: &str| PriceAmountDto {
            currency: currency.map(Into::into),
            value: value.into(),
        };
        assert_eq!(
            group_by_label(rows.into()),
            [
                PriceTotalDto {
                    label: "Paid".into(),
                    amounts: vec![
                        amount(Some("EUR"), "1137"),
                        amount(Some("USD"), "0.3"),
                        amount(None, "100"),
                    ],
                },
                PriceTotalDto {
                    label: "Value".into(),
                    amounts: vec![amount(Some("EUR"), "-2.5")],
                },
            ]
        );
    }
}
