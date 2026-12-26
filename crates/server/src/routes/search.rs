use axum::extract::{Path, Query, State};
use axum::Json;
use chrono::NaiveDate;
use koillection_shared::{
    AlbumDto, AutocompleteEntryDto, AutocompleteResultDto, CollectionDto, DatumType, ItemDto,
    SearchNormalizer, SearchResultsDto, SearchSection, SearchTotalsDto, TagDto, WishlistDto,
    SEARCH_PAGE_SIZE,
};
use serde::Deserialize;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Postgres, QueryBuilder};

use crate::api::content_negotiation::PaginationParams;
use crate::api::error::ApiError;
use crate::auth::extractor::{AuthUser, OptionalAuthUser};
use crate::models::album::AlbumRow;
use crate::models::collection::CollectionRow;
use crate::models::item::ItemRow;
use crate::models::tag::TagRow;
use crate::models::user::UserRow;
use crate::models::wishlist::WishlistRow;
use crate::routes::albums::ALBUM_SELECT_COLUMNS;
use crate::routes::collections::{hydrate_collection_dtos, COLLECTION_SELECT_COLUMNS};
use crate::routes::items::{ITEM_SELECT_COLUMNS, ITEM_SELECT_COLUMNS_ALIASED};
use crate::routes::shared::{allowed_visibilities, hide_private_results, resolve_shared_user};
use crate::routes::tags::TAG_SELECT_COLUMNS;
use crate::routes::wishlists::WISHLIST_SELECT_COLUMNS;
use crate::services::lent_items::{add_lent_marks, LoansQuery};
use crate::services::like_pattern::contains_words_pattern;
use crate::state::AppState;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickSearchQuery {
    #[serde(default)]
    pub term: String,
    #[serde(default, alias = "search_in_data")]
    pub search_in_data: Option<bool>,
    #[serde(default, alias = "created_at")]
    pub created_at: Option<String>,
    /// Page of every section, counted from 1.
    #[serde(default)]
    pub page: Option<u64>,
    /// The only section to search, for loading its next page.
    #[serde(default)]
    pub section: Option<SearchSection>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GlobalAutocompleteQuery {
    #[serde(default)]
    pub term: String,
}

/// Normalizes a raw user search term into a SQL `LIKE` pattern (`%word1%word2%`),
/// matching Legacy PHP `SearchNormalizer::normalize` + `explode(' ')` / `implode('%')`.
pub fn build_like_pattern(raw_term: &str) -> (String, String) {
    let normalized = SearchNormalizer::normalize(raw_term.trim());
    let like_pattern = contains_words_pattern(normalized.split_whitespace());
    (normalized, like_pattern)
}

/// `GET /api/search`
pub async fn quick_search(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<QuickSearchQuery>,
    Query(loans): Query<LoansQuery>,
) -> Result<Json<SearchResultsDto>, ApiError> {
    let search_in_data = query
        .search_in_data
        .unwrap_or(auth.user.search_in_data_by_default_enabled);

    let mut results = run_quick_search(
        &state.pool,
        &auth.user,
        &query.term,
        search_in_data,
        query.created_at.as_deref(),
        SearchPage::new(&query),
        None,
    )
    .await?;
    if loans.with_loans {
        add_lent_marks(&state.pool, &auth.user, &mut results.items).await?;
    }

    Ok(Json(results))
}

/// `GET /api/search/autocomplete`
pub async fn autocomplete(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<GlobalAutocompleteQuery>,
) -> Result<Json<AutocompleteResultDto>, ApiError> {
    let results = run_autocomplete(
        &state.pool,
        &auth.user,
        &query.term,
        auth.user.search_in_data_by_default_enabled,
        None,
        None,
    )
    .await?;

    Ok(Json(results))
}

/// `GET /api/shared/{username}/search`
pub async fn shared_quick_search(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path(username): Path<String>,
    Query(query): Query<QuickSearchQuery>,
) -> Result<Json<SearchResultsDto>, ApiError> {
    let (owner, viewer_authenticated) =
        resolve_shared_user(&state.pool, &username, &viewer).await?;
    let vis = allowed_visibilities(viewer_authenticated);
    let search_in_data = query
        .search_in_data
        .unwrap_or(owner.search_in_data_by_default_enabled);

    let mut results = run_quick_search(
        &state.pool,
        &owner,
        &query.term,
        search_in_data,
        query.created_at.as_deref(),
        SearchPage::new(&query),
        Some(&vis),
    )
    .await?;

    hide_private_results(&mut results);
    Ok(Json(results))
}

/// `GET /api/shared/{username}/search/autocomplete`
pub async fn shared_autocomplete(
    State(state): State<AppState>,
    viewer: OptionalAuthUser,
    Path(username): Path<String>,
    Query(query): Query<GlobalAutocompleteQuery>,
) -> Result<Json<AutocompleteResultDto>, ApiError> {
    let (owner, viewer_authenticated) =
        resolve_shared_user(&state.pool, &username, &viewer).await?;
    let vis = allowed_visibilities(viewer_authenticated);

    let results = run_autocomplete(
        &state.pool,
        &owner,
        &query.term,
        owner.search_in_data_by_default_enabled,
        Some(&vis),
        Some(&owner.username),
    )
    .await?;

    Ok(Json(results))
}

async fn run_quick_search(
    pool: &PgPool,
    owner: &UserRow,
    raw_term: &str,
    search_in_data: bool,
    created_at_str: Option<&str>,
    page: SearchPage,
    visibilities: Option<&[String]>,
) -> Result<SearchResultsDto, ApiError> {
    let owner_id = owner.id.trim();
    let features = owner.features();
    let trimmed = raw_term.trim();
    let created_date = created_at_str
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .map_err(|_| ApiError::bad_request("Invalid createdAt date (expected YYYY-MM-DD)"))
        })
        .transpose()?;

    if trimmed.is_empty() && created_date.is_none() {
        return Ok(SearchResultsDto {
            term: String::new(),
            search_in_data,
            collections: Vec::new(),
            items: Vec::new(),
            tags: Vec::new(),
            albums: Vec::new(),
            wishlists: Vec::new(),
            totals: SearchTotalsDto::default(),
        });
    }

    let (_, like_pattern) = build_like_pattern(trimmed);
    let searchable_types: Vec<String> = DatumType::AVAILABLE_FOR_SEARCH
        .iter()
        .map(|s| (*s).to_string())
        .collect();

    let (collections, collections_total) = if page.includes(SearchSection::Collections) {
        search_collections(
            pool,
            owner_id,
            !trimmed.is_empty(),
            &like_pattern,
            search_in_data,
            &searchable_types,
            created_date,
            visibilities,
            page,
        )
        .await?
    } else {
        Default::default()
    };

    let (items, items_total) = if page.includes(SearchSection::Items) {
        search_items(
            pool,
            owner_id,
            !trimmed.is_empty(),
            &like_pattern,
            search_in_data,
            &searchable_types,
            created_date,
            visibilities,
            page,
        )
        .await?
    } else {
        Default::default()
    };

    let (tags, tags_total) = if features.tags && page.includes(SearchSection::Tags) {
        search_tags(
            pool,
            owner_id,
            !trimmed.is_empty(),
            &like_pattern,
            visibilities,
            page,
        )
        .await?
    } else {
        Default::default()
    };

    let (albums, albums_total) = if features.albums && page.includes(SearchSection::Albums) {
        search_albums(
            pool,
            owner_id,
            !trimmed.is_empty(),
            &like_pattern,
            created_date,
            visibilities,
            page,
        )
        .await?
    } else {
        Default::default()
    };

    let (wishlists, wishlists_total) =
        if features.wishlists && page.includes(SearchSection::Wishlists) {
            search_wishlists(
                pool,
                owner_id,
                !trimmed.is_empty(),
                &like_pattern,
                created_date,
                visibilities,
                page,
            )
            .await?
        } else {
            Default::default()
        };

    Ok(SearchResultsDto {
        term: trimmed.to_string(),
        search_in_data,
        collections,
        items,
        tags,
        albums,
        wishlists,
        totals: SearchTotalsDto {
            collections: collections_total,
            items: items_total,
            tags: tags_total,
            albums: albums_total,
            wishlists: wishlists_total,
        },
    })
}

