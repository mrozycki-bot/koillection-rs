use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use axum::extract::{Path, State};
use axum::Json;
use koillection_shared::{
    AlbumDto, BreadcrumbItem, CollectionCountersDto, CollectionDto, DisplayConfigurationDto,
    Feature, ItemDto, ItemNeighboursDto, ReservedLabel, SearchResultsDto, SharedAlbumDetailDto,
    SharedCollectionDetailDto, SharedFeaturesDto, SharedHeadingsDto, SharedItemDetailDto,
    SharedProfileDto, SharedTagDetailDto, SharedWishlistDetailDto, SignatureDto, SortingDirection,
    TagDto, WishDto, WishlistDto,
};
use serde_json::{Map, Value};
use sqlx::PgPool;

use crate::api::error::ApiError;
use crate::auth::extractor::OptionalAuthUser;
use crate::models::album::{AlbumRow, PhotoRow};
use crate::models::collection::CollectionRow;
use crate::models::datum::DatumRow;
use crate::models::item::ItemRow;
use crate::models::tag::TagRow;
use crate::models::user::UserRow;
use crate::models::wishlist::{WishRow, WishlistRow};
use crate::routes::albums::{album_order_clause, ALBUM_SELECT_COLUMNS};
use crate::routes::collections::{
    collection_order_clause, hydrate_collection_dtos, COLLECTION_SELECT_COLUMNS,
};
use crate::routes::data::DATUM_SELECT_COLUMNS;
use crate::routes::display_configurations::{
    display_configuration_or_default, root_configuration, RootList,
};
use crate::routes::items::{ITEM_SELECT_COLUMNS, ITEM_SELECT_COLUMNS_ALIASED};
use crate::routes::photos::PHOTO_SELECT_COLUMNS;
use crate::routes::tags::{TAG_SELECT_COLUMNS, TAG_SELECT_COLUMNS_ALIASED};
use crate::routes::wishes::WISH_SELECT_COLUMNS;
use crate::routes::wishlists::{wishlist_order_clause, WISHLIST_SELECT_COLUMNS};
use crate::services::collection_totals::{
    add_counters, collection_totals, count_in_lists, CountedLists,
};
use crate::services::column_values::{add_column_values, columns_in_use, ListEntry};
use crate::services::features::require_feature;
use crate::services::item_list::{item_neighbours, visible_items, ItemList};
use crate::state::AppState;

/// Pure visibility gate matching Legacy PHP `VisibilityFilter` on `User`:
/// - `public` profile -> accessible to everyone (anonymous and authenticated)
/// - `internal` profile -> accessible only to authenticated viewers
/// - `private` profile -> returns `false` (404) on shared routes
pub fn can_view_profile(profile_visibility: &str, viewer_authenticated: bool) -> bool {
    match profile_visibility {
        "public" => true,
        "internal" => viewer_authenticated,
        _ => false,
    }
}

/// Allowed `visibility` / `final_visibility` values for a viewer on shared routes.
pub fn allowed_visibilities(viewer_authenticated: bool) -> Vec<String> {
    if viewer_authenticated {
        vec!["public".to_string(), "internal".to_string()]
    } else {
        vec!["public".to_string()]
    }
}

/// Strips `private` (and `internal` for anonymous viewers) from `cached_values` JSON
/// so shared endpoints never leak hidden counts or prices.
pub fn sanitize_cached_values(cached_values: &Value, viewer_authenticated: bool) -> Value {
    let Some(root_obj) = cached_values.as_object() else {
        return cached_values.clone();
    };

    let mut sanitized_root = Map::new();
    for (section_key, section_val) in root_obj {
        if let Some(section_obj) = section_val.as_object() {
            let mut sanitized_section = Map::new();
            for (k, v) in section_obj {
                let lower = k.to_ascii_lowercase();
                if lower.contains("private") {
                    continue;
                }
                if !viewer_authenticated && lower.contains("internal") {
                    continue;
                }
                sanitized_section.insert(k.clone(), v.clone());
            }
            sanitized_root.insert(section_key.clone(), Value::Object(sanitized_section));
        } else {
            sanitized_root.insert(section_key.clone(), section_val.clone());
        }
    }

    Value::Object(sanitized_root)
}

// Shared pages do not tell where an entry was scraped from: the address can hold tokens.

fn public_item(row: &ItemRow) -> ItemDto {
    ItemDto {
        scraped_from_url: None,
        ..row.to_dto()
    }
}

fn public_wish(row: &WishRow) -> WishDto {
    WishDto {
        scraped_from_url: None,
        ..row.to_dto()
    }
}

/// The number that a list is sorted by, if the owner has chosen one.
fn sorting_number(config: &DisplayConfigurationDto) -> Option<fn(&CollectionCountersDto) -> i64> {
    match config.sorting_property.as_deref() {
        Some(ReservedLabel::NUMBER_OF_ITEMS) => Some(|counters| counters.items),
        Some(ReservedLabel::NUMBER_OF_CHILDREN) => Some(|counters| counters.collections),
        _ => None,
    }
}

