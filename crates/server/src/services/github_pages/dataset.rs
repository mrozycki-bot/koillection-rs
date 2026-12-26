//! Selects what an export publishes, and decides whether the user has agreed to it.
//!
//! Visibility warnings and the export itself both go through [`assemble`] and
//! [`non_public_elements`], so a warning list always describes exactly the data that would be
//! published.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::str::FromStr;

use chrono::NaiveDateTime;
use koillection_shared::{ReservedLabel, SortingDirection, VisibilityWarningItemDto};
use ring::digest::{digest, SHA256};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection};

use crate::routes::items::{sort_field, sort_value_columns};

use super::site_builder::{
    ExportAlbum, ExportCollection, ExportDataset, ExportDatum, ExportItem, ExportPhoto, ExportTag,
    ExportWish, ExportWishlist,
};

const PUBLIC: &str = "public";

/// What the user chose to export.
#[derive(Debug, Clone, Default)]
pub struct ExportSelection {
    pub collection_ids: Vec<String>,
    pub wishlist_ids: Vec<String>,
    pub album_ids: Vec<String>,
    pub public_only: bool,
}

/// A collection, wishlist or album (`title` is the wishlist's name).
#[derive(Debug, Clone, FromRow)]
pub struct ContainerRow {
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
    pub color: String,
    pub image: Option<String>,
    pub final_visibility: String,
    pub created_at: NaiveDateTime,
}

#[derive(Debug, Clone, FromRow)]
pub struct ItemRow {
    pub id: String,
    pub collection_id: Option<String>,
    pub name: String,
    pub quantity: i32,
    pub description: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub image_large_thumbnail: Option<String>,
    pub final_visibility: String,
    pub created_at: NaiveDateTime,
}

#[derive(Debug, Clone, FromRow)]
pub struct TagRow {
    pub item_id: String,
    pub id: String,
    pub label: String,
    pub color: Option<String>,
    pub visibility: String,
}

#[derive(Debug, Clone, FromRow)]
pub struct DatumRow {
    pub id: String,
    pub item_id: Option<String>,
    pub collection_id: Option<String>,
    #[sqlx(rename = "type")]
    pub datum_type: String,
    pub label: Option<String>,
    pub value: Option<String>,
    pub currency: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub image_large_thumbnail: Option<String>,
    pub file: Option<String>,
    pub video: Option<String>,
    pub original_filename: Option<String>,
    pub final_visibility: String,
}

#[derive(Debug, Clone, FromRow)]
pub struct WishRow {
    pub id: String,
    pub wishlist_id: Option<String>,
    pub name: String,
    pub url: Option<String>,
    pub price: Option<String>,
    pub currency: Option<String>,
    pub comment: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub final_visibility: String,
}

#[derive(Debug, Clone, FromRow)]
pub struct PhotoRow {
    pub id: String,
    pub album_id: Option<String>,
    pub title: String,
    pub comment: Option<String>,
    pub place: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub taken_at: Option<NaiveDateTime>,
    pub final_visibility: String,
}

/// The order that the owner has chosen for a list.
#[derive(Debug, Clone, Default)]
pub struct ListOrder {
    pub property: Option<String>,
    pub descending: bool,
}