/// Which part of the results to load.
#[derive(Debug, Clone, Copy)]
struct SearchPage {
    page: u64,
    section: Option<SearchSection>,
}

impl SearchPage {
    fn new(query: &QuickSearchQuery) -> Self {
        Self {
            page: query.page.unwrap_or(1),
            section: query.section,
        }
    }

    fn includes(self, section: SearchSection) -> bool {
        self.section.is_none_or(|only| only == section)
    }

    /// Loads one page and the number of all entries. `push_filter` adds everything after `FROM`,
    /// and `order_by` has to end with the id.
    async fn fetch<R>(
        self,
        pool: &PgPool,
        columns: &str,
        order_by: &str,
        push_filter: impl Fn(&mut QueryBuilder<'_, Postgres>),
    ) -> Result<(Vec<R>, u64), ApiError>
    where
        R: for<'r> sqlx::FromRow<'r, PgRow> + Send + Unpin,
    {
        let mut count_qb = QueryBuilder::new("SELECT COUNT(*) FROM ");
        push_filter(&mut count_qb);
        let total: i64 = count_qb
            .build_query_scalar()
            .fetch_one(pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

        let page = PaginationParams {
            page: Some(self.page),
            items_per_page: Some(SEARCH_PAGE_SIZE as u64),
        };
        let mut qb = QueryBuilder::new(format!("SELECT {columns} FROM "));
        push_filter(&mut qb);
        qb.push(format!(" ORDER BY {order_by} LIMIT "));
        qb.push_bind(page.items_per_page() as i64);
        qb.push(" OFFSET ");
        qb.push_bind(page.offset() as i64);
        let rows = qb
            .build_query_as()
            .fetch_all(pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
        Ok((rows, total.unsigned_abs()))
    }
}

// Internal helper grouping normalized query, datum-search flags, date filter, and visibility scope.
#[expect(
    clippy::too_many_arguments,
    reason = "Internal helper grouping search filters and visibility scope"
)]
async fn search_collections(
    pool: &PgPool,
    owner_id: &str,
    has_term: bool,
    like_pattern: &str,
    search_in_data: bool,
    searchable_types: &[String],
    created_date: Option<NaiveDate>,
    visibilities: Option<&[String]>,
    page: SearchPage,
) -> Result<(Vec<CollectionDto>, u64), ApiError> {
    let push_filter = |qb: &mut QueryBuilder<'_, Postgres>| {
        qb.push("koi_collection c WHERE c.owner_id = ");
        qb.push_bind(owner_id.to_string());

        if let Some(vis) = visibilities {
            qb.push(" AND c.final_visibility = ANY(");
            qb.push_bind(vis.to_vec());
            qb.push(")");
        }

        if has_term {
            if search_in_data {
                qb.push(" AND (c.normalized_title LIKE ");
                qb.push_bind(like_pattern.to_string());
                qb.push(" OR EXISTS (SELECT 1 FROM koi_datum d WHERE d.collection_id = c.id AND d.type = ANY(");
                qb.push_bind(searchable_types.to_vec());
                qb.push(")");
                if let Some(vis) = visibilities {
                    qb.push(" AND d.final_visibility = ANY(");
                    qb.push_bind(vis.to_vec());
                    qb.push(")");
                }
                qb.push(" AND d.normalized_value LIKE ");
                qb.push_bind(like_pattern.to_string());
                qb.push("))");
            } else {
                qb.push(" AND c.normalized_title LIKE ");
                qb.push_bind(like_pattern.to_string());
            }
        }

        if let Some(date) = created_date {
            let start = date.and_hms_opt(0, 0, 0).expect("valid start time");
            let end = date.and_hms_opt(23, 59, 59).expect("valid end time");
            qb.push(" AND c.created_at BETWEEN ");
            qb.push_bind(start);
            qb.push(" AND ");
            qb.push_bind(end);
        }
    };
    let (rows, total): (Vec<CollectionRow>, u64) = page
        .fetch(
            pool,
            COLLECTION_SELECT_COLUMNS,
            "c.title COLLATE koi_natural ASC, c.id ASC",
            push_filter,
        )
        .await?;