/// The order for the database. Lists sorted by a number get sorted by name first, because
/// `cached_values` also has the numbers of hidden entries: `sort_by_number` does the rest.
fn visible_order(
    config: &DisplayConfigurationDto,
    clause: fn(Option<&str>, Option<&str>) -> String,
) -> String {
    match sorting_number(config) {
        Some(_) => clause(None, None),
        None => clause(
            config.sorting_property.as_deref(),
            Some(&config.sorting_direction),
        ),
    }
}

/// Leaves entries with equal numbers in their order.
fn sort_by_number<T>(
    entries: &mut [T],
    config: &DisplayConfigurationDto,
    number: impl Fn(&T) -> Option<i64>,
) {
    match SortingDirection::from_str(&config.sorting_direction) {
        Ok(SortingDirection::Desc) => entries.sort_by_key(|entry| Reverse(number(entry))),
        _ => entries.sort_by_key(number),
    }
}

/// Sorts root wishlists or albums, which come from the database in their `visible_order`.
async fn sort_root_lists<T>(
    pool: &PgPool,
    owner_id: &str,
    lists: CountedLists,
    config: &DisplayConfigurationDto,
    entries: &mut [T],
    id: fn(&T) -> &str,
    visibilities: &[String],
) -> Result<(), ApiError> {
    if let Some(counted) = sorting_number(config) {
        let ids: Vec<&str> = entries.iter().map(id).collect();
        let counters = count_in_lists(pool, owner_id, lists, &ids, visibilities).await?;
        sort_by_number(entries, config, |entry| {
            counters.get(id(entry)).map(counted)
        });
    }
    Ok(())
}

