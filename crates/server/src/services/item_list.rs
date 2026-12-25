//! The items of a collection or a tag, in the order that its owner has chosen.

use koillection_shared::{ItemLinkDto, ItemNeighboursDto};
use sqlx::{PgPool, Postgres, QueryBuilder};

use crate::api::error::ApiError;
use crate::models::item::ItemRow;
use crate::routes::items::{
    push_item_order_clause, push_item_sort_join, ITEM_SELECT_COLUMNS_ALIASED,
};

#[derive(Clone, Copy)]
pub enum ItemList<'a> {
    Collection(&'a str),
    Tag(&'a str),
}

/// All items of the list that a visitor may see.
pub async fn visible_items(
    pool: &PgPool,
    owner_id: &str,
    list: ItemList<'_>,
    visibilities: &[String],
) -> Result<Vec<ItemRow>, ApiError> {
    let mut query = QueryBuilder::new(format!("SELECT {ITEM_SELECT_COLUMNS_ALIASED}"));
    let order = item_order(pool, owner_id, list).await?;
    push_items(&mut query, owner_id, list, &order, Some(visibilities));
    order.push(&mut query);
    query
        .build_query_as()
        .fetch_all(pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))
}

/// The items before and after an item of the list.
///
/// `visibilities` limits the list to what a visitor may see; `None` is for the owner.
pub async fn item_neighbours(
    pool: &PgPool,
    owner_id: &str,
    list: ItemList<'_>,
    item_id: &str,
    visibilities: Option<&[String]>,
) -> Result<ItemNeighboursDto, ApiError> {
    let mut query = QueryBuilder::new(
        "SELECT previous_id, previous_name, next_id, next_name FROM ( \
             SELECT i.id, LAG(i.id) OVER w AS previous_id, LAG(i.name) OVER w AS previous_name, \
                    LEAD(i.id) OVER w AS next_id, LEAD(i.name) OVER w AS next_name",
    );
    let order = item_order(pool, owner_id, list).await?;
    push_items(&mut query, owner_id, list, &order, visibilities);
    query.push(" WINDOW w AS (");
    order.push(&mut query);
    query.push(")) items WHERE id = ");
    query.push_bind(item_id).push("::bpchar");

    type Row = (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let row: Option<Row> = query
        .build_query_as()
        .fetch_optional(pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    let link = |id: Option<String>, name: Option<String>| {
        Some(ItemLinkDto {
            id: id?,
            name: name?,
        })
    };
    Ok(row
        .map(
            |(previous_id, previous_name, next_id, next_name)| ItemNeighboursDto {
                previous: link(previous_id, previous_name),
                next: link(next_id, next_name),
            },
        )
        .unwrap_or_default())
}

// The type of the ids matters: with `text` the indexes could not be used.
fn push_items<'a>(
    query: &mut QueryBuilder<'a, Postgres>,
    owner_id: &'a str,
    list: ItemList<'a>,
    order: &ItemOrder,
    visibilities: Option<&[String]>,
) {
    query.push(" FROM koi_item i");
    push_item_sort_join(query, order.property.as_deref(), visibilities);
    query.push(" WHERE i.owner_id = ");
    query.push_bind(owner_id).push("::bpchar");
    match list {
        ItemList::Collection(id) => {
            query.push(" AND i.collection_id = ");
            query.push_bind(id).push("::bpchar");
        }
        ItemList::Tag(id) => {
            query.push(" AND i.id IN (SELECT item_id FROM koi_item_tag WHERE tag_id = ");
            query.push_bind(id).push("::bpchar)");
        }
    }
    if let Some(visibilities) = visibilities {
        query.push(" AND i.final_visibility = ANY(");
        query.push_bind(visibilities.to_vec()).push(")");
    }
}

/// The order that the owner has chosen for a list.
#[derive(Default, sqlx::FromRow)]
struct ItemOrder {
    #[sqlx(rename = "sorting_property")]
    property: Option<String>,
    #[sqlx(rename = "sorting_direction")]
    direction: Option<String>,
}

impl ItemOrder {
    fn push(&self, query: &mut QueryBuilder<'_, Postgres>) {
        push_item_order_clause(query, self.property.as_deref(), self.direction.as_deref());
    }
}

async fn item_order(
    pool: &PgPool,
    owner_id: &str,
    list: ItemList<'_>,
) -> Result<ItemOrder, ApiError> {
    let (table, id) = match list {
        ItemList::Collection(id) => ("koi_collection", id),
        ItemList::Tag(id) => ("koi_tag", id),
    };
    let order: Option<ItemOrder> = sqlx::query_as(&format!(
        "SELECT c.sorting_property, c.sorting_direction FROM {table} l \
         INNER JOIN koi_display_configuration c ON c.id = l.items_display_configuration_id \
         WHERE l.id = $1 AND l.owner_id = $2"
    ))
    .bind(id)
    .bind(owner_id)
    .fetch_optional(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    Ok(order.unwrap_or_default())
}