    Ok((hydrate_collection_dtos(pool, &rows).await?, total))
}

// Internal helper grouping normalized query, datum-search flags, date filter, and visibility scope.
#[expect(
    clippy::too_many_arguments,
    reason = "Internal helper grouping search filters and visibility scope"
)]
async fn search_items(
    pool: &PgPool,
    owner_id: &str,
    has_term: bool,
    like_pattern: &str,
    search_in_data: bool,
    searchable_types: &[String],
    created_date: Option<NaiveDate>,
    visibilities: Option<&[String]>,
    page: SearchPage,
) -> Result<(Vec<ItemDto>, u64), ApiError> {
    let push_filter = |qb: &mut QueryBuilder<'_, Postgres>| {
        qb.push("koi_item i WHERE i.owner_id = ");
        qb.push_bind(owner_id.to_string());

        if let Some(vis) = visibilities {
            qb.push(" AND i.final_visibility = ANY(");
            qb.push_bind(vis.to_vec());
            qb.push(")");
        }

        if has_term {
            if search_in_data {
                qb.push(" AND (i.normalized_name LIKE ");
                qb.push_bind(like_pattern.to_string());
                qb.push(
                    " OR EXISTS (SELECT 1 FROM koi_datum d WHERE d.item_id = i.id AND d.type = ANY(",
                );
                qb.push_bind(searchable_types.to_vec());
                qb.push(")");
                if let Some(vis) = visibilities {
                    qb.push(" AND d.final_visibility = ANY(");
                    qb.push_bind(vis.to_vec());
                    qb.push(")");
                }
                qb.push(" AND d.normalized_value LIKE ");
                qb.push_bind(like_pattern.to_string());
                qb.push("))");
            } else {
                qb.push(" AND i.normalized_name LIKE ");
                qb.push_bind(like_pattern.to_string());
            }
        }

        if let Some(date) = created_date {
            let start = date.and_hms_opt(0, 0, 0).expect("valid start time");
            let end = date.and_hms_opt(23, 59, 59).expect("valid end time");
            qb.push(" AND i.created_at BETWEEN ");
            qb.push_bind(start);
            qb.push(" AND ");
            qb.push_bind(end);
        }
    };
    let (rows, total): (Vec<ItemRow>, u64) = page
        .fetch(
            pool,
            ITEM_SELECT_COLUMNS_ALIASED,
            "i.name COLLATE koi_natural ASC, i.id ASC",
            push_filter,
        )
        .await?;

    Ok((rows.into_iter().map(|r| r.to_dto()).collect(), total))
}