/// The root collections or subcollections that a visitor may see, in the order that the owner has
/// chosen in `config`. Numbers of entries only count what the visitor may see, also for sorting.
async fn visible_collections(
    pool: &PgPool,
    owner_id: &str,
    parent_id: Option<&str>,
    config: &DisplayConfigurationDto,
    visibilities: &[String],
) -> Result<Vec<CollectionDto>, ApiError> {
    let order_by = visible_order(config, collection_order_clause);
    let rows: Vec<CollectionRow> = sqlx::query_as(&format!(
        "SELECT {COLLECTION_SELECT_COLUMNS} FROM koi_collection \
         WHERE owner_id = $1 AND parent_id IS NOT DISTINCT FROM $2::bpchar \
           AND final_visibility = ANY($3) \
         ORDER BY {order_by}"
    ))
    .bind(owner_id)
    .bind(parent_id)
    .bind(visibilities)
    .fetch_all(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut collections = hydrate_collection_dtos(pool, &rows).await?;
    for collection in &mut collections {
        hide_private_settings(collection);
    }
    add_counters(pool, owner_id, &mut collections, Some(visibilities)).await?;
    if let Some(counted) = sorting_number(config) {
        sort_by_number(&mut collections, config, |c| {
            c.counters.as_ref().map(counted)
        });
    }
    Ok(collections)
}

fn hide_private_settings(collection: &mut CollectionDto) {
    collection.scraped_from_url = None;
    hide_field_names(&mut collection.children_display_configuration);
    hide_field_names(&mut collection.items_display_configuration);
}

/// The search uses the same code for the owner, who may see everything about an entry.
pub(crate) fn hide_private_results(results: &mut SearchResultsDto) {
    for collection in &mut results.collections {
        hide_private_settings(collection);
    }
    for item in &mut results.items {
        item.scraped_from_url = None;
    }
}

/// Removes the names of fields, which can be private.
fn hide_field_names(config: &mut DisplayConfigurationDto) {
    config.columns = Some(Vec::new());
    config.sorting_property = None;
    config.sorting_type = None;
}

/// Adds the values that a visitor may see to the entries. `config` gets the columns to show.
async fn add_public_columns<T: ListEntry>(
    pool: &PgPool,
    owner_id: &str,
    entries: &mut [T],
    columns: &[String],
    visibilities: &[String],
    config: &mut DisplayConfigurationDto,
) -> Result<(), ApiError> {
    add_column_values(pool, owner_id, entries, columns, Some(visibilities)).await?;
    config.columns = Some(columns_in_use(columns, entries));
    Ok(())
}

/// Resolves the target shared user by `username`, enforcing the `koi_user.visibility` gate.
pub(crate) async fn resolve_shared_user(
    pool: &PgPool,
    username: &str,
    viewer: &OptionalAuthUser,
) -> Result<(UserRow, bool), ApiError> {
    let viewer_authenticated = viewer.0.is_some();

    let user = sqlx::query_as::<_, UserRow>(
        "SELECT id, username, email, password, avatar, enabled, roles, currency, locale, \
         timezone, date_format, first_day_of_week, disk_space_allowed, visibility, \
         last_date_of_activity, theme, wishlists_feature_enabled, tags_feature_enabled, \
         signs_feature_enabled, albums_feature_enabled, loans_feature_enabled, \
         templates_feature_enabled, history_feature_enabled, statistics_feature_enabled, \
         scraping_feature_enabled, import_feature_enabled, \
         search_in_data_by_default_enabled, display_items_name_in_grid_view, \
         search_results_display_mode, created_at, updated_at \
         FROM koi_user WHERE username = $1 AND enabled = TRUE",
    )
    .bind(username.trim())
    .fetch_optional(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    if !can_view_profile(&user.visibility, viewer_authenticated) {
        return Err(ApiError::not_found("Not Found"));
    }

    Ok((user, viewer_authenticated))
}

async fn build_visible_collection_breadcrumbs(
    pool: &PgPool,
    owner_id: &str,
    collection_id: &str,
    visibilities: &[String],
) -> Result<Vec<BreadcrumbItem>, ApiError> {
    let rows: Vec<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT id, parent_id, title FROM koi_collection \
         WHERE owner_id = $1 AND final_visibility = ANY($2)",
    )
    .bind(owner_id)
    .bind(visibilities)
    .fetch_all(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut by_id: HashMap<String, (Option<String>, String)> = HashMap::with_capacity(rows.len());
    for (id, pid, title) in rows {
        let tid = id.trim().to_string();
        let tpid = pid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        by_id.insert(tid, (tpid, title));
    }

    let mut chain = Vec::new();
    let mut visited = HashSet::new();
    let mut cursor = Some(collection_id.to_string());
    while let Some(cid) = cursor {
        if !visited.insert(cid.clone()) {
            break;
        }
        if let Some((parent, title)) = by_id.get(&cid) {
            chain.push(BreadcrumbItem {
                id: cid.clone(),
                title: title.clone(),
            });
            cursor = parent.clone();
        } else {
            break;
        }
    }
    chain.reverse();
    Ok(chain)
}

async fn build_visible_wishlist_breadcrumbs(
    pool: &PgPool,
    owner_id: &str,
    wishlist_id: &str,
    visibilities: &[String],
) -> Result<Vec<BreadcrumbItem>, ApiError> {
    let rows: Vec<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT id, parent_id, name FROM koi_wishlist \
         WHERE owner_id = $1 AND final_visibility = ANY($2)",
    )
    .bind(owner_id)
    .bind(visibilities)
    .fetch_all(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut by_id: HashMap<String, (Option<String>, String)> = HashMap::with_capacity(rows.len());
    for (id, pid, name) in rows {
        let tid = id.trim().to_string();
        let tpid = pid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        by_id.insert(tid, (tpid, name));
    }

    let mut chain = Vec::new();
    let mut visited = HashSet::new();
    let mut cursor = Some(wishlist_id.to_string());
    while let Some(wid) = cursor {
        if !visited.insert(wid.clone()) {
            break;
        }
        if let Some((parent, name)) = by_id.get(&wid) {
            chain.push(BreadcrumbItem {
                id: wid.clone(),
                title: name.clone(),
            });
            cursor = parent.clone();
        } else {
            break;
        }
    }
    chain.reverse();
    Ok(chain)
}

async fn build_visible_album_breadcrumbs(
    pool: &PgPool,
    owner_id: &str,
    album_id: &str,
    visibilities: &[String],
) -> Result<Vec<BreadcrumbItem>, ApiError> {
    let rows: Vec<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT id, parent_id, title FROM koi_album \
         WHERE owner_id = $1 AND final_visibility = ANY($2)",
    )
    .bind(owner_id)
    .bind(visibilities)
    .fetch_all(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut by_id: HashMap<String, (Option<String>, String)> = HashMap::with_capacity(rows.len());
    for (id, pid, title) in rows {
        let tid = id.trim().to_string();
        let tpid = pid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        by_id.insert(tid, (tpid, title));
    }

    let mut chain = Vec::new();
    let mut visited = HashSet::new();
    let mut cursor = Some(album_id.to_string());
    while let Some(aid) = cursor {
        if !visited.insert(aid.clone()) {
            break;
        }
        if let Some((parent, title)) = by_id.get(&aid) {
            chain.push(BreadcrumbItem {
                id: aid.clone(),
                title: title.clone(),
            });
            cursor = parent.clone();
        } else {
            break;
        }
    }
    chain.reverse();
    Ok(chain)
}

/// A count on the shared profile, or 0 while its feature is switched off.
fn count_if(enabled: bool, count: i64) -> u64 {
    if enabled {
        count.max(0) as u64
    } else {
        0
    }
}

/// `GET /api/shared/{username}`
pub async fn get_shared_profile(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path(username): Path<String>,
) -> Result<Json<SharedProfileDto>, ApiError> {
    let (user, viewer_auth) = resolve_shared_user(&state.pool, &username, &viewer).await?;
    let owner_id = user.id.trim().to_string();
    let vis = allowed_visibilities(viewer_auth);

    let mut config = root_configuration(&state.pool, &owner_id, RootList::Collections).await?;
    let mut collections = visible_collections(&state.pool, &owner_id, None, &config, &vis).await?;
    let columns = config.shown_columns().to_vec();
    hide_field_names(&mut config);
    add_public_columns(
        &state.pool,
        &owner_id,
        &mut collections,
        &columns,
        &vis,
        &mut config,
    )
    .await?;

    let counters = || collections.iter().filter_map(|c| c.counters);
    let collections_count = counters().map(|c| 1 + c.collections).sum::<i64>();
    let items_count = counters().map(|c| c.items).sum::<i64>();

    let tags_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM koi_tag WHERE owner_id = $1 AND visibility = ANY($2)",
    )
    .bind(&owner_id)
    .bind(&vis)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let wishlists_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM koi_wishlist WHERE owner_id = $1 AND final_visibility = ANY($2)",
    )
    .bind(&owner_id)
    .bind(&vis)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let albums_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM koi_album WHERE owner_id = $1 AND final_visibility = ANY($2)",
    )
    .bind(&owner_id)
    .bind(&vis)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let signatures_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM koi_datum d \
         INNER JOIN koi_item i ON i.id = d.item_id \
         WHERE d.owner_id = $1 AND d.type = 'sign' \
           AND d.final_visibility = ANY($2) AND i.final_visibility = ANY($2)",
    )
    .bind(&owner_id)
    .bind(&vis)
    .fetch_one(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok(Json(SharedProfileDto {
        username: user.username,
        avatar: user.avatar,
        visibility: user.visibility,
        wishlists_feature_enabled: user.wishlists_feature_enabled,
        tags_feature_enabled: user.tags_feature_enabled,
        signs_feature_enabled: user.signs_feature_enabled,
        albums_feature_enabled: user.albums_feature_enabled,
        collections_display_configuration: config,
        collections,
        collections_count: collections_count as u64,
        items_count: items_count as u64,
        tags_count: count_if(user.tags_feature_enabled, tags_count),
        wishlists_count: count_if(user.wishlists_feature_enabled, wishlists_count),
        albums_count: count_if(user.albums_feature_enabled, albums_count),
        signatures_count: count_if(user.signs_feature_enabled, signatures_count),
    }))
}