impl ListOrder {
    /// Without a setting, lists are sorted by name.
    fn new(property: Option<String>, direction: Option<String>) -> Self {
        let direction = direction.and_then(|d| SortingDirection::from_str(&d).ok());
        Self {
            property,
            descending: matches!(direction, Some(SortingDirection::Desc)),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CollectionOrders {
    pub children: ListOrder,
    pub items: ListOrder,
}

/// A field by which the items of its collection are sorted.
#[derive(Debug, Clone, FromRow)]
pub struct SortValueRow {
    pub item_id: String,
    /// Values that are not numbers come after all numbers.
    pub is_number: bool,
    /// Rises with the value. Only compared, because it depends on values that are not published.
    pub rank: i64,
    pub final_visibility: String,
}

/// The owner's rows as stored, before selection and visibility filtering.
#[derive(Debug, Clone, Default)]
pub struct RawRows {
    pub root_order: ListOrder,
    pub root_wishlists_order: ListOrder,
    pub root_albums_order: ListOrder,
    /// By the id of the collection.
    pub orders: HashMap<String, CollectionOrders>,
    pub collections: Vec<ContainerRow>,
    pub items: Vec<ItemRow>,
    /// Of several fields of an item, the first one counts that may be published.
    pub sort_values: Vec<SortValueRow>,
    pub tags: Vec<TagRow>,
    /// `(item_id, related_item_id)`
    pub related: Vec<(String, String)>,
    pub data: Vec<DatumRow>,
    pub wishlists: Vec<ContainerRow>,
    pub wishes: Vec<WishRow>,
    pub albums: Vec<ContainerRow>,
    pub photos: Vec<PhotoRow>,
}

/// Loads the rows needed for `selection`, without tags, wishlists and albums while the owner has
/// switched them off. They are then neither published nor listed for confirmation. Run it inside a
/// repeatable-read transaction so that all tables come from one snapshot.
///
/// Every query needs a unique order. Otherwise pages change although the data did not.
pub async fn load_raw_rows(
    conn: &mut PgConnection,
    owner_id: &str,
    selection: &ExportSelection,
) -> Result<RawRows, String> {
    let mut raw = RawRows::default();
    let (tags_enabled, wishlists_enabled, albums_enabled): (bool, bool, bool) = sqlx::query_as(
        "SELECT tags_feature_enabled, wishlists_feature_enabled, albums_feature_enabled \
         FROM koi_user WHERE id = $1",
    )
    .bind(owner_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| format!("DB error loading the settings of the owner: {e}"))?;

    if !selection.collection_ids.is_empty() {
        raw.collections = sqlx::query_as(
            "SELECT id, parent_id, title, color, image, final_visibility, created_at \
             FROM koi_collection WHERE owner_id = $1 ORDER BY title COLLATE koi_natural ASC, id ASC",
        )
        .bind(owner_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| format!("DB error loading collections: {e}"))?;

        raw.items = sqlx::query_as(
            "SELECT id, collection_id, name, quantity, description, image, \
             image_small_thumbnail, image_large_thumbnail, final_visibility, created_at \
             FROM koi_item WHERE owner_id = $1 ORDER BY name COLLATE koi_natural ASC, id ASC",
        )
        .bind(owner_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| format!("DB error loading items: {e}"))?;

        load_orders(&mut *conn, owner_id, &mut raw).await?;

        if tags_enabled {
            raw.tags = sqlx::query_as(
                "SELECT it.item_id, t.id, t.label, tc.color, t.visibility \
                 FROM koi_item_tag it \
                 INNER JOIN koi_tag t ON t.id = it.tag_id \
                 LEFT JOIN koi_tag_category tc ON tc.id = t.category_id \
                 WHERE t.owner_id = $1 ORDER BY t.label COLLATE koi_natural ASC, t.id ASC",
            )
            .bind(owner_id)
            .fetch_all(&mut *conn)
            .await
            .map_err(|e| format!("DB error loading tags: {e}"))?;
        }

        raw.related = sqlx::query_as(
            "SELECT r.item_id, r.related_item_id \
             FROM koi_item_related_item r \
             INNER JOIN koi_item i ON i.id = r.item_id \
             INNER JOIN koi_item related ON related.id = r.related_item_id \
             WHERE i.owner_id = $1 ORDER BY related.name COLLATE koi_natural ASC, related.id ASC",
        )
        .bind(owner_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| format!("DB error loading related items: {e}"))?;

        raw.data = sqlx::query_as(
            "SELECT id, item_id, collection_id, type, label, value, currency, image, \
             image_small_thumbnail, image_large_thumbnail, file, video, original_filename, \
             final_visibility \
             FROM koi_datum WHERE owner_id = $1 ORDER BY position ASC NULLS LAST, created_at ASC, id ASC",
        )
        .bind(owner_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| format!("DB error loading datum rows: {e}"))?;
    }

    if wishlists_enabled && !selection.wishlist_ids.is_empty() {
        raw.wishlists = sqlx::query_as(
            "SELECT id, parent_id, name AS title, color, image, final_visibility, created_at \
             FROM koi_wishlist WHERE owner_id = $1 ORDER BY name COLLATE koi_natural ASC, id ASC",
        )
        .bind(owner_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| format!("DB error loading wishlists: {e}"))?;

        raw.root_wishlists_order = load_root_order(&mut *conn, owner_id, "wishlists").await?;

        raw.wishes = sqlx::query_as(
            "SELECT id, wishlist_id, name, url, price, currency, comment, image, \
             image_small_thumbnail, final_visibility \
             FROM koi_wish WHERE owner_id = $1 ORDER BY position ASC, name COLLATE koi_natural ASC, id ASC",
        )
        .bind(owner_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| format!("DB error loading wishes: {e}"))?;
    }

    if albums_enabled && !selection.album_ids.is_empty() {
        raw.albums = sqlx::query_as(
            "SELECT id, parent_id, title, color, image, final_visibility, created_at \
             FROM koi_album WHERE owner_id = $1 ORDER BY title COLLATE koi_natural ASC, id ASC",
        )
        .bind(owner_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| format!("DB error loading albums: {e}"))?;

        raw.root_albums_order = load_root_order(&mut *conn, owner_id, "albums").await?;

        raw.photos = sqlx::query_as(
            "SELECT id, album_id, title, comment, place, image, image_small_thumbnail, \
             taken_at, final_visibility \
             FROM koi_photo WHERE owner_id = $1 ORDER BY taken_at DESC NULLS LAST, title COLLATE koi_natural ASC, id ASC",
        )
        .bind(owner_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| format!("DB error loading photos: {e}"))?;
    }

    Ok(raw)
}

/// `list` is `collections`, `wishlists` or `albums`.
async fn load_root_order(
    conn: &mut PgConnection,
    owner_id: &str,
    list: &str,
) -> Result<ListOrder, String> {
    let row: Option<(Option<String>, String)> = sqlx::query_as(&format!(
        "SELECT o.sorting_property, o.sorting_direction FROM koi_user u \
         INNER JOIN koi_display_configuration o ON o.id = u.{list}_display_configuration_id \
         WHERE u.id = $1"
    ))
    .bind(owner_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| format!("DB error loading the order of the {list}: {e}"))?;
    Ok(row
        .map(|(property, direction)| ListOrder::new(property, Some(direction)))
        .unwrap_or_default())
}

async fn load_orders(
    conn: &mut PgConnection,
    owner_id: &str,
    raw: &mut RawRows,
) -> Result<(), String> {
    raw.root_order = load_root_order(&mut *conn, owner_id, "collections").await?;

    type Row = (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT c.id, children.sorting_property, children.sorting_direction, \
                items.sorting_property, items.sorting_direction \
         FROM koi_collection c \
         LEFT JOIN koi_display_configuration children \
             ON children.id = c.children_display_configuration_id \
         LEFT JOIN koi_display_configuration items ON items.id = c.items_display_configuration_id \
         WHERE c.owner_id = $1",
    )
    .bind(owner_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| format!("DB error loading the orders of the collections: {e}"))?;
    raw.orders = rows
        .into_iter()
        .map(
            |(id, property, direction, items_property, items_direction)| {
                let orders = CollectionOrders {
                    children: ListOrder::new(property, direction),
                    items: ListOrder::new(items_property, items_direction),
                };
                (id.trim().to_string(), orders)
            },
        )
        .collect();

    // The same values as in `push_item_sort_join`
    let columns = sort_value_columns();
    raw.sort_values = sqlx::query_as(&format!(
        "SELECT i.id AS item_id, v.number IS NOT NULL AS is_number, \
                DENSE_RANK() OVER (ORDER BY v.number, v.text) AS rank, d.final_visibility \
         FROM koi_item i \
         INNER JOIN koi_collection c ON c.id = i.collection_id \
         INNER JOIN koi_display_configuration o ON o.id = c.items_display_configuration_id \
         INNER JOIN koi_datum d ON d.item_id = i.id AND d.label = TRIM(o.sorting_property) \
         CROSS JOIN LATERAL (SELECT {columns}) v \
         WHERE i.owner_id = $1 ORDER BY i.id, d.position ASC NULLS LAST, d.id ASC"
    ))
    .bind(owner_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| format!("DB error loading the values to sort by: {e}"))?;
    Ok(())
}

/// The data to publish, plus what public-only mode left out.
#[derive(Debug, Clone, Default)]
pub struct AssembledExport {
    pub dataset: ExportDataset,
    pub skipped_non_public: usize,
    /// Directly selected collections, wishlists and albums skipped by public-only mode.
    pub skipped_roots: Vec<VisibilityWarningItemDto>,
}

/// Applies the selection and, in public-only mode, the visibility filter.
pub fn assemble(raw: RawRows, selection: &ExportSelection) -> AssembledExport {
    let mut out = AssembledExport::default();
    let skip = |visibility: &str| selection.public_only && visibility != PUBLIC;

    // 1. Collections, items, tags, related items and custom data
    let mut created_at: HashMap<String, NaiveDateTime> = HashMap::new();
    for row in raw
        .collections
        .iter()
        .chain(&raw.wishlists)
        .chain(&raw.albums)
    {
        created_at.insert(row.id.trim().to_string(), row.created_at);
    }
    let (collections, kept_cols) = select_containers(
        raw.collections,
        &selection.collection_ids,
        "collection",
        selection.public_only,
        &mut out,
    );
    out.dataset.root_collection_ids = root_ids(&collections, &kept_cols);

    let mut kept_items: HashSet<String> = HashSet::new();
    for row in raw.items {
        let Some(collection_id) = trimmed(row.collection_id) else {
            continue;
        };
        if !kept_cols.contains(&collection_id) {
            continue;
        }
        if skip(&row.final_visibility) {
            out.skipped_non_public += 1;
            continue;
        }
        let id = row.id.trim().to_string();
        created_at.insert(id.clone(), row.created_at);
        kept_items.insert(id.clone());
        out.dataset.items.push(ExportItem {
            position: 0,
            id,
            collection_id,
            name: row.name,
            quantity: row.quantity,
            description: row.description,
            image: row.image,
            image_small_thumbnail: row.image_small_thumbnail,
            image_large_thumbnail: row.image_large_thumbnail,
            tags: vec![],
            data: vec![],
            related_item_ids: vec![],
            visibility: row.final_visibility,
        });
    }

    let mut tags_by_item: HashMap<String, Vec<ExportTag>> = HashMap::new();
    let mut seen_labels: HashSet<String> = HashSet::new();
    for row in raw.tags {
        let item_id = row.item_id.trim().to_string();
        if !kept_items.contains(&item_id) || skip(&row.visibility) {
            continue;
        }
        if seen_labels.insert(row.label.clone()) {
            out.dataset.tag_labels.push(row.label.clone());
        }
        tags_by_item.entry(item_id).or_default().push(ExportTag {
            id: row.id.trim().to_string(),
            label: row.label,
            color: row.color,
            visibility: row.visibility,
        });
    }

    // Only links between two exported items are kept, so they never add an element.
    let mut related_by_item: HashMap<String, Vec<String>> = HashMap::new();
    for (item_id, related_id) in raw.related {
        let (item_id, related_id) = (item_id.trim(), related_id.trim());
        if kept_items.contains(item_id) && kept_items.contains(related_id) {
            related_by_item
                .entry(item_id.to_string())
                .or_default()
                .push(related_id.to_string());
        }
    }

    let mut data_by_col: HashMap<String, Vec<ExportDatum>> = HashMap::new();
    let mut data_by_item: HashMap<String, Vec<ExportDatum>> = HashMap::new();
    for row in raw.data {
        if skip(&row.final_visibility) {
            continue;
        }
        let owner = if let Some(item_id) = trimmed(row.item_id) {
            kept_items
                .contains(&item_id)
                .then(|| data_by_item.entry(item_id).or_default())
        } else if let Some(collection_id) = trimmed(row.collection_id) {
            kept_cols
                .contains(&collection_id)
                .then(|| data_by_col.entry(collection_id).or_default())
        } else {
            None
        };
        if let Some(list) = owner {
            list.push(ExportDatum {
                id: row.id.trim().to_string(),
                datum_type: row.datum_type,
                label: row.label,
                value: row.value,
                currency: row.currency,
                image: row.image,
                image_small_thumbnail: row.image_small_thumbnail,
                image_large_thumbnail: row.image_large_thumbnail,
                file: row.file,
                video: row.video,
                original_filename: row.original_filename,
                visibility: row.final_visibility,
            });
        }
    }

    out.dataset.collections = collections
        .into_iter()
        .map(|c| ExportCollection {
            position: 0,
            data: data_by_col.remove(&c.id).unwrap_or_default(),
            id: c.id,
            parent_id: c.parent_id,
            title: c.title,
            color: c.color,
            image: c.image,
            visibility: c.final_visibility,
        })
        .collect();
    for item in &mut out.dataset.items {
        item.tags = tags_by_item.remove(&item.id).unwrap_or_default();
        item.related_item_ids = related_by_item.remove(&item.id).unwrap_or_default();
        item.data = data_by_item.remove(&item.id).unwrap_or_default();
    }

    // Only published values may influence the order, because the pages show it
    let mut sort_values: HashMap<String, SortValueRow> = HashMap::new();
    for row in raw.sort_values {
        if !skip(&row.final_visibility) {
            sort_values
                .entry(row.item_id.trim().to_string())
                .or_insert(row);
        }
    }
    sort_items(
        &mut out.dataset.items,
        &raw.orders,
        &sort_values,
        &created_at,
    );
    sort_collections(&mut out.dataset, &raw.root_order, &raw.orders, &created_at);

    // 2. Wishlists and wishes
    let (wishlists, kept_wishlists) = select_containers(
        raw.wishlists,
        &selection.wishlist_ids,
        "wishlist",
        selection.public_only,
        &mut out,
    );
    out.dataset.root_wishlist_ids = root_ids(&wishlists, &kept_wishlists);
    out.dataset.wishlists = wishlists
        .into_iter()
        .map(|w| ExportWishlist {
            id: w.id,
            parent_id: w.parent_id,
            name: w.title,
            color: w.color,
            image: w.image,
            visibility: w.final_visibility,
        })
        .collect();
    for row in raw.wishes {
        let Some(wishlist_id) = trimmed(row.wishlist_id) else {
            continue;
        };
        if !kept_wishlists.contains(&wishlist_id) {
            continue;
        }
        if skip(&row.final_visibility) {
            out.skipped_non_public += 1;
            continue;
        }
        out.dataset.wishes.push(ExportWish {
            id: row.id.trim().to_string(),
            wishlist_id,
            name: row.name,
            url: row.url,
            price: row.price,
            currency: row.currency,
            comment: row.comment,
            image: row.image,
            image_small_thumbnail: row.image_small_thumbnail,
            visibility: row.final_visibility,
        });
    }

    let numbers = Numbers::count(
        out.dataset.wishlists.iter().map(|w| (&w.id, &w.parent_id)),
        out.dataset.wishes.iter().map(|w| &w.wishlist_id),
    );
    sort_lists(
        &mut out.dataset.root_wishlist_ids,
        &raw.root_wishlists_order,
        &numbers,
        &created_at,
    );

    // 3. Albums and photos
    let (albums, kept_albums) = select_containers(
        raw.albums,
        &selection.album_ids,
        "album",
        selection.public_only,
        &mut out,
    );
    out.dataset.root_album_ids = root_ids(&albums, &kept_albums);
    out.dataset.albums = albums
        .into_iter()
        .map(|a| ExportAlbum {
            id: a.id,
            parent_id: a.parent_id,
            title: a.title,
            color: a.color,
            image: a.image,
            visibility: a.final_visibility,
        })
        .collect();
    for row in raw.photos {
        let Some(album_id) = trimmed(row.album_id) else {
            continue;
        };
        if !kept_albums.contains(&album_id) {
            continue;
        }
        if skip(&row.final_visibility) {
            out.skipped_non_public += 1;
            continue;
        }
        out.dataset.photos.push(ExportPhoto {
            id: row.id.trim().to_string(),
            album_id,
            title: row.title,
            comment: row.comment,
            place: row.place,
            image: row.image,
            image_small_thumbnail: row.image_small_thumbnail,
            taken_at: row.taken_at,
            visibility: row.final_visibility,
        });
    }
    let numbers = Numbers::count(
        out.dataset.albums.iter().map(|a| (&a.id, &a.parent_id)),
        out.dataset.photos.iter().map(|p| &p.album_id),
    );
    sort_lists(
        &mut out.dataset.root_album_ids,
        &raw.root_albums_order,
        &numbers,
        &created_at,
    );

    out
}

/// Sorts by `key` and leaves equal entries in their order, also if the direction is descending.
fn sort_by<T, K: Ord>(entries: &mut [T], descending: bool, key: impl Fn(&T) -> K) {
    if descending {
        entries.sort_by_key(|entry| Reverse(key(entry)));
    } else {
        entries.sort_by_key(key);
    }
}

/// Sets the positions of items that are sorted by name, like `push_item_order_clause`.
fn sort_items(
    items: &mut [ExportItem],
    orders: &HashMap<String, CollectionOrders>,
    sort_values: &HashMap<String, SortValueRow>,
    created_at: &HashMap<String, NaiveDateTime>,
) {
    let mut lists: HashMap<String, Vec<&mut ExportItem>> = HashMap::new();
    for item in items {
        lists
            .entry(item.collection_id.clone())
            .or_default()
            .push(item);
    }
    for (collection_id, mut list) in lists {
        let default = ListOrder::default();
        let order = orders.get(&collection_id).map_or(&default, |o| &o.items);
        let descending = order.descending;
        let property = order.property.as_deref();
        if sort_field(property).is_some() {
            sort_by(&mut list, descending, |i| {
                sort_values.get(&i.id).map(|v| v.rank)
            });
            // In both directions: numbers, texts, items without the field
            list.sort_by_key(|i| sort_values.get(&i.id).map_or(2, |v| u8::from(!v.is_number)));
        } else {
            match property.map(str::trim) {
                Some(ReservedLabel::QUANTITY) => sort_by(&mut list, descending, |i| i.quantity),
                Some("createdAt" | "created_at") => sort_by(&mut list, descending, |i| {
                    (created_at.get(&i.id).copied(), i.id.clone())
                }),
                _ if descending => list.reverse(),
                _ => {}
            }
        }
        for (position, item) in list.into_iter().enumerate() {
            item.position = position;
        }
    }
}

/// How many published lists and entries are in each collection, wishlist or album, on all levels.
#[derive(Default)]
struct Numbers {
    children: HashMap<String, usize>,
    entries: HashMap<String, usize>,
}

impl Numbers {
    /// `lists` are ids and parents, `entries` the lists in which the entries are.
    fn count<'a>(
        lists: impl Iterator<Item = (&'a String, &'a Option<String>)>,
        entries: impl Iterator<Item = &'a String>,
    ) -> Self {
        let parents: HashMap<&String, &Option<String>> = lists.collect();
        let ancestors = |id: &String| {
            let parent = |id: &String| parents.get(id).and_then(|parent| parent.as_ref());
            let mut found: Vec<&String> = Vec::new();
            let mut next = parent(id);
            while let Some(id) = next.filter(|id| parents.contains_key(id) && !found.contains(id)) {
                next = parent(id);
                found.push(id);
            }
            found
        };
        let mut numbers = Self::default();
        for id in parents.keys() {
            for ancestor in ancestors(id) {
                *numbers.children.entry(ancestor.clone()).or_default() += 1;
            }
        }
        for list in entries {
            for id in ancestors(list).into_iter().chain([list]) {
                *numbers.entries.entry(id.clone()).or_default() += 1;
            }
        }
        numbers
    }
}

/// Sorts lists that are sorted by name, like the order clauses of the lists in the app.
fn sort_lists(
    ids: &mut [String],
    order: &ListOrder,
    numbers: &Numbers,
    created_at: &HashMap<String, NaiveDateTime>,
) {
    match order.property.as_deref() {
        Some(ReservedLabel::NUMBER_OF_ITEMS) => {
            sort_by(ids, order.descending, |id| numbers.entries.get(id).copied());
        }
        Some(ReservedLabel::NUMBER_OF_CHILDREN) => {
            sort_by(ids, order.descending, |id| {
                numbers.children.get(id).copied()
            });
        }
        Some("createdAt" | "created_at") => sort_by(ids, order.descending, |id| {
            (created_at.get(id).copied(), id.clone())
        }),
        _ if order.descending => ids.reverse(),
        _ => {}
    }
}

/// Sorts the root collections and sets the positions of the subcollections, like
/// `collection_order_clause`. The numbers of entries only count what is published.
fn sort_collections(
    dataset: &mut ExportDataset,
    root_order: &ListOrder,
    orders: &HashMap<String, CollectionOrders>,
    created_at: &HashMap<String, NaiveDateTime>,
) {
    let numbers = Numbers::count(
        dataset.collections.iter().map(|c| (&c.id, &c.parent_id)),
        dataset.items.iter().map(|i| &i.collection_id),
    );
    let sort = |ids: &mut Vec<String>, order: &ListOrder| {
        sort_lists(ids, order, &numbers, created_at);
    };
    sort(&mut dataset.root_collection_ids, root_order);
    let mut lists: HashMap<&str, Vec<String>> = HashMap::new();
    for collection in &dataset.collections {
        if let Some(parent_id) = collection.parent_id.as_deref() {
            lists
                .entry(parent_id)
                .or_default()
                .push(collection.id.clone());
        }
    }
    let mut positions: HashMap<String, usize> = HashMap::new();
    for (parent_id, mut ids) in lists {
        if let Some(orders) = orders.get(parent_id) {
            sort(&mut ids, &orders.children);
        }
        positions.extend(ids.into_iter().zip(0..));
    }
    for collection in &mut dataset.collections {
        collection.position = positions.get(&collection.id).copied().unwrap_or(0);
    }
}

fn trimmed(id: Option<String>) -> Option<String> {
    id.map(|s| s.trim().to_string())
}

/// Keeps the containers in the selected subtrees, with trimmed ids, and returns them with the set
/// of their ids. Containers dropped by public-only mode are recorded in `out`.
fn select_containers(
    rows: Vec<ContainerRow>,
    selected: &[String],
    kind: &str,
    public_only: bool,
    out: &mut AssembledExport,
) -> (Vec<ContainerRow>, HashSet<String>) {
    let rows: Vec<ContainerRow> = rows
        .into_iter()
        .map(|mut r| {
            r.id = r.id.trim().to_string();
            r.parent_id = trimmed(r.parent_id);
            r
        })
        .collect();
    let subtree = collect_subtree_ids(&rows, selected);

    let mut kept = Vec::new();
    let mut kept_ids = HashSet::new();
    for row in rows {
        if !subtree.contains(&row.id) {
            continue;
        }
        if public_only && row.final_visibility != PUBLIC {
            out.skipped_non_public += 1;
            if is_selected(selected, &row.id) {
                out.skipped_roots.push(VisibilityWarningItemDto {
                    kind: kind.to_string(),
                    id: row.id,
                    name: row.title,
                    visibility: row.final_visibility,
                    is_root_selection: true,
                });
            }
            continue;
        }
        kept_ids.insert(row.id.clone());
        kept.push(row);
    }
    (kept, kept_ids)
}

fn is_selected(selected: &[String], id: &str) -> bool {
    selected.iter().any(|s| s.trim() == id)
}

/// Ids of the containers whose parent is not exported.
fn root_ids(kept: &[ContainerRow], kept_ids: &HashSet<String>) -> Vec<String> {
    kept.iter()
        .filter(|c| c.parent_id.as_ref().is_none_or(|p| !kept_ids.contains(p)))
        .map(|c| c.id.clone())
        .collect()
}

fn collect_subtree_ids(rows: &[ContainerRow], selected_roots: &[String]) -> HashSet<String> {
    let mut children_by_parent: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut existing: HashSet<&str> = HashSet::new();
    for row in rows {
        existing.insert(&row.id);
        if let Some(parent_id) = &row.parent_id {
            children_by_parent
                .entry(parent_id)
                .or_default()
                .push(&row.id);
        }
    }

    let mut result: HashSet<String> = HashSet::new();
    let mut stack: Vec<&str> = selected_roots
        .iter()
        .map(|s| s.trim())
        .filter(|id| existing.contains(id))
        .collect();

    while let Some(curr) = stack.pop() {
        if !result.insert(curr.to_string()) {
            continue;
        }
        if let Some(children) = children_by_parent.get(curr) {
            stack.extend(children);
        }
    }
    result
}

/// Lists every non-public element in `dataset`, i.e. in the very data the site is built from.
/// Directly selected collections, wishlists and albums come first.
pub fn non_public_elements(
    dataset: &ExportDataset,
    selection: &ExportSelection,
) -> Vec<VisibilityWarningItemDto> {
    // Destructured without `..` so that a new kind of exported content cannot be added without
    // deciding here how its visibility is checked.
    let ExportDataset {
        root_collection_ids: _,
        collections,
        items,
        tag_labels: _,
        root_wishlist_ids: _,
        wishlists,
        wishes,
        root_album_ids: _,
        albums,
        photos,
    } = dataset;

    let mut found: Vec<VisibilityWarningItemDto> = Vec::new();
    let mut add = |kind: &str, id: &str, name: String, visibility: &str, root: bool| {
        if visibility != PUBLIC {
            found.push(VisibilityWarningItemDto {
                kind: kind.to_string(),
                id: id.to_string(),
                name,
                visibility: visibility.to_string(),
                is_root_selection: root,
            });
        }
    };
    let datum_name = |d: &ExportDatum, parent: &str| {
        let label = d.label.as_deref().filter(|l| !l.trim().is_empty());
        format!("{} (on {parent})", label.unwrap_or(&d.datum_type))
    };

    for c in collections {
        let root = is_selected(&selection.collection_ids, &c.id);
        add("collection", &c.id, c.title.clone(), &c.visibility, root);
        for d in &c.data {
            let name = datum_name(d, &c.title);
            add("datum", &d.id, name, &d.visibility, false);
        }
    }
    let mut seen_tags: HashSet<&str> = HashSet::new();
    for i in items {
        add("item", &i.id, i.name.clone(), &i.visibility, false);
        for d in &i.data {
            add("datum", &d.id, datum_name(d, &i.name), &d.visibility, false);
        }
        for t in &i.tags {
            if seen_tags.insert(&t.id) {
                add("tag", &t.id, t.label.clone(), &t.visibility, false);
            }
        }
    }
    for w in wishlists {
        let root = is_selected(&selection.wishlist_ids, &w.id);
        add("wishlist", &w.id, w.name.clone(), &w.visibility, root);
    }
    for w in wishes {
        add("wish", &w.id, w.name.clone(), &w.visibility, false);
    }
    for a in albums {
        let root = is_selected(&selection.album_ids, &a.id);
        add("album", &a.id, a.title.clone(), &a.visibility, root);
    }
    for p in photos {
        add("photo", &p.id, p.title.clone(), &p.visibility, false);
    }

    found.sort_by_key(|w| !w.is_root_selection);
    found
}

/// A non-public element the user agreed to publish. The visibility is part of the agreement: an
/// element confirmed while `internal` must be confirmed again once it is `private`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ConfirmedElement {
    pub kind: String,
    pub id: String,
    pub visibility: String,
}

pub type ConfirmedSet = BTreeSet<ConfirmedElement>;

fn confirmed_key(element: &VisibilityWarningItemDto) -> ConfirmedElement {
    ConfirmedElement {
        kind: element.kind.clone(),
        id: element.id.clone(),
        visibility: element.visibility.clone(),
    }
}

pub fn confirmation_set(non_public: &[VisibilityWarningItemDto]) -> ConfirmedSet {
    non_public.iter().map(confirmed_key).collect()
}

/// Reads the stored confirmations. Anything unreadable counts as no confirmation.
pub fn parse_confirmed(value: &serde_json::Value) -> ConfirmedSet {
    serde_json::from_value(value.clone()).unwrap_or_default()
}

/// The elements the user still has to confirm. An export may only proceed when this is empty.
pub fn unconfirmed_elements(
    non_public: &[VisibilityWarningItemDto],
    confirmed: &ConfirmedSet,
) -> Vec<VisibilityWarningItemDto> {
    non_public
        .iter()
        .filter(|e| !confirmed.contains(&confirmed_key(e)))
        .cloned()
        .collect()
}

/// Identifies the exact set of non-public elements shown to the user, and the repository they
/// would go to.
pub fn confirmation_token(repo_url: &str, non_public: &[VisibilityWarningItemDto]) -> String {
    let payload = serde_json::json!([repo_url, confirmation_set(non_public)]).to_string();
    digest(&SHA256, payload.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManualExportDecision {
    /// Nothing non-public is left to confirm.
    Proceed,
    /// The user just agreed to publish exactly this set.
    Confirm(ConfirmedSet),
    /// Ask the user about these elements.
    Ask {
        unconfirmed: Vec<VisibilityWarningItemDto>,
        token: String,
    },
}

/// Decides what a manual export request may do. When `token` is given it must match the current
/// non-public elements, so an element added after the list was shown is never confirmed unseen.
pub fn decide_manual_export(
    repo_url: &str,
    non_public: &[VisibilityWarningItemDto],
    confirmed: &ConfirmedSet,
    allow_non_public: bool,
    token: Option<&str>,
) -> ManualExportDecision {
    let unconfirmed = unconfirmed_elements(non_public, confirmed);
    if unconfirmed.is_empty() {
        return ManualExportDecision::Proceed;
    }
    let current = confirmation_token(repo_url, non_public);
    if allow_non_public && token.is_none_or(|t| t == current) {
        return ManualExportDecision::Confirm(confirmation_set(non_public));
    }
    ManualExportDecision::Ask {
        unconfirmed,
        token: current,
    }
}

/// The status message for an export that was stopped because of `unconfirmed` elements.
pub fn needs_confirmation_message(unconfirmed: &[VisibilityWarningItemDto]) -> String {
    const SHOWN: usize = 5;
    let mut names: Vec<String> = unconfirmed
        .iter()
        .take(SHOWN)
        .map(|w| {
            let kind = if w.kind == "datum" {
                "custom field"
            } else {
                &w.kind
            };
            format!("{kind} \"{}\" ({})", w.name, w.visibility)
        })
        .collect();
    if unconfirmed.len() > SHOWN {
        names.push(format!("and {} more", unconfirmed.len() - SHOWN));
    }
    format!(
        "Nothing was published: {} non-public element(s) need your confirmation first: {}. \
         A site published earlier is unchanged and may still show older content. \
         To publish them, open Tools > Export to GitHub Pages, click 'Export Now' and confirm. \
         To leave non-public content out, enable 'Respect public visibility only', save and export again.",
        unconfirmed.len(),
        names.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn container(id: &str, parent: Option<&str>, vis: &str) -> ContainerRow {
        ContainerRow {
            id: id.to_string(),
            parent_id: parent.map(str::to_string),
            title: format!("{id}-title"),
            color: "ffffff".to_string(),
            image: None,
            final_visibility: vis.to_string(),
            created_at: NaiveDateTime::default(),
        }
    }

    fn item(id: &str, collection: &str, vis: &str) -> ItemRow {
        ItemRow {
            id: id.to_string(),
            collection_id: Some(collection.to_string()),
            name: format!("{id}-name"),
            quantity: 1,
            description: None,
            image: None,
            image_small_thumbnail: None,
            image_large_thumbnail: None,
            final_visibility: vis.to_string(),
            created_at: NaiveDateTime::default(),
        }
    }

    fn datum(id: &str, item: Option<&str>, collection: Option<&str>, vis: &str) -> DatumRow {
        DatumRow {
            id: id.to_string(),
            item_id: item.map(str::to_string),
            collection_id: collection.map(str::to_string),
            datum_type: "price".to_string(),
            label: Some("Price paid".to_string()),
            value: Some("10".to_string()),
            currency: None,
            image: None,
            image_small_thumbnail: None,
            image_large_thumbnail: None,
            file: None,
            video: None,
            original_filename: None,
            final_visibility: vis.to_string(),
        }
    }

    fn tag(id: &str, item: &str, vis: &str) -> TagRow {
        TagRow {
            item_id: item.to_string(),
            id: id.to_string(),
            label: format!("{id}-label"),
            color: None,
            visibility: vis.to_string(),
        }
    }

    fn wish(id: &str, wishlist: &str, vis: &str) -> WishRow {
        WishRow {
            id: id.to_string(),
            wishlist_id: Some(wishlist.to_string()),
            name: id.to_string(),
            url: None,
            price: None,
            currency: None,
            comment: None,
            image: None,
            image_small_thumbnail: None,
            final_visibility: vis.to_string(),
        }
    }

    fn photo(id: &str, album: &str, vis: &str) -> PhotoRow {
        PhotoRow {
            id: id.to_string(),
            album_id: Some(album.to_string()),
            title: id.to_string(),
            comment: None,
            place: None,
            image: None,
            image_small_thumbnail: None,
            taken_at: None,
            final_visibility: vis.to_string(),
        }
    }

    fn selection(public_only: bool) -> ExportSelection {
        ExportSelection {
            collection_ids: vec!["c1".to_string()],
            wishlist_ids: vec!["w1".to_string()],
            album_ids: vec!["a1".to_string()],
            public_only,
        }
    }

    /// One public collection holding one public item.
    fn public_rows() -> RawRows {
        RawRows {
            collections: vec![container("c1", None, "public")],
            items: vec![item("i1", "c1", "public")],
            ..Default::default()
        }
    }

    fn non_public(raw: &RawRows) -> Vec<VisibilityWarningItemDto> {
        let sel = selection(false);
        non_public_elements(&assemble(raw.clone(), &sel).dataset, &sel)
    }

    fn kinds_and_ids(elements: &[VisibilityWarningItemDto]) -> Vec<(&str, &str)> {
        elements
            .iter()
            .map(|e| (e.kind.as_str(), e.id.as_str()))
            .collect()
    }

    /// What an automatic export would be blocked on, given a stored confirmation.
    fn blocked_on(raw: &RawRows, confirmed: &ConfirmedSet) -> Vec<(String, String)> {
        unconfirmed_elements(&non_public(raw), confirmed)
            .into_iter()
            .map(|e| (e.kind, e.id))
            .collect()
    }

    fn pair(kind: &str, id: &str) -> (String, String) {
        (kind.to_string(), id.to_string())
    }

    #[test]
    fn fully_public_content_needs_no_confirmation() {
        let mut raw = public_rows();
        raw.data = vec![datum("d1", Some("i1"), None, "public")];
        raw.tags = vec![tag("t1", "i1", "public")];
        assert!(blocked_on(&raw, &ConfirmedSet::new()).is_empty());
    }

    #[test]
    fn private_item_datum_and_tag_each_need_confirmation() {
        let none = ConfirmedSet::new();

        let mut raw = public_rows();
        raw.items.push(item("i2", "c1", "private"));
        assert_eq!(blocked_on(&raw, &none), [pair("item", "i2")]);

        let mut raw = public_rows();
        raw.data = vec![datum("d1", Some("i1"), None, "private")];
        assert_eq!(blocked_on(&raw, &none), [pair("datum", "d1")]);
        assert_eq!(non_public(&raw)[0].name, "Price paid (on i1-name)");

        let mut raw = public_rows();
        raw.data = vec![datum("d2", None, Some("c1"), "internal")];
        assert_eq!(blocked_on(&raw, &none), [pair("datum", "d2")]);

        let mut raw = public_rows();
        raw.items.push(item("i2", "c1", "public"));
        raw.tags = vec![tag("t1", "i1", "private"), tag("t1", "i2", "private")];
        assert_eq!(blocked_on(&raw, &none), [pair("tag", "t1")]);
    }

    #[test]
    fn every_exported_kind_is_reported_with_roots_first() {
        let raw = RawRows {
            collections: vec![
                container("c2", Some("c1"), "private"),
                container("c1", None, "private"),
            ],
            items: vec![item("i1", "c2", "private")],
            tags: vec![tag("t1", "i1", "private")],
            related: vec![],
            data: vec![datum("d1", Some("i1"), None, "private")],
            wishlists: vec![container("w1", None, "internal")],
            wishes: vec![wish("wish1", "w1", "internal")],
            albums: vec![container("a1", None, "private")],
            photos: vec![photo("p1", "a1", "private")],
            ..Default::default()
        };
        let found = non_public(&raw);
        assert_eq!(
            kinds_and_ids(&found),
            [
                ("collection", "c1"),
                ("wishlist", "w1"),
                ("album", "a1"),
                ("collection", "c2"),
                ("item", "i1"),
                ("datum", "d1"),
                ("tag", "t1"),
                ("wish", "wish1"),
                ("photo", "p1"),
            ]
        );
        assert_eq!(found.iter().filter(|e| e.is_root_selection).count(), 3);
    }

    #[test]
    fn unselected_or_unattached_content_is_neither_exported_nor_reported() {
        let mut raw = public_rows();
        raw.collections.push(container("other", None, "private"));
        raw.items.push(item("i9", "other", "private"));
        raw.data = vec![
            datum("d8", None, Some("other"), "private"),
            datum("d9", Some("i9"), None, "private"),
        ];
        raw.tags = vec![tag("t9", "i9", "private")];
        // A related item outside the selection is not pulled in.
        raw.related = vec![("i1".to_string(), "i9".to_string())];

        let sel = selection(false);
        let out = assemble(raw.clone(), &sel);
        assert_eq!(out.dataset.items.len(), 1);
        assert!(out.dataset.items[0].related_item_ids.is_empty());
        assert!(non_public(&raw).is_empty());
    }

    #[test]
    fn confirmation_covers_only_what_was_confirmed() {
        let mut raw = public_rows();
        raw.items.push(item("i2", "c1", "private"));
        let confirmed = confirmation_set(&non_public(&raw));
        assert!(blocked_on(&raw, &confirmed).is_empty());

        // Newly added private elements
        raw.items.push(item("i3", "c1", "private"));
        raw.data = vec![datum("d1", Some("i1"), None, "private")];
        assert_eq!(
            blocked_on(&raw, &confirmed),
            [pair("datum", "d1"), pair("item", "i3")]
        );
    }

    #[test]
    fn element_turned_private_after_confirmation_is_unconfirmed() {
        let mut raw = public_rows();
        raw.items.push(item("i2", "c1", "private"));
        let confirmed = confirmation_set(&non_public(&raw));

        raw.items[0].final_visibility = "private".to_string();
        assert_eq!(blocked_on(&raw, &confirmed), [pair("item", "i1")]);
    }

    #[test]
    fn confirmation_is_lost_once_an_element_was_exported_as_public() {
        let mut raw = public_rows();
        raw.items[0].final_visibility = "private".to_string();
        let first = confirmation_set(&non_public(&raw));

        // Exported while public: the export stores the current non-public set.
        raw.items[0].final_visibility = "public".to_string();
        assert!(blocked_on(&raw, &first).is_empty());
        let after_export = confirmation_set(&non_public(&raw));

        raw.items[0].final_visibility = "private".to_string();
        assert_eq!(blocked_on(&raw, &after_export), [pair("item", "i1")]);
    }

    #[test]
    fn internal_confirmation_does_not_cover_private() {
        let mut raw = public_rows();
        raw.items[0].final_visibility = "internal".to_string();
        let confirmed = confirmation_set(&non_public(&raw));
        raw.items[0].final_visibility = "private".to_string();
        assert_eq!(blocked_on(&raw, &confirmed), [pair("item", "i1")]);
    }

    #[test]
    fn missing_or_unreadable_stored_confirmation_confirms_nothing() {
        let mut raw = public_rows();
        raw.items[0].final_visibility = "private".to_string();
        for stored in [
            serde_json::json!([]),
            serde_json::json!(null),
            serde_json::json!({}),
            serde_json::json!(["i1"]),
        ] {
            assert_eq!(blocked_on(&raw, &parse_confirmed(&stored)).len(), 1);
        }
        let set = confirmation_set(&non_public(&raw));
        assert_eq!(parse_confirmed(&serde_json::to_value(&set).unwrap()), set);
    }

    #[test]
    fn public_only_excludes_every_non_public_element() {
        let mut raw = public_rows();
        raw.collections.push(container("c2", Some("c1"), "private"));
        raw.items.push(item("i2", "c1", "private"));
        raw.items.push(item("i3", "c2", "private"));
        raw.data = vec![
            datum("d1", Some("i1"), None, "private"),
            datum("d2", None, Some("c1"), "internal"),
            datum("d3", Some("i1"), None, "public"),
        ];
        raw.tags = vec![tag("t1", "i1", "private"), tag("t2", "i1", "public")];
        raw.related = vec![("i1".to_string(), "i2".to_string())];
        raw.wishlists = vec![container("w1", None, "public")];
        raw.wishes = vec![wish("wish1", "w1", "private")];
        raw.albums = vec![container("a1", None, "private")];
        raw.photos = vec![photo("p1", "a1", "private")];

        let sel = selection(true);
        let out = assemble(raw, &sel);
        assert!(non_public_elements(&out.dataset, &sel).is_empty());
        let ds = &out.dataset;
        assert_eq!(ds.collections.len(), 1);
        assert!(ds.collections[0].data.is_empty());
        assert_eq!(ds.items.len(), 1);
        assert_eq!(ds.items[0].data.len(), 1);
        assert_eq!(ds.items[0].data[0].id, "d3");
        assert_eq!(ds.items[0].tags.len(), 1);
        assert_eq!(ds.items[0].tags[0].id, "t2");
        assert!(ds.items[0].related_item_ids.is_empty());
        assert_eq!(ds.wishlists.len(), 1);
        assert!(ds.wishes.is_empty() && ds.albums.is_empty() && ds.photos.is_empty());
        // c2, i2, wish1 and a1; items and photos below a skipped parent are not counted.
        assert_eq!(out.skipped_non_public, 4);
        assert_eq!(kinds_and_ids(&out.skipped_roots), [("album", "a1")]);
    }

    fn order(property: &str, descending: bool) -> ListOrder {
        ListOrder {
            property: Some(property.to_string()),
            descending,
        }
    }

    /// The items of `c1` and the subcollections of `c1` as an export shows them.
    fn exported_order(raw: &RawRows, public_only: bool) -> (Vec<String>, Vec<String>) {
        let mut dataset = assemble(raw.clone(), &selection(public_only)).dataset;
        dataset.items.retain(|i| i.collection_id == "c1");
        dataset.items.sort_by_key(|i| i.position);
        dataset
            .collections
            .retain(|c| c.parent_id.as_deref() == Some("c1"));
        dataset.collections.sort_by_key(|c| c.position);
        (
            dataset.items.into_iter().map(|i| i.id).collect(),
            dataset.collections.into_iter().map(|c| c.id).collect(),
        )
    }

    #[test]
    fn items_follow_the_chosen_order() {
        let mut raw = public_rows();
        raw.items = ["i1", "i2", "i3", "i4"]
            .map(|id| item(id, "c1", "public"))
            .into();
        raw.items[1].quantity = 5;
        raw.items[3].created_at -= chrono::Duration::days(1);
        let mut sorted = |property: &str, descending: bool| {
            let items = order(property, descending);
            let orders = CollectionOrders {
                items,
                ..Default::default()
            };
            raw.orders = [("c1".to_string(), orders)].into();
            exported_order(&raw, true).0
        };
        assert_eq!(sorted("name", false), ["i1", "i2", "i3", "i4"]);
        assert_eq!(sorted("name", true), ["i4", "i3", "i2", "i1"]);
        assert_eq!(
            sorted(ReservedLabel::QUANTITY, true),
            ["i2", "i1", "i3", "i4"]
        );
        assert_eq!(sorted("createdAt", false), ["i4", "i1", "i2", "i3"]);
        assert_eq!(sorted("createdAt", true), ["i3", "i2", "i1", "i4"]);
    }

    #[test]
    fn hidden_values_do_not_influence_the_order_of_items() {
        let mut raw = public_rows();
        raw.items = ["i1", "i2", "i3", "i4"]
            .map(|id| item(id, "c1", "public"))
            .into();
        let value = |item: &str, is_number: bool, rank: i64, vis: &str| SortValueRow {
            item_id: item.to_string(),
            is_number,
            rank,
            final_visibility: vis.to_string(),
        };
        raw.sort_values = vec![
            value("i1", true, 3, "private"),
            value("i1", true, 9, "public"),
            value("i2", true, 1, "private"),
            value("i3", false, 10, "public"),
            value("i4", true, 4, "public"),
        ];
        let mut sorted = |descending: bool, public_only: bool| {
            let items = order("Rank", descending);
            let orders = CollectionOrders {
                items,
                ..Default::default()
            };
            raw.orders = [("c1".to_string(), orders)].into();
            exported_order(&raw, public_only).0
        };
        assert_eq!(sorted(false, true), ["i4", "i1", "i3", "i2"]);
        assert_eq!(sorted(true, true), ["i1", "i4", "i3", "i2"]);
        // An export with private content shows these values
        assert_eq!(sorted(false, false), ["i2", "i1", "i4", "i3"]);
    }

    #[test]
    fn numbers_for_sorting_only_count_what_is_published() {
        let mut raw = public_rows();
        raw.collections = vec![
            container("c1", None, "public"),
            container("full", Some("c1"), "public"),
            container("hidden", Some("few"), "private"),
            container("nested", Some("full"), "public"),
            container("few", Some("c1"), "public"),
        ];
        raw.items = vec![
            item("i1", "nested", "public"),
            item("i2", "nested", "public"),
            item("i3", "few", "public"),
            item("i4", "few", "private"),
            item("i5", "few", "private"),
            item("i6", "hidden", "private"),
        ];
        let mut sorted = |property: &str, descending: bool, public_only: bool| {
            let children = order(property, descending);
            let orders = CollectionOrders {
                children,
                ..Default::default()
            };
            raw.orders = [("c1".to_string(), orders)].into();
            exported_order(&raw, public_only).1
        };
        assert_eq!(
            sorted(ReservedLabel::NUMBER_OF_ITEMS, true, true),
            ["full", "few"]
        );
        assert_eq!(
            sorted(ReservedLabel::NUMBER_OF_ITEMS, false, true),
            ["few", "full"]
        );
        assert_eq!(
            sorted(ReservedLabel::NUMBER_OF_ITEMS, true, false),
            ["few", "full"]
        );
        assert_eq!(
            sorted(ReservedLabel::NUMBER_OF_CHILDREN, true, true),
            ["full", "few"]
        );
        assert_eq!(
            sorted(ReservedLabel::NUMBER_OF_CHILDREN, false, true),
            ["few", "full"]
        );
        // The name of a field says nothing
        assert_eq!(sorted("Secret", false, true), ["full", "few"]);
    }

    #[test]
    fn wishlists_and_albums_on_the_first_page_follow_the_chosen_order() {
        let lists = |[few, full, hidden]: [&str; 3]| {
            vec![
                container(few, None, "public"),
                container(full, None, "public"),
                container(hidden, Some(few), "private"),
                container("inside", Some(full), "public"),
            ]
        };
        let mut raw = RawRows {
            wishlists: lists(["w1", "w2", "w3"]),
            wishes: vec![
                wish("1", "w1", "private"),
                wish("2", "w1", "private"),
                wish("3", "inside", "public"),
            ],
            albums: lists(["a1", "a2", "a3"]),
            photos: vec![
                photo("1", "a1", "private"),
                photo("2", "a1", "private"),
                photo("3", "inside", "public"),
            ],
            ..Default::default()
        };
        raw.wishlists[0].created_at += chrono::Duration::days(1);
        raw.albums[0].created_at += chrono::Duration::days(1);
        let mut sorted = |property: &str, descending: bool, public_only: bool| {
            raw.root_wishlists_order = order(property, descending);
            raw.root_albums_order = order(property, descending);
            let selection = ExportSelection {
                wishlist_ids: vec!["w1".into(), "w2".into()],
                album_ids: vec!["a1".into(), "a2".into()],
                public_only,
                ..Default::default()
            };
            let dataset = assemble(raw.clone(), &selection).dataset;
            let number = |ids: Vec<String>| -> String { ids.iter().map(|id| &id[1..]).collect() };
            let wishlists = number(dataset.root_wishlist_ids);
            assert_eq!(wishlists, number(dataset.root_album_ids));
            wishlists
        };
        assert_eq!(sorted("name", false, true), "12");
        assert_eq!(sorted("name", true, true), "21");
        assert_eq!(sorted("createdAt", false, true), "21");
        // Only what is published counts
        assert_eq!(sorted(ReservedLabel::NUMBER_OF_ITEMS, true, true), "21");
        assert_eq!(sorted(ReservedLabel::NUMBER_OF_ITEMS, true, false), "12");
        assert_eq!(sorted(ReservedLabel::NUMBER_OF_CHILDREN, true, true), "21");
        assert_eq!(sorted(ReservedLabel::NUMBER_OF_CHILDREN, true, false), "12");
    }

    #[test]
    fn manual_export_asks_then_confirms_exactly_what_was_shown() {
        const REPO: &str = "https://example.com/r.git";
        let none = ConfirmedSet::new();
        let mut raw = public_rows();
        raw.data = vec![datum("d1", Some("i1"), None, "private")];
        let shown = non_public(&raw);

        let ManualExportDecision::Ask { unconfirmed, token } =
            decide_manual_export(REPO, &shown, &none, false, None)
        else {
            panic!("expected a question");
        };
        assert_eq!(kinds_and_ids(&unconfirmed), [("datum", "d1")]);

        let confirmed = confirmation_set(&shown);
        assert_eq!(
            decide_manual_export(REPO, &shown, &none, true, Some(&token)),
            ManualExportDecision::Confirm(confirmed.clone())
        );
        assert_eq!(
            decide_manual_export(REPO, &shown, &confirmed, false, None),
            ManualExportDecision::Proceed
        );

        // Something private appeared after the list was shown, or the repository changed.
        raw.items.push(item("i2", "c1", "private"));
        let now = non_public(&raw);
        assert!(matches!(
            decide_manual_export(REPO, &now, &none, true, Some(&token)),
            ManualExportDecision::Ask { unconfirmed, .. } if unconfirmed.len() == 2
        ));
        assert!(matches!(
            decide_manual_export(
                "https://example.com/other.git",
                &shown,
                &none,
                true,
                Some(&token)
            ),
            ManualExportDecision::Ask { .. }
        ));
    }

    #[test]
    fn needs_confirmation_message_names_elements_and_the_way_out() {
        let mut raw = public_rows();
        raw.data = vec![datum("d1", Some("i1"), None, "private")];
        for n in 0..6 {
            raw.items.push(item(&format!("x{n}"), "c1", "private"));
        }
        let msg = needs_confirmation_message(&non_public(&raw));
        assert!(msg.contains("7 non-public"), "{msg}");
        assert!(msg.contains("custom field \"Price paid (on i1-name)\""));
        assert!(msg.contains("and 2 more"), "{msg}");
        assert!(msg.contains("Export Now"));
    }
}