async fn search_tags(
    pool: &PgPool,
    owner_id: &str,
    has_term: bool,
    like_pattern: &str,
    visibilities: Option<&[String]>,
    page: SearchPage,
) -> Result<(Vec<TagDto>, u64), ApiError> {
    if !has_term {
        return Ok((Vec::new(), 0));
    }

    let push_filter = |qb: &mut QueryBuilder<'_, Postgres>| {
        qb.push("koi_tag WHERE owner_id = ");
        qb.push_bind(owner_id.to_string());

        if let Some(vis) = visibilities {
            qb.push(" AND visibility = ANY(");
            qb.push_bind(vis.to_vec());
            qb.push(")");
        }

        qb.push(" AND normalized_label LIKE ");
        qb.push_bind(like_pattern.to_string());
    };
    let (rows, total): (Vec<TagRow>, u64) = page
        .fetch(
            pool,
            TAG_SELECT_COLUMNS,
            "label COLLATE koi_natural ASC, id ASC",
            push_filter,
        )
        .await?;

    Ok((rows.into_iter().map(|r| r.to_dto()).collect(), total))
}

async fn search_albums(
    pool: &PgPool,
    owner_id: &str,
    has_term: bool,
    like_pattern: &str,
    created_date: Option<NaiveDate>,
    visibilities: Option<&[String]>,
    page: SearchPage,
) -> Result<(Vec<AlbumDto>, u64), ApiError> {
    let push_filter = |qb: &mut QueryBuilder<'_, Postgres>| {
        qb.push("koi_album WHERE owner_id = ");
        qb.push_bind(owner_id.to_string());

        if let Some(vis) = visibilities {
            qb.push(" AND final_visibility = ANY(");
            qb.push_bind(vis.to_vec());
            qb.push(")");
        }

        if has_term {
            qb.push(" AND normalized_title LIKE ");
            qb.push_bind(like_pattern.to_string());
        }

        if let Some(date) = created_date {
            let start = date.and_hms_opt(0, 0, 0).expect("valid start time");
            let end = date.and_hms_opt(23, 59, 59).expect("valid end time");
            qb.push(" AND created_at BETWEEN ");
            qb.push_bind(start);
            qb.push(" AND ");
            qb.push_bind(end);
        }
    };
    let (rows, total): (Vec<AlbumRow>, u64) = page
        .fetch(
            pool,
            ALBUM_SELECT_COLUMNS,
            "title COLLATE koi_natural ASC, id ASC",
            push_filter,
        )
        .await?;

    Ok((rows.into_iter().map(|r| r.to_dto()).collect(), total))
}