/// `GET /api/shared/{username}/features`: the pages that the menu of the shared user links to.
pub async fn get_shared_features(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path(username): Path<String>,
) -> Result<Json<SharedFeaturesDto>, ApiError> {
    let (user, _) = resolve_shared_user(&state.pool, &username, &viewer).await?;
    let features = user.features();
    Ok(Json(SharedFeaturesDto {
        wishlists: features.wishlists,
        tags: features.tags,
        signs: features.signs,
        albums: features.albums,
        statistics: features.statistics,
    }))
}

/// `GET /api/shared/{username}/headings`: the headings that the owner has chosen for the lists of
/// wishlists and albums. The heading of a switched-off feature is not told.
pub async fn get_shared_headings(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path(username): Path<String>,
) -> Result<Json<SharedHeadingsDto>, ApiError> {
    let (user, _) = resolve_shared_user(&state.pool, &username, &viewer).await?;
    let features = user.features();
    let mut headings = SharedHeadingsDto::default();
    for (enabled, list, heading) in [
        (
            features.wishlists,
            RootList::Wishlists,
            &mut headings.wishlists,
        ),
        (features.albums, RootList::Albums, &mut headings.albums),
    ] {
        if enabled {
            *heading = root_configuration(&state.pool, user.id.trim(), list)
                .await?
                .label;
        }
    }
    Ok(Json(headings))
}

/// `GET /api/shared/{username}/collections`
pub async fn list_shared_collections(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path(username): Path<String>,
) -> Result<Json<Vec<CollectionDto>>, ApiError> {
    let (user, viewer_auth) = resolve_shared_user(&state.pool, &username, &viewer).await?;
    let owner_id = user.id.trim().to_string();
    let vis = allowed_visibilities(viewer_auth);

    let config = root_configuration(&state.pool, &owner_id, RootList::Collections).await?;
    let dtos = visible_collections(&state.pool, &owner_id, None, &config, &vis).await?;
    Ok(Json(dtos))
}

/// `GET /api/shared/{username}/collections/{id}`
pub async fn get_shared_collection(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path((username, id)): Path<(String, String)>,
) -> Result<Json<SharedCollectionDetailDto>, ApiError> {
    let (user, viewer_auth) = resolve_shared_user(&state.pool, &username, &viewer).await?;
    let owner_id = user.id.trim().to_string();
    let col_id = id.trim().to_string();
    let vis = allowed_visibilities(viewer_auth);

    let col_row = sqlx::query_as::<_, CollectionRow>(&format!(
        "SELECT {COLLECTION_SELECT_COLUMNS} FROM koi_collection \
         WHERE id = $1 AND owner_id = $2 AND final_visibility = ANY($3)"
    ))
    .bind(&col_id)
    .bind(&owner_id)
    .bind(&vis)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let mut collection = hydrate_collection_dtos(&state.pool, &[col_row])
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| ApiError::not_found("Not Found"))?;
    let child_columns = collection
        .children_display_configuration
        .shown_columns()
        .to_vec();
    let item_columns = collection
        .items_display_configuration
        .shown_columns()
        .to_vec();
    let child_config = collection.children_display_configuration.clone();
    hide_private_settings(&mut collection);

    let mut children =
        visible_collections(&state.pool, &owner_id, Some(&col_id), &child_config, &vis).await?;
    add_public_columns(
        &state.pool,
        &owner_id,
        &mut children,
        &child_columns,
        &vis,
        &mut collection.children_display_configuration,
    )
    .await?;

    let list = ItemList::Collection(&col_id);
    let item_rows = visible_items(&state.pool, &owner_id, list, &vis).await?;

    let mut items: Vec<ItemDto> = item_rows.iter().map(public_item).collect();
    add_public_columns(
        &state.pool,
        &owner_id,
        &mut items,
        &item_columns,
        &vis,
        &mut collection.items_display_configuration,
    )
    .await?;

    let data_rows: Vec<DatumRow> = sqlx::query_as(&format!(
        "SELECT {DATUM_SELECT_COLUMNS} FROM koi_datum \
         WHERE collection_id = $1 AND owner_id = $2 AND final_visibility = ANY($3) \
         ORDER BY position ASC NULLS LAST, id ASC"
    ))
    .bind(&col_id)
    .bind(&owner_id)
    .bind(&vis)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let breadcrumbs =
        build_visible_collection_breadcrumbs(&state.pool, &owner_id, &col_id, &vis).await?;

    let totals = collection_totals(&state.pool, &owner_id, &col_id, Some(&vis)).await?;

    Ok(Json(SharedCollectionDetailDto {
        collection,
        totals,
        breadcrumbs,
        children,
        items,
        data: data_rows.iter().map(DatumRow::to_dto).collect(),
    }))
}