async fn search_wishlists(
    pool: &PgPool,
    owner_id: &str,
    has_term: bool,
    like_pattern: &str,
    created_date: Option<NaiveDate>,
    visibilities: Option<&[String]>,
    page: SearchPage,
) -> Result<(Vec<WishlistDto>, u64), ApiError> {
    let push_filter = |qb: &mut QueryBuilder<'_, Postgres>| {
        qb.push("koi_wishlist WHERE owner_id = ");
        qb.push_bind(owner_id.to_string());

        if let Some(vis) = visibilities {
            qb.push(" AND final_visibility = ANY(");
            qb.push_bind(vis.to_vec());
            qb.push(")");
        }

        if has_term {
            qb.push(" AND normalized_name LIKE ");
            qb.push_bind(like_pattern.to_string());
        }

        if let Some(date) = created_date {
            let start = date.and_hms_opt(0, 0, 0).expect("valid start time");
            let end = date.and_hms_opt(23, 59, 59).expect("valid end time");
            qb.push(" AND created_at BETWEEN ");
            qb.push_bind(start);
            qb.push(" AND ");
            qb.push_bind(end);
        }
    };
    let (rows, total): (Vec<WishlistRow>, u64) = page
        .fetch(
            pool,
            WISHLIST_SELECT_COLUMNS,
            "name COLLATE koi_natural ASC, id ASC",
            push_filter,
        )
        .await?;

    Ok((rows.into_iter().map(|r| r.to_dto()).collect(), total))
}

#[derive(Debug, Clone)]
struct RankedCandidate {
    id: String,
    label: String,
    kind: &'static str,
    seen_counter: i32,
    relevance: i32,
}

async fn run_autocomplete(
    pool: &PgPool,
    owner: &UserRow,
    raw_term: &str,
    search_in_data: bool,
    visibilities: Option<&[String]>,
    shared_username: Option<&str>,
) -> Result<AutocompleteResultDto, ApiError> {
    let owner_id = owner.id.trim();
    let features = owner.features();
    let trimmed = raw_term.trim();
    if trimmed.is_empty() {
        return Ok(AutocompleteResultDto {
            results: Vec::new(),
            total_results_counter: 0,
        });
    }

    let (normalized, like_pattern) = build_like_pattern(trimmed);
    let mut candidates: Vec<RankedCandidate> = Vec::new();

    // Collections
    let col_rows: Vec<(String, String, Option<String>, i32)> = if let Some(vis) = visibilities {
        sqlx::query_as(
            "SELECT id, title, normalized_title, seen_counter FROM koi_collection \
             WHERE owner_id = $1 AND final_visibility = ANY($2) AND normalized_title LIKE $3",
        )
        .bind(owner_id)
        .bind(vis)
        .bind(&like_pattern)
        .fetch_all(pool)
        .await
    } else {
        sqlx::query_as(
            "SELECT id, title, normalized_title, seen_counter FROM koi_collection \
             WHERE owner_id = $1 AND normalized_title LIKE $2",
        )
        .bind(owner_id)
        .bind(&like_pattern)
        .fetch_all(pool)
        .await
    }
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    for (id, label, norm, seen_counter) in col_rows {
        let relevance = score_match(norm.as_deref(), &normalized, 4, 3);
        candidates.push(RankedCandidate {
            id: id.trim().to_string(),
            label,
            kind: "collection",
            seen_counter,
            relevance,
        });
    }

    // Items (optionally including datum values)
    let item_rows = fetch_autocomplete_items(
        pool,
        owner_id,
        &normalized,
        &like_pattern,
        search_in_data,
        visibilities,
    )
    .await?;
    candidates.extend(item_rows);

    if features.tags {
        let tag_rows: Vec<(String, String, Option<String>, i32)> =
            if let Some(vis) = visibilities {
                sqlx::query_as(
                    "SELECT id, label, normalized_label, seen_counter FROM koi_tag \
                     WHERE owner_id = $1 AND visibility = ANY($2) AND normalized_label LIKE $3",
                )
                .bind(owner_id)
                .bind(vis)
                .bind(&like_pattern)
                .fetch_all(pool)
                .await
            } else {
                sqlx::query_as(
                    "SELECT id, label, normalized_label, seen_counter FROM koi_tag \
                     WHERE owner_id = $1 AND normalized_label LIKE $2",
                )
                .bind(owner_id)
                .bind(&like_pattern)
                .fetch_all(pool)
                .await
            }
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

        for (id, label, norm, seen_counter) in tag_rows {
            let relevance = score_match(norm.as_deref(), &normalized, 4, 3);
            candidates.push(RankedCandidate {
                id: id.trim().to_string(),
                label,
                kind: "tag",
                seen_counter,
                relevance,
            });
        }
    }

    if features.albums {
        let album_rows: Vec<(String, String, Option<String>, i32)> =
            if let Some(vis) = visibilities {
                sqlx::query_as(
                    "SELECT id, title, normalized_title, seen_counter FROM koi_album \
                     WHERE owner_id = $1 AND final_visibility = ANY($2) AND normalized_title LIKE $3",
                )
                .bind(owner_id)
                .bind(vis)
                .bind(&like_pattern)
                .fetch_all(pool)
                .await
            } else {
                sqlx::query_as(
                    "SELECT id, title, normalized_title, seen_counter FROM koi_album \
                     WHERE owner_id = $1 AND normalized_title LIKE $2",
                )
                .bind(owner_id)
                .bind(&like_pattern)
                .fetch_all(pool)
                .await
            }
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

        for (id, label, norm, seen_counter) in album_rows {
            let relevance = score_match(norm.as_deref(), &normalized, 4, 3);
            candidates.push(RankedCandidate {
                id: id.trim().to_string(),
                label,
                kind: "album",
                seen_counter,
                relevance,
            });
        }
    }

    if features.wishlists {
        let wishlist_rows: Vec<(String, String, Option<String>, i32)> =
            if let Some(vis) = visibilities {
                sqlx::query_as(
                    "SELECT id, name, normalized_name, seen_counter FROM koi_wishlist \
                     WHERE owner_id = $1 AND final_visibility = ANY($2) AND normalized_name LIKE $3",
                )
                .bind(owner_id)
                .bind(vis)
                .bind(&like_pattern)
                .fetch_all(pool)
                .await
            } else {
                sqlx::query_as(
                    "SELECT id, name, normalized_name, seen_counter FROM koi_wishlist \
                     WHERE owner_id = $1 AND normalized_name LIKE $2",
                )
                .bind(owner_id)
                .bind(&like_pattern)
                .fetch_all(pool)
                .await
            }
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

        for (id, label, norm, seen_counter) in wishlist_rows {
            let relevance = score_match(norm.as_deref(), &normalized, 4, 3);
            candidates.push(RankedCandidate {
                id: id.trim().to_string(),
                label,
                kind: "wishlist",
                seen_counter,
                relevance,
            });
        }
    }

    let total_results_counter = candidates.len() as i64;
    candidates.sort_by(|a, b| {
        b.relevance
            .cmp(&a.relevance)
            .then_with(|| b.seen_counter.cmp(&a.seen_counter))
            .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });

    let results = candidates
        .into_iter()
        .take(5)
        .map(|c| AutocompleteEntryDto {
            url: entity_url(c.kind, &c.id, shared_username),
            id: c.id,
            label: c.label,
            kind: c.kind.to_string(),
        })
        .collect();

    Ok(AutocompleteResultDto {
        results,
        total_results_counter,
    })
}