/// `GET /api/shared/{username}/collections/{id}/items`
pub async fn list_shared_collection_items(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path((username, id)): Path<(String, String)>,
) -> Result<Json<Vec<ItemDto>>, ApiError> {
    let (user, viewer_auth) = resolve_shared_user(&state.pool, &username, &viewer).await?;
    let owner_id = user.id.trim().to_string();
    let col_id = id.trim().to_string();
    let vis = allowed_visibilities(viewer_auth);

    let exists: Option<String> = sqlx::query_scalar(
        "SELECT id FROM koi_collection WHERE id = $1 AND owner_id = $2 AND final_visibility = ANY($3)",
    )
    .bind(&col_id)
    .bind(&owner_id)
    .bind(&vis)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if exists.is_none() {
        return Err(ApiError::not_found("Not Found"));
    }

    let list = ItemList::Collection(&col_id);
    let item_rows = visible_items(&state.pool, &owner_id, list, &vis).await?;

    Ok(Json(item_rows.iter().map(public_item).collect()))
}

/// `tag_id` is the tag through which the item was opened. Then the neighbours are items of the tag.
async fn load_shared_item_detail(
    pool: &PgPool,
    owner: &UserRow,
    item_id: &str,
    tag_id: Option<&str>,
    vis: &[String],
) -> Result<SharedItemDetailDto, ApiError> {
    let owner_id = owner.id.trim();
    let item_row = sqlx::query_as::<_, ItemRow>(&format!(
        "SELECT {ITEM_SELECT_COLUMNS} FROM koi_item \
         WHERE id = $1 AND owner_id = $2 AND final_visibility = ANY($3)"
    ))
    .bind(item_id)
    .bind(owner_id)
    .bind(vis)
    .fetch_optional(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let col_id = item_row
        .collection_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let collection_title: Option<String> = match col_id.as_deref() {
        Some(cid) => sqlx::query_scalar(
            "SELECT title FROM koi_collection WHERE id = $1 AND owner_id = $2 AND final_visibility = ANY($3)",
        )
        .bind(cid)
        .bind(owner_id)
        .bind(vis)
        .fetch_optional(pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?,
        None => None,
    };

    let breadcrumbs = match col_id.as_deref() {
        Some(cid) => build_visible_collection_breadcrumbs(pool, owner_id, cid, vis).await?,
        None => Vec::new(),
    };

    let data_rows: Vec<DatumRow> = sqlx::query_as(&format!(
        "SELECT {DATUM_SELECT_COLUMNS} FROM koi_datum \
         WHERE item_id = $1 AND owner_id = $2 AND final_visibility = ANY($3) \
         ORDER BY position ASC NULLS LAST, id ASC"
    ))
    .bind(item_id)
    .bind(owner_id)
    .bind(vis)
    .fetch_all(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let tag_rows: Vec<TagRow> = if owner.tags_feature_enabled {
        sqlx::query_as(&format!(
            "SELECT {TAG_SELECT_COLUMNS_ALIASED} FROM koi_tag t \
             INNER JOIN koi_item_tag it ON it.tag_id = t.id \
             WHERE it.item_id = $1 AND t.owner_id = $2 AND t.visibility = ANY($3) \
             ORDER BY t.label COLLATE koi_natural ASC, t.id ASC"
        ))
        .bind(item_id)
        .bind(owner_id)
        .bind(vis)
        .fetch_all(pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    } else {
        Vec::new()
    };

    let related_rows: Vec<ItemRow> = sqlx::query_as(&format!(
        "SELECT {ITEM_SELECT_COLUMNS_ALIASED} FROM koi_item i \
         WHERE i.owner_id = $2 AND i.final_visibility = ANY($3) AND i.id IN ( \
             SELECT related_item_id FROM koi_item_related_item WHERE item_id = $1 \
             UNION \
             SELECT item_id FROM koi_item_related_item WHERE related_item_id = $1 \
         ) \
         ORDER BY i.name COLLATE koi_natural ASC, i.id ASC"
    ))
    .bind(item_id)
    .bind(owner_id)
    .bind(vis)
    .fetch_all(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let list = match (tag_id, col_id.as_deref()) {
        (Some(tag_id), _) => Some(ItemList::Tag(tag_id)),
        // Without a title the collection is hidden
        (None, Some(col_id)) if collection_title.is_some() => Some(ItemList::Collection(col_id)),
        _ => None,
    };
    let neighbours = match list {
        // The page is useful without the links, and the error is logged
        Some(list) => item_neighbours(pool, owner_id, list, item_id, Some(vis))
            .await
            .unwrap_or_default(),
        None => ItemNeighboursDto::default(),
    };

    Ok(SharedItemDetailDto {
        item: public_item(&item_row),
        neighbours,
        collection_title,
        breadcrumbs,
        data: data_rows.iter().map(DatumRow::to_dto).collect(),
        tags: tag_rows.iter().map(TagRow::to_dto).collect(),
        related_items: related_rows.iter().map(public_item).collect(),
    })
}

/// `GET /api/shared/{username}/items/{id}`
pub async fn get_shared_item(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path((username, id)): Path<(String, String)>,
) -> Result<Json<SharedItemDetailDto>, ApiError> {
    let (user, viewer_auth) = resolve_shared_user(&state.pool, &username, &viewer).await?;
    let vis = allowed_visibilities(viewer_auth);
    let detail = load_shared_item_detail(&state.pool, &user, id.trim(), None, &vis).await?;
    Ok(Json(detail))
}

/// `GET /api/shared/{username}/tags`
pub async fn list_shared_tags(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path(username): Path<String>,
) -> Result<Json<Vec<TagDto>>, ApiError> {
    let (user, viewer_auth) = resolve_shared_user(&state.pool, &username, &viewer).await?;
    require_feature(&user, Feature::Tags)?;
    let owner_id = user.id.trim().to_string();
    let vis = allowed_visibilities(viewer_auth);

    let rows: Vec<TagRow> = sqlx::query_as(&format!(
        "SELECT {TAG_SELECT_COLUMNS} FROM koi_tag \
         WHERE owner_id = $1 AND visibility = ANY($2) \
         ORDER BY label COLLATE koi_natural ASC, id ASC"
    ))
    .bind(&owner_id)
    .bind(&vis)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok(Json(rows.iter().map(TagRow::to_dto).collect()))
}

/// `GET /api/shared/{username}/tags/{id}`
pub async fn get_shared_tag(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path((username, id)): Path<(String, String)>,
) -> Result<Json<SharedTagDetailDto>, ApiError> {
    let (user, viewer_auth) = resolve_shared_user(&state.pool, &username, &viewer).await?;
    require_feature(&user, Feature::Tags)?;
    let owner_id = user.id.trim().to_string();
    let tag_id = id.trim().to_string();
    let vis = allowed_visibilities(viewer_auth);

    let tag_row = sqlx::query_as::<_, TagRow>(&format!(
        "SELECT {TAG_SELECT_COLUMNS} FROM koi_tag \
         WHERE id = $1 AND owner_id = $2 AND visibility = ANY($3)"
    ))
    .bind(&tag_id)
    .bind(&owner_id)
    .bind(&vis)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let list = ItemList::Tag(&tag_id);
    let item_rows = visible_items(&state.pool, &owner_id, list, &vis).await?;

    let config_id = tag_row.trimmed_items_dc_id();
    let config = display_configuration_or_default(&state.pool, config_id.as_deref()).await?;

    Ok(Json(SharedTagDetailDto {
        tag: tag_row.to_dto(),
        items_label: config.label,
        items: item_rows.iter().map(public_item).collect(),
    }))
}

/// `GET /api/shared/{username}/tags/{tag_id}/items/{item_id}`
pub async fn get_shared_tag_item(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path((username, tag_id, item_id)): Path<(String, String, String)>,
) -> Result<Json<SharedItemDetailDto>, ApiError> {
    let (user, viewer_auth) = resolve_shared_user(&state.pool, &username, &viewer).await?;
    require_feature(&user, Feature::Tags)?;
    let owner_id = user.id.trim().to_string();
    let vis = allowed_visibilities(viewer_auth);

    let tag_visible: Option<String> = sqlx::query_scalar(
        "SELECT id FROM koi_tag WHERE id = $1 AND owner_id = $2 AND visibility = ANY($3)",
    )
    .bind(tag_id.trim())
    .bind(&owner_id)
    .bind(&vis)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if tag_visible.is_none() {
        return Err(ApiError::not_found("Not Found"));
    }

    let linked: Option<String> =
        sqlx::query_scalar("SELECT item_id FROM koi_item_tag WHERE tag_id = $1 AND item_id = $2")
            .bind(tag_id.trim())
            .bind(item_id.trim())
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    if linked.is_none() {
        return Err(ApiError::not_found("Not Found"));
    }

    let detail = load_shared_item_detail(
        &state.pool,
        &user,
        item_id.trim(),
        Some(tag_id.trim()),
        &vis,
    )
    .await?;
    Ok(Json(detail))
}

/// `GET /api/shared/{username}/wishlists`
pub async fn list_shared_wishlists(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path(username): Path<String>,
) -> Result<Json<Vec<WishlistDto>>, ApiError> {
    let (user, viewer_auth) = resolve_shared_user(&state.pool, &username, &viewer).await?;
    require_feature(&user, Feature::Wishlists)?;
    let owner_id = user.id.trim().to_string();
    let vis = allowed_visibilities(viewer_auth);

    let config = root_configuration(&state.pool, &owner_id, RootList::Wishlists).await?;
    let order_by = visible_order(&config, wishlist_order_clause);
    let rows: Vec<WishlistRow> = sqlx::query_as(&format!(
        "SELECT {WISHLIST_SELECT_COLUMNS} FROM koi_wishlist \
         WHERE owner_id = $1 AND parent_id IS NULL AND final_visibility = ANY($2) \
         ORDER BY {order_by}"
    ))
    .bind(&owner_id)
    .bind(&vis)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut dtos: Vec<WishlistDto> = rows.iter().map(WishlistRow::to_dto).collect();
    sort_root_lists(
        &state.pool,
        &owner_id,
        CountedLists::Wishlists,
        &config,
        &mut dtos,
        |list| &list.id,
        &vis,
    )
    .await?;
    Ok(Json(dtos))
}

/// `GET /api/shared/{username}/wishlists/{id}`
pub async fn get_shared_wishlist(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path((username, id)): Path<(String, String)>,
) -> Result<Json<SharedWishlistDetailDto>, ApiError> {
    let (user, viewer_auth) = resolve_shared_user(&state.pool, &username, &viewer).await?;
    require_feature(&user, Feature::Wishlists)?;
    let owner_id = user.id.trim().to_string();
    let wl_id = id.trim().to_string();
    let vis = allowed_visibilities(viewer_auth);

    let wl_row = sqlx::query_as::<_, WishlistRow>(&format!(
        "SELECT {WISHLIST_SELECT_COLUMNS} FROM koi_wishlist \
         WHERE id = $1 AND owner_id = $2 AND final_visibility = ANY($3)"
    ))
    .bind(&wl_id)
    .bind(&owner_id)
    .bind(&vis)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let child_rows: Vec<WishlistRow> = sqlx::query_as(&format!(
        "SELECT {WISHLIST_SELECT_COLUMNS} FROM koi_wishlist \
         WHERE parent_id = $1 AND owner_id = $2 AND final_visibility = ANY($3) \
         ORDER BY name COLLATE koi_natural ASC, id ASC"
    ))
    .bind(&wl_id)
    .bind(&owner_id)
    .bind(&vis)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let wish_rows: Vec<WishRow> = sqlx::query_as(&format!(
        "SELECT {WISH_SELECT_COLUMNS} FROM koi_wish \
         WHERE wishlist_id = $1 AND owner_id = $2 AND final_visibility = ANY($3) \
         ORDER BY position ASC, name COLLATE koi_natural ASC, id ASC"
    ))
    .bind(&wl_id)
    .bind(&owner_id)
    .bind(&vis)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let breadcrumbs =
        build_visible_wishlist_breadcrumbs(&state.pool, &owner_id, &wl_id, &vis).await?;

    Ok(Json(SharedWishlistDetailDto {
        wishlist: wl_row.to_dto(),
        breadcrumbs,
        children: child_rows.iter().map(WishlistRow::to_dto).collect(),
        wishes: wish_rows.iter().map(public_wish).collect(),
    }))
}

/// `GET /api/shared/{username}/albums`
pub async fn list_shared_albums(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path(username): Path<String>,
) -> Result<Json<Vec<AlbumDto>>, ApiError> {
    let (user, viewer_auth) = resolve_shared_user(&state.pool, &username, &viewer).await?;
    require_feature(&user, Feature::Albums)?;
    let owner_id = user.id.trim().to_string();
    let vis = allowed_visibilities(viewer_auth);

    let config = root_configuration(&state.pool, &owner_id, RootList::Albums).await?;
    let order_by = visible_order(&config, album_order_clause);
    let rows: Vec<AlbumRow> = sqlx::query_as(&format!(
        "SELECT {ALBUM_SELECT_COLUMNS} FROM koi_album \
         WHERE owner_id = $1 AND parent_id IS NULL AND final_visibility = ANY($2) \
         ORDER BY {order_by}"
    ))
    .bind(&owner_id)
    .bind(&vis)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let mut dtos: Vec<AlbumDto> = rows.iter().map(AlbumRow::to_dto).collect();
    sort_root_lists(
        &state.pool,
        &owner_id,
        CountedLists::Albums,
        &config,
        &mut dtos,
        |list| &list.id,
        &vis,
    )
    .await?;
    Ok(Json(dtos))
}

/// `GET /api/shared/{username}/albums/{id}`
pub async fn get_shared_album(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path((username, id)): Path<(String, String)>,
) -> Result<Json<SharedAlbumDetailDto>, ApiError> {
    let (user, viewer_auth) = resolve_shared_user(&state.pool, &username, &viewer).await?;
    require_feature(&user, Feature::Albums)?;
    let owner_id = user.id.trim().to_string();
    let album_id = id.trim().to_string();
    let vis = allowed_visibilities(viewer_auth);

    let album_row = sqlx::query_as::<_, AlbumRow>(&format!(
        "SELECT {ALBUM_SELECT_COLUMNS} FROM koi_album \
         WHERE id = $1 AND owner_id = $2 AND final_visibility = ANY($3)"
    ))
    .bind(&album_id)
    .bind(&owner_id)
    .bind(&vis)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Not Found"))?;

    let child_rows: Vec<AlbumRow> = sqlx::query_as(&format!(
        "SELECT {ALBUM_SELECT_COLUMNS} FROM koi_album \
         WHERE parent_id = $1 AND owner_id = $2 AND final_visibility = ANY($3) \
         ORDER BY title COLLATE koi_natural ASC, id ASC"
    ))
    .bind(&album_id)
    .bind(&owner_id)
    .bind(&vis)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let photo_rows: Vec<PhotoRow> = sqlx::query_as(&format!(
        "SELECT {PHOTO_SELECT_COLUMNS} FROM koi_photo \
         WHERE album_id = $1 AND owner_id = $2 AND final_visibility = ANY($3) \
         ORDER BY created_at DESC, id DESC"
    ))
    .bind(&album_id)
    .bind(&owner_id)
    .bind(&vis)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let breadcrumbs =
        build_visible_album_breadcrumbs(&state.pool, &owner_id, &album_id, &vis).await?;

    Ok(Json(SharedAlbumDetailDto {
        album: album_row.to_dto(),
        breadcrumbs,
        children: child_rows.iter().map(AlbumRow::to_dto).collect(),
        photos: photo_rows.iter().map(PhotoRow::to_dto).collect(),
    }))
}

#[derive(Debug, sqlx::FromRow)]
struct SharedSignatureRow {
    id: String,
    label: Option<String>,
    image: Option<String>,
    image_small_thumbnail: Option<String>,
    image_large_thumbnail: Option<String>,
    item_id: String,
    item_name: String,
    visibility: String,
    final_visibility: String,
}

/// `GET /api/shared/{username}/signatures`
pub async fn list_shared_signatures(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path(username): Path<String>,
) -> Result<Json<Vec<SignatureDto>>, ApiError> {
    let (user, viewer_auth) = resolve_shared_user(&state.pool, &username, &viewer).await?;
    require_feature(&user, Feature::Signs)?;
    let owner_id = user.id.trim().to_string();
    let vis = allowed_visibilities(viewer_auth);

    let rows: Vec<SharedSignatureRow> = sqlx::query_as(
        "SELECT d.id, d.label, d.image, d.image_small_thumbnail, d.image_large_thumbnail, \
                i.id AS item_id, i.name AS item_name, d.visibility, d.final_visibility \
         FROM koi_datum d \
         INNER JOIN koi_item i ON i.id = d.item_id \
         WHERE d.owner_id = $1 AND d.type = 'sign' \
           AND d.final_visibility = ANY($2) AND i.final_visibility = ANY($2) \
         ORDER BY i.name COLLATE koi_natural ASC, d.id ASC",
    )
    .bind(&owner_id)
    .bind(&vis)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let dtos = rows
        .into_iter()
        .map(|r| SignatureDto {
            id: r.id.trim().to_string(),
            label: r.label,
            image: r.image,
            image_small_thumbnail: r.image_small_thumbnail,
            image_large_thumbnail: r.image_large_thumbnail,
            item_id: r.item_id.trim().to_string(),
            item_name: r.item_name,
            visibility: r.visibility,
            final_visibility: r.final_visibility,
        })
        .collect();

    Ok(Json(dtos))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn enforces_profile_visibility_gate() {
        // Public profile visible to everyone
        assert!(can_view_profile("public", false));
        assert!(can_view_profile("public", true));

        // Internal profile visible only to authenticated viewers
        assert!(!can_view_profile("internal", false));
        assert!(can_view_profile("internal", true));

        // Private profile hidden on shared endpoints for everyone
        assert!(!can_view_profile("private", false));
        assert!(!can_view_profile("private", true));
        assert!(!can_view_profile("unknown", true));
    }

    #[test]
    fn allowed_visibilities_matches_viewer_auth() {
        assert_eq!(allowed_visibilities(false), vec!["public"]);
        assert_eq!(allowed_visibilities(true), vec!["public", "internal"]);
    }

    #[test]
    fn sanitizes_cached_values_by_viewer_level() {
        let raw = json!({
            "counters": {
                "publicCounters": { "children": 1, "items": 2 },
                "internalCounters": { "children": 3, "items": 4 },
                "privateCounters": { "children": 5, "items": 6 }
            },
            "prices": {
                "public": { "EUR": 10 },
                "internal": { "EUR": 20 },
                "private": { "EUR": 30 }
            }
        });

        let anon = sanitize_cached_values(&raw, false);
        assert!(anon["counters"].get("publicCounters").is_some());
        assert!(anon["counters"].get("internalCounters").is_none());
        assert!(anon["counters"].get("privateCounters").is_none());
        assert!(anon["prices"].get("public").is_some());
        assert!(anon["prices"].get("internal").is_none());
        assert!(anon["prices"].get("private").is_none());

        let authed = sanitize_cached_values(&raw, true);
        assert!(authed["counters"].get("publicCounters").is_some());
        assert!(authed["counters"].get("internalCounters").is_some());
        assert!(authed["counters"].get("privateCounters").is_none());
        assert!(authed["prices"].get("public").is_some());
        assert!(authed["prices"].get("internal").is_some());
        assert!(authed["prices"].get("private").is_none());
    }
}