async fn fetch_autocomplete_items(
    pool: &PgPool,
    owner_id: &str,
    normalized: &str,
    like_pattern: &str,
    search_in_data: bool,
    visibilities: Option<&[String]>,
) -> Result<Vec<RankedCandidate>, ApiError> {
    if !search_in_data {
        let rows: Vec<(String, String, Option<String>, i32)> = if let Some(vis) = visibilities {
            sqlx::query_as(
                "SELECT id, name, normalized_name, seen_counter FROM koi_item \
                 WHERE owner_id = $1 AND final_visibility = ANY($2) AND normalized_name LIKE $3",
            )
            .bind(owner_id)
            .bind(vis)
            .bind(like_pattern)
            .fetch_all(pool)
            .await
        } else {
            sqlx::query_as(
                "SELECT id, name, normalized_name, seen_counter FROM koi_item \
                 WHERE owner_id = $1 AND normalized_name LIKE $2",
            )
            .bind(owner_id)
            .bind(like_pattern)
            .fetch_all(pool)
            .await
        }
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

        return Ok(rows
            .into_iter()
            .map(|(id, label, norm, seen_counter)| RankedCandidate {
                id: id.trim().to_string(),
                label,
                kind: "item",
                seen_counter,
                relevance: score_match(norm.as_deref(), normalized, 4, 3),
            })
            .collect());
    }

    let searchable_types: Vec<String> = DatumType::AVAILABLE_FOR_SEARCH
        .iter()
        .map(|s| (*s).to_string())
        .collect();

    type ItemDatumAutocompleteRow = (String, String, Option<String>, i32, Option<String>);

    let rows: Vec<ItemDatumAutocompleteRow> =
        if let Some(vis) = visibilities {
            sqlx::query_as(
                "SELECT DISTINCT i.id, i.name, i.normalized_name, i.seen_counter, d.normalized_value \
                 FROM koi_item i \
                 LEFT JOIN koi_datum d ON d.item_id = i.id AND d.type = ANY($3) AND d.final_visibility = ANY($2) \
                 WHERE i.owner_id = $1 AND i.final_visibility = ANY($2) \
                 AND (i.normalized_name LIKE $4 OR d.normalized_value LIKE $4)",
            )
            .bind(owner_id)
            .bind(vis)
            .bind(&searchable_types)
            .bind(like_pattern)
            .fetch_all(pool)
            .await
        } else {
            sqlx::query_as(
                "SELECT DISTINCT i.id, i.name, i.normalized_name, i.seen_counter, d.normalized_value \
                 FROM koi_item i \
                 LEFT JOIN koi_datum d ON d.item_id = i.id AND d.type = ANY($2) \
                 WHERE i.owner_id = $1 \
                 AND (i.normalized_name LIKE $3 OR d.normalized_value LIKE $3)",
            )
            .bind(owner_id)
            .bind(&searchable_types)
            .bind(like_pattern)
            .fetch_all(pool)
            .await
        }
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    // Deduplicate items keeping highest relevance score
    let mut best_by_id: std::collections::HashMap<String, RankedCandidate> =
        std::collections::HashMap::new();
    for (id, label, norm_name, seen_counter, norm_datum) in rows {
        let tid = id.trim().to_string();
        let relevance = if norm_name.as_deref() == Some(normalized) {
            4
        } else if norm_name.as_deref().is_some_and(|n| n.contains(normalized)) {
            3
        } else if norm_datum.as_deref() == Some(normalized) {
            2
        } else {
            1
        };

        best_by_id
            .entry(tid.clone())
            .and_modify(|existing| {
                if relevance > existing.relevance {
                    existing.relevance = relevance;
                }
            })
            .or_insert(RankedCandidate {
                id: tid,
                label,
                kind: "item",
                seen_counter,
                relevance,
            });
    }

    Ok(best_by_id.into_values().collect())
}

fn score_match(
    normalized_field: Option<&str>,
    normalized_term: &str,
    exact: i32,
    partial: i32,
) -> i32 {
    if normalized_field == Some(normalized_term) {
        exact
    } else {
        partial
    }
}

fn entity_url(kind: &str, id: &str, shared_username: Option<&str>) -> String {
    let segment = match kind {
        "collection" => "collections",
        "item" => "items",
        "tag" => "tags",
        "album" => "albums",
        "wishlist" => "wishlists",
        _ => "items",
    };
    if let Some(username) = shared_username {
        format!("/user/{username}/{segment}/{id}")
    } else {
        format!("/{segment}/{id}")
    }
}

// Keep ITEM_SELECT_COLUMNS referenced cleanly if needed in future expansions
const _: &str = ITEM_SELECT_COLUMNS;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_like_pattern_normalizes_accents_kana_and_spaces() {
        let (norm, pattern) = build_like_pattern("  Café   Édition  ");
        assert_eq!(norm, "cafe   edition");
        assert_eq!(pattern, "%cafe%edition%");

        let (kana_norm, kana_pattern) = build_like_pattern("ふりーれん");
        assert_eq!(kana_norm, "フリーレン");
        assert_eq!(kana_pattern, "%フリーレン%");

        let (percent_norm, percent_pattern) = build_like_pattern("100% a_b");
        assert_eq!(percent_norm, "100% a_b");
        assert_eq!(percent_pattern, r"%100\%%a\_b%");
    }

    #[test]
    fn entity_url_formats_private_and_shared_routes() {
        assert_eq!(entity_url("item", "abc", None), "/items/abc");
        assert_eq!(
            entity_url("collection", "c1", Some("alice")),
            "/user/alice/collections/c1"
        );
        assert_eq!(
            entity_url("wishlist", "w1", Some("bob")),
            "/user/bob/wishlists/w1"
        );
    }
}
