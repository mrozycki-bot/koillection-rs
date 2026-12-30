pub mod admin;
pub mod advanced_searches;
pub mod albums;
pub mod auth;
pub mod choice_lists;
pub mod collections;
pub mod data;
pub mod display_configurations;
pub mod docs;
pub mod exports;
pub mod github_pages;
pub mod imports;
pub mod inventories;
pub mod items;
pub mod loans;
pub mod logs;
pub mod me;
pub mod metrics;
pub mod oidc;
pub mod photos;
pub mod public_config;
pub mod scrapers;
pub mod search;
pub mod shared;
pub mod statistics;
pub mod tag_categories;
pub mod tags;
pub mod templates;
pub mod users;
pub mod wishes;
pub mod wishlists;

use std::path::Path as FilePath;
use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Request};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, get_service, post};
use axum::Router;
use http::header::{self, HeaderValue};
use http::{Method, StatusCode};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

use crate::api::error::ApiError;
use crate::api::request_security::{no_store, protect, RequestSecurity};
use crate::auth::extractor::{AuthUser, AuthUserIdSlot};
use crate::auth::oidc::{CALLBACK_PATH, LOGIN_PATH};
use crate::services::github_pages::notify_content_changed;
use crate::state::AppState;

pub fn build_router(state: AppState) -> Router {
    let uploads_service = Router::new()
        .nest_service("/uploads", ServeDir::new(&state.config.uploads_dir))
        .layer(middleware::from_fn(uploads_csp_middleware));

    let api_routes = Router::new()
        // Public API discovery & docs
        .route("/api", get(docs::api_entrypoint))
        .route("/api/", get(docs::api_entrypoint))
        .route("/api/index.json", get(docs::api_entrypoint_json))
        .route("/api/index.jsonld", get(docs::api_entrypoint_jsonld))
        .route("/api/index.html", get(docs::api_docs_html))
        .route("/api/docs", get(docs::api_docs))
        .route("/api/docs.json", get(docs::api_docs_openapi))
        .route("/api/docs.jsonld", get(docs::api_docs_hydra))
        .route("/api/contexts/{name}", get(docs::api_context))
        // Public config, PWA manifest & Prometheus metrics (no auth required)
        .route("/api/config/public", get(public_config::get_public_config))
        .route("/manifest.json", get(public_config::get_manifest))
        .route("/api/metrics", get(metrics::get_metrics))
        // Auth endpoints
        .route(
            "/api/authentication_token",
            post(auth::authentication_token),
        )
        .route("/api/auth/login", post(auth::spa_login))
        .route("/api/auth/logout", post(auth::logout))
        .route("/api/auth/first-connection", post(auth::first_connection))
        .route("/api/auth/refresh", post(auth::refresh))
        .route("/api/auth/status", get(auth::status))
        .route(LOGIN_PATH, get(oidc::login))
        .route(CALLBACK_PATH, get(oidc::callback))
        .route("/api/me/oidc", get(oidc::get_link))
        .route("/api/me/oidc/link", post(oidc::start_link))
        .route("/api/me/oidc/unlink", post(oidc::unlink))
        // Users endpoints
        .route("/api/users", get(users::list_users))
        .route("/api/users/{id}", get(users::get_user))
        // Collections endpoints
        .route(
            "/api/collections",
            get(collections::list_collections).post(collections::create_collection),
        )
        .route(
            "/api/collections/{id}",
            get(collections::get_collection)
                .put(collections::update_collection)
                .patch(collections::update_collection)
                .delete(collections::delete_collection),
        )
        .route(
            "/api/collections/counters",
            get(collections::get_all_counters),
        )
        .route(
            "/api/collections/{id}/totals",
            get(collections::get_collection_totals),
        )
        .route(
            "/api/collections/{id}/delete-impact",
            get(collections::get_collection_delete_impact),
        )
        .route(
            "/api/collections/{id}/children",
            get(collections::list_collection_children),
        )
        .route(
            "/api/collections/{id}/parent",
            get(collections::get_collection_parent),
        )
        .route(
            "/api/collections/{id}/items",
            get(collections::list_collection_items),
        )
        .route(
            "/api/collections/available-columns",
            get(collections::list_root_available_columns),
        )
        .route(
            "/api/collections/{id}/children/available-columns",
            get(collections::list_children_available_columns),
        )
        .route(
            "/api/collections/{id}/items/available-columns",
            get(collections::list_items_available_columns),
        )
        .route(
            "/api/collections/{id}/image",
            post(collections::upload_collection_image),
        )
        .route(
            "/api/collections/{id}/guess-item-name",
            get(collections::guess_item_name),
        )
        .route(
            "/api/collections/{id}/breadcrumbs",
            get(collections::get_collection_breadcrumbs),
        )
        .route(
            "/api/collections/{id}/batch-tagging",
            post(tags::batch_tag_collection),
        )
        // Items endpoints
        .route(
            "/api/items",
            get(items::list_items).post(items::create_item),
        )
        .route("/api/items/autocomplete", get(items::autocomplete_items))
        .route(
            "/api/items/{id}",
            get(items::get_item)
                .put(items::update_item)
                .patch(items::update_item)
                .delete(items::delete_item),
        )
        .route(
            "/api/items/{id}/collection",
            get(items::get_item_collection),
        )
        .route(
            "/api/items/{id}/neighbours",
            get(items::get_item_neighbours),
        )
        .route("/api/items/{id}/image", post(items::upload_item_image))
        .route("/api/items/{id}/tags", get(items::list_item_tags))
        .route(
            "/api/items/{id}/related_items",
            get(items::list_item_related_items),
        )
        .route(
            "/api/items/{id}/all-related-items",
            get(items::list_item_all_related_items),
        )
        // Tag Categories endpoints
        .route(
            "/api/tag_categories",
            get(tag_categories::list_tag_categories).post(tag_categories::create_tag_category),
        )
        .route(
            "/api/tag_categories/{id}",
            get(tag_categories::get_tag_category)
                .put(tag_categories::update_tag_category)
                .patch(tag_categories::update_tag_category)
                .delete(tag_categories::delete_tag_category),
        )
        .route(
            "/api/tag_categories/{id}/tags",
            get(tag_categories::list_tag_category_tags),
        )
        // Tags endpoints
        .route("/api/tags", get(tags::list_tags).post(tags::create_tag))
        .route(
            "/api/tags/unused",
            get(tags::get_unused_tags).delete(tags::delete_unused_tags),
        )
        .route("/api/tags/usage", get(tags::list_tag_usage))
        .route("/api/tags/autocomplete", get(tags::autocomplete_tags))
        .route(
            "/api/tags/{id}",
            get(tags::get_tag)
                .put(tags::update_tag)
                .patch(tags::update_tag)
                .delete(tags::delete_tag),
        )
        .route("/api/tags/{id}/image", post(tags::upload_tag_image))
        .route("/api/tags/{id}/items", get(tags::list_tag_items))
        .route(
            "/api/tags/{id}/category",
            get(tags::get_tag_category_for_tag),
        )
        .route(
            "/api/tags/{id}/display-configuration",
            get(tags::get_tag_display_configuration),
        )
        // Data endpoints
        .route("/api/data", get(data::list_data).post(data::create_datum))
        .route(
            "/api/data/{id}",
            get(data::get_datum)
                .put(data::update_datum)
                .patch(data::update_datum)
                .delete(data::delete_datum),
        )
        .route("/api/data/{id}/collection", get(data::get_datum_collection))
        .route("/api/data/{id}/item", get(data::get_datum_item))
        .route("/api/data/{id}/image", post(data::upload_datum_image))
        .route("/api/data/{id}/file", post(data::upload_datum_file))
        .route("/api/data/{id}/video", post(data::upload_datum_video))
        .route(
            "/api/collections/{id}/data",
            get(data::list_collection_data),
        )
        .route("/api/items/{id}/data", get(data::list_item_data))
        .route("/api/signatures", get(data::list_signatures))
        .route(
            "/api/collections/{id}/common-fields",
            get(data::list_collection_common_fields),
        )
        .route(
            "/api/collections/{id}/collection-fields",
            get(data::list_collection_fields),
        )
        // Templates & Fields endpoints
        .route(
            "/api/templates",
            get(templates::list_templates).post(templates::create_template),
        )
        .route(
            "/api/templates/{id}",
            get(templates::get_template)
                .put(templates::update_template)
                .patch(templates::update_template)
                .delete(templates::delete_template),
        )
        .route(
            "/api/templates/{id}/fields",
            get(templates::list_template_fields),
        )
        .route(
            "/api/collections/{id}/items_default_template",
            get(templates::get_collection_default_template),
        )
        .route(
            "/api/fields",
            get(templates::list_fields).post(templates::create_field),
        )
        .route(
            "/api/fields/{id}",
            get(templates::get_field)
                .put(templates::update_field)
                .patch(templates::update_field)
                .delete(templates::delete_field),
        )
        .route(
            "/api/fields/{id}/template",
            get(templates::get_field_template),
        )
        // Choice Lists endpoints
        .route(
            "/api/choice_lists",
            get(choice_lists::list_choice_lists).post(choice_lists::create_choice_list),
        )
        .route(
            "/api/choice_lists/{id}",
            get(choice_lists::get_choice_list)
                .put(choice_lists::update_choice_list)
                .patch(choice_lists::update_choice_list)
                .delete(choice_lists::delete_choice_list),
        )
        // Wishlists endpoints
        .route(
            "/api/wishlists",
            get(wishlists::list_wishlists).post(wishlists::create_wishlist),
        )
        .route(
            "/api/wishlists/{id}",
            get(wishlists::get_wishlist)
                .put(wishlists::update_wishlist)
                .patch(wishlists::update_wishlist)
                .delete(wishlists::delete_wishlist),
        )
        .route(
            "/api/wishlists/{id}/delete-impact",
            get(wishlists::get_wishlist_delete_impact),
        )
        .route(
            "/api/wishlists/{id}/children",
            get(wishlists::list_wishlist_children),
        )
        .route(
            "/api/wishlists/{id}/parent",
            get(wishlists::get_wishlist_parent),
        )
        .route(
            "/api/wishlists/{id}/wishes",
            get(wishlists::list_wishlist_wishes),
        )
        .route(
            "/api/wishlists/{id}/image",
            post(wishlists::upload_wishlist_image),
        )
        .route(
            "/api/wishlists/{id}/breadcrumbs",
            get(wishlists::get_wishlist_breadcrumbs),
        )
        .route(
            "/api/wishlists/{id}/sort-wishes",
            post(wishlists::sort_wishlist_wishes),
        )
        // Wishes endpoints
        .route(
            "/api/wishes",
            get(wishes::list_wishes).post(wishes::create_wish),
        )
        .route(
            "/api/wishes/{id}",
            get(wishes::get_wish)
                .put(wishes::update_wish)
                .patch(wishes::update_wish)
                .delete(wishes::delete_wish),
        )
        .route("/api/wishes/{id}/wishlist", get(wishes::get_wish_wishlist))
        .route("/api/wishes/{id}/image", post(wishes::upload_wish_image))
        .route("/api/wishes/{id}/transfer", post(wishes::transfer_wish))
        // Albums endpoints
        .route(
            "/api/albums",
            get(albums::list_albums).post(albums::create_album),
        )
        .route(
            "/api/albums/{id}",
            get(albums::get_album)
                .put(albums::update_album)
                .patch(albums::update_album)
                .delete(albums::delete_album),
        )
        .route(
            "/api/albums/{id}/delete-impact",
            get(albums::get_album_delete_impact),
        )
        .route(
            "/api/albums/{id}/children",
            get(albums::list_album_children),
        )
        .route("/api/albums/{id}/parent", get(albums::get_album_parent))
        .route("/api/albums/{id}/photos", get(albums::list_album_photos))
        .route("/api/albums/{id}/image", post(albums::upload_album_image))
        .route(
            "/api/albums/{id}/breadcrumbs",
            get(albums::get_album_breadcrumbs),
        )
        // Photos endpoints
        .route(
            "/api/photos",
            get(photos::list_photos).post(photos::create_photo),
        )
        .route(
            "/api/photos/{id}",
            get(photos::get_photo)
                .put(photos::update_photo)
                .patch(photos::update_photo)
                .delete(photos::delete_photo),
        )
        .route("/api/photos/{id}/album", get(photos::get_photo_album))
        .route("/api/photos/{id}/image", post(photos::upload_photo_image))
        // Loans endpoints
        .route(
            "/api/loans",
            get(loans::list_loans).post(loans::create_loan),
        )
        .route(
            "/api/loans/{id}",
            get(loans::get_loan)
                .put(loans::update_loan)
                .patch(loans::update_loan)
                .delete(loans::delete_loan),
        )
        .route("/api/loans/{id}/item", get(loans::get_loan_item))
        .route("/api/loans/{id}/return", post(loans::return_loan))
        .route("/api/items/{id}/loans", get(loans::list_item_loans))
        // Inventories endpoints
        .route(
            "/api/inventories",
            get(inventories::list_inventories).post(inventories::create_inventory),
        )
        .route(
            "/api/inventories/{id}",
            get(inventories::get_inventory).delete(inventories::delete_inventory),
        )
        .route(
            "/api/inventories/{id}/check",
            post(inventories::check_inventory_item),
        )
        // Logs endpoints
        .route("/api/logs", get(logs::list_logs))
        .route("/api/logs/{id}", get(logs::get_log))
        // Quick Search & Autocomplete endpoints
        .route("/api/search", get(search::quick_search))
        .route("/api/search/autocomplete", get(search::autocomplete))
        // Advanced Saved Searches endpoints
        .route(
            "/api/advanced-searches",
            get(advanced_searches::list_advanced_searches)
                .post(advanced_searches::create_advanced_search),
        )
        .route(
            "/api/advanced-searches/datum-labels",
            get(advanced_searches::list_datum_labels),
        )
        .route(
            "/api/advanced-searches/execute",
            post(advanced_searches::execute_adhoc_search),
        )
        .route(
            "/api/advanced-searches/{id}",
            get(advanced_searches::get_advanced_search)
                .put(advanced_searches::update_advanced_search)
                .delete(advanced_searches::delete_advanced_search),
        )
        .route(
            "/api/advanced-searches/{id}/execute",
            post(advanced_searches::execute_saved_search),
        )
        // Statistics endpoints
        .route("/api/statistics", get(statistics::get_statistics))
        // Tools: Exports endpoints (API + legacy direct download paths)
        .route("/api/exports/csv", get(exports::export_csv))
        .route("/api/exports/images", get(exports::export_images))
        .route(
            "/api/exports/printable-list",
            get(exports::export_printable_list_json),
        )
        .route("/tools/export/csv", get(exports::export_csv))
        .route("/tools/export/images", get(exports::export_images))
        .route(
            "/tools/export/printable-list",
            get(exports::export_printable_list_html),
        )
        // Tools: GitHub Pages Automated Export endpoints
        .route(
            "/api/exports/github-pages/config",
            get(github_pages::get_config).put(github_pages::update_config),
        )
        .route(
            "/api/exports/github-pages/ssh-key",
            post(github_pages::generate_ssh_key),
        )
        .route(
            "/api/exports/github-pages/check-visibility",
            post(github_pages::check_visibility),
        )
        .route(
            "/api/exports/github-pages/test-connection",
            post(github_pages::test_connection),
        )
        .route(
            "/api/exports/github-pages/host-key",
            axum::routing::put(github_pages::update_host_key),
        )
        .route(
            "/api/exports/github-pages/trigger",
            post(github_pages::trigger_export),
        )
        // Tools: Async Bulk Imports endpoints
        .route(
            "/api/collections/{id}/imports/upload",
            post(imports::upload_import),
        )
        .route(
            "/api/collections/{id}/imports/{draft_id}",
            get(imports::get_import_draft),
        )
        .route(
            "/api/collections/{id}/imports/{draft_id}/mapping",
            axum::routing::put(imports::update_import_mapping),
        )
        .route(
            "/api/collections/{id}/imports/{draft_id}/preview",
            get(imports::preview_import),
        )
        .route(
            "/api/collections/{id}/imports/{draft_id}/image",
            get(imports::get_import_draft_image),
        )
        .route(
            "/api/collections/{id}/imports/{draft_id}/execute",
            post(imports::execute_import),
        )
        .route("/api/imports", get(imports::list_imports))
        .route("/api/imports/{id}", get(imports::get_import))
        // Scrapers endpoints
        .route(
            "/api/scrapers",
            get(scrapers::list_scrapers).post(scrapers::create_scraper),
        )
        .route("/api/scrapers/import", post(scrapers::import_scraper))
        .route(
            "/api/scrapers/{id}",
            get(scrapers::get_scraper)
                .put(scrapers::update_scraper)
                .delete(scrapers::delete_scraper),
        )
        .route("/api/scrapers/{id}/export", get(scrapers::export_scraper))
        .route("/api/scrapers/{id}/scrape", post(scrapers::execute_scraper))
        // Public / Internal Shared endpoints
        .route("/api/shared/{username}", get(shared::get_shared_profile))
        .route(
            "/api/shared/{username}/features",
            get(shared::get_shared_features),
        )
        .route(
            "/api/shared/{username}/headings",
            get(shared::get_shared_headings),
        )
        .route(
            "/api/shared/{username}/collections",
            get(shared::list_shared_collections),
        )
        .route(
            "/api/shared/{username}/collections/{id}",
            get(shared::get_shared_collection),
        )
        .route(
            "/api/shared/{username}/collections/{id}/items",
            get(shared::list_shared_collection_items),
        )
        .route(
            "/api/shared/{username}/items/{id}",
            get(shared::get_shared_item),
        )
        .route("/api/shared/{username}/tags", get(shared::list_shared_tags))
        .route(
            "/api/shared/{username}/tags/{id}",
            get(shared::get_shared_tag),
        )
        .route(
            "/api/shared/{username}/tags/{tag_id}/items/{item_id}",
            get(shared::get_shared_tag_item),
        )
        .route(
            "/api/shared/{username}/wishlists",
            get(shared::list_shared_wishlists),
        )
        .route(
            "/api/shared/{username}/wishlists/{id}",
            get(shared::get_shared_wishlist),
        )
        .route(
            "/api/shared/{username}/albums",
            get(shared::list_shared_albums),
        )
        .route(
            "/api/shared/{username}/albums/{id}",
            get(shared::get_shared_album),
        )
        .route(
            "/api/shared/{username}/signatures",
            get(shared::list_shared_signatures),
        )
        .route(
            "/api/shared/{username}/search",
            get(search::shared_quick_search),
        )
        .route(
            "/api/shared/{username}/search/autocomplete",
            get(search::shared_autocomplete),
        )
        .route(
            "/api/shared/{username}/statistics",
            get(statistics::get_shared_statistics),
        )
        // SPA Profile, Settings & DisplayConfiguration endpoints
        .route(
            "/api/me",
            get(me::get_me).patch(me::update_me).put(me::update_me),
        )
        .route(
            "/api/me/avatar",
            post(me::upload_avatar).delete(me::delete_avatar),
        )
        .route(
            "/api/me/display-configurations",
            get(display_configurations::get_root_display_configurations),
        )
        .route(
            "/api/display-configurations/{id}",
            get(display_configurations::get_display_configuration)
                .put(display_configurations::update_display_configuration)
                .patch(display_configurations::update_display_configuration),
        )
        // Admin endpoints (ROLE_ADMIN required)
        .route("/api/admin/dashboard", get(admin::get_dashboard))
        .route(
            "/api/admin/users",
            get(admin::list_users).post(admin::create_user),
        )
        .route(
            "/api/admin/users/{id}",
            get(admin::get_user)
                .put(admin::update_user)
                .patch(admin::update_user)
                .delete(admin::delete_user),
        )
        .route(
            "/api/admin/configuration",
            get(admin::get_configuration).put(admin::update_configuration),
        )
        .route(
            "/api/admin/configuration/logo",
            post(admin::upload_logo).delete(admin::delete_logo),
        )
        .route("/api/admin/errors", get(admin::list_errors))
        .route("/api/admin/errors/{id}", get(admin::get_error))
        .route("/api/admin/refresh-caches", post(admin::refresh_caches))
        .route("/api/admin/export/images", get(admin::export_all_images))
        // Protected catch-all for any /api/* route not yet implemented (enforces 401 when unauthenticated)
        .route("/api/{*rest}", axum::routing::any(protected_api_fallback))
        .layer(middleware::from_fn(no_store));

    let index_html_path = state.config.static_dir.join("index.html");
    let spa_router = if index_html_path.exists() {
        web_app_router(&state.config.static_dir, &index_html_path)
    } else {
        Router::new().fallback(get(spa_placeholder))
    };

    let upload_limit = state.config.upload_max_filesize;

    let routes = Router::new()
        .merge(api_routes)
        .merge(uploads_service)
        .merge(spa_router)
        .layer(DefaultBodyLimit::max(upload_limit))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            github_pages_change_middleware,
        ));

    protect(routes, &state.security)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn protected_api_fallback(_auth: AuthUser) -> impl IntoResponse {
    ApiError::not_found("Resource not found")
}

/// Serves the files of the web app, and the app itself for the addresses of its pages.
fn web_app_router<S>(static_dir: &FilePath, index_html_path: &FilePath) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let app_page = get_service(ServeFile::new(index_html_path))
        .layer(middleware::from_fn(missing_file_middleware));
    let fonts = get_service(ServeDir::new(static_dir.join("fonts")))
        .layer(middleware::from_fn(font_cache_middleware));
    Router::new()
        .nest_service("/fonts", fonts)
        .fallback_service(ServeDir::new(static_dir).fallback(app_page))
}

/// Fonts almost never change. Without this, browsers would ask for them again and again, and the
/// text would flicker.
async fn font_cache_middleware(req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    if resp.status() != StatusCode::NOT_FOUND {
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=2592000"),
        );
    }
    resp
}

/// Missing scripts and images also get the page of the app, but with 404. No page of the app has a
/// dot in the last part of its address: they are fixed words, UUIDs and usernames.
async fn missing_file_middleware(req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let is_file = path
        .rsplit('/')
        .next()
        .is_some_and(|name| name.contains('.'));
    let mut resp = next.run(req).await;
    if is_file {
        *resp.status_mut() = StatusCode::NOT_FOUND;
    }
    resp
}

async fn spa_placeholder() -> impl IntoResponse {
    (
        StatusCode::OK,
        Html(
            "<!doctype html><html><head><title>Koillection</title></head>\
             <body><p>Koillection server running (frontend dist not found).</p></body></html>",
        ),
    )
}

async fn uploads_csp_middleware(req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    resp.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    resp
}

async fn github_pages_change_middleware(
    axum::extract::State(state): axum::extract::State<AppState>,
    mut req: Request,
    next: Next,
) -> Response {
    let is_mutation = matches!(
        *req.method(),
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    let path = req.uri().path();
    let affects_exported_content = is_mutation
        && (path.starts_with("/api/collections")
            || path.starts_with("/api/items")
            || path.starts_with("/api/data")
            || path.starts_with("/api/tags")
            || path.starts_with("/api/tag_categories")
            || path.starts_with("/api/wishlists")
            || path.starts_with("/api/wishes")
            || path.starts_with("/api/albums")
            || path.starts_with("/api/photos"));

    let slot = if affects_exported_content {
        let s = AuthUserIdSlot::default();
        req.extensions_mut().insert(s.clone());
        Some(s)
    } else {
        None
    };

    let resp = next.run(req).await;

    if let Some(slot) = slot {
        if resp.status().is_success() {
            if let Some(owner_id) = slot.0.get() {
                notify_content_changed(&state.pool, &state.github_pages_tx, owner_id).await;
            }
        }
    }

    resp
}

/// Builds a safe read-only router served when an existing legacy Koillection database is older than 1.7.0.
///
/// - `GET /api/config/public` returns `200 OK` with `legacyDbIncompatible` populated so the frontend
///   can display the upgrade notice.
/// - All other `/api` and `/api/*` endpoints return `503 Service Unavailable`.
/// - Non-API routes serve the SPA frontend (or a fallback HTML upgrade notice if `index.html` is absent).
pub fn build_legacy_incompatible_router(
    static_dir: &FilePath,
    security: &Arc<RequestSecurity>,
    info: koillection_shared::LegacyDbIncompatibleDto,
) -> Router {
    let public_config_info = info.clone();
    let api_unavailable_info = info.clone();
    let api_root_unavailable_info = info.clone();
    let html_fallback_info = info;

    let api_routes = Router::new()
        .route(
            "/api/config/public",
            get(move || {
                let info = public_config_info.clone();
                async move {
                    axum::Json(koillection_shared::PublicConfigDto {
                        legacy_db_incompatible: Some(info),
                        ..Default::default()
                    })
                }
            }),
        )
        .route(
            "/api",
            axum::routing::any(move || {
                let info = api_root_unavailable_info.clone();
                async move { legacy_incompatible_api_response(info) }
            }),
        )
        .route(
            "/api/{*rest}",
            axum::routing::any(move || {
                let info = api_unavailable_info.clone();
                async move { legacy_incompatible_api_response(info) }
            }),
        );

    let index_html_path = static_dir.join("index.html");
    let spa_router = if index_html_path.exists() {
        web_app_router(static_dir, &index_html_path)
    } else {
        Router::new().fallback(get(move || {
            let info = html_fallback_info.clone();
            async move {
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Html(format!(
                        "<!doctype html><html><head><meta charset=\"utf-8\">\
                         <title>Database Upgrade Required - Koillection</title></head>\
                         <body style=\"font-family:sans-serif;max-width:40rem;margin:4rem auto;padding:0 1rem;\">\
                         <h1>Database Upgrade Required</h1>\
                         <p>{}</p>\
                         <p>Detected version: <strong>{}</strong></p>\
                         <p>Minimum supported version: <strong>{}</strong></p>\
                         </body></html>",
                        info.message, info.detected_version, info.minimum_version
                    )),
                )
            }
        }))
    };

    protect(Router::new().merge(api_routes).merge(spa_router), security)
        .layer(TraceLayer::new_for_http())
}

fn legacy_incompatible_api_response(
    info: koillection_shared::LegacyDbIncompatibleDto,
) -> impl IntoResponse {
    let detail = info.message.clone();
    (
        StatusCode::SERVICE_UNAVAILABLE,
        axum::Json(serde_json::json!({
            "status": 503,
            "title": "Database Upgrade Required",
            "detail": detail,
            "legacyDbIncompatible": info,
        })),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{to_bytes, Body};
    use tower::ServiceExt;

    fn default_security() -> Arc<RequestSecurity> {
        Arc::new(RequestSecurity::new(None, None).expect("default settings"))
    }

    fn sample_incompatible_info() -> koillection_shared::LegacyDbIncompatibleDto {
        koillection_shared::LegacyDbIncompatibleDto {
            detected_version: "1.6.16–1.6.18".to_string(),
            detected_migration: Some(
                r"App\Migrations\Postgresql\Version20250722213515".to_string(),
            ),
            minimum_version: "1.7.0".to_string(),
            minimum_migration: "Version20250824174425".to_string(),
            message: "Upgrade required".to_string(),
        }
    }

    #[tokio::test]
    async fn fonts_have_their_type_and_are_cached() {
        let tmp = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(tmp.path().join("fonts")).expect("folder");
        std::fs::write(tmp.path().join("fonts/figtree.woff2"), "font").expect("font");
        let index = tmp.path().join("index.html");
        std::fs::write(&index, "app").expect("page");
        let app: Router = web_app_router(tmp.path(), &index);
        let get = |path: &str| {
            let request = http::Request::builder()
                .uri(path)
                .body(Body::empty())
                .expect("request");
            app.clone().oneshot(request)
        };

        let font = get("/fonts/figtree.woff2").await.expect("response");
        assert_eq!(font.status(), StatusCode::OK);
        assert_eq!(font.headers()[header::CONTENT_TYPE], "font/woff2");
        assert_eq!(
            font.headers()[header::CACHE_CONTROL],
            "public, max-age=2592000"
        );

        let missing = get("/fonts/other.woff2").await.expect("response");
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        assert!(!missing.headers().contains_key(header::CACHE_CONTROL));

        let page = get("/collections").await.expect("response");
        assert_eq!(page.status(), StatusCode::OK);
        assert!(!page.headers().contains_key(header::CACHE_CONTROL));
    }

    #[tokio::test]
    async fn legacy_incompatible_router_serves_public_config_with_notice() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let app = build_legacy_incompatible_router(
            tmp.path(),
            &default_security(),
            sample_incompatible_info(),
        );

        let resp = app
            .oneshot(
                http::Request::builder()
                    .uri("/api/config/public")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");

        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.expect("body");
        let dto: koillection_shared::PublicConfigDto =
            serde_json::from_slice(&bytes).expect("valid PublicConfigDto JSON");
        let info = dto
            .legacy_db_incompatible
            .expect("legacyDbIncompatible should be populated");
        assert_eq!(info.detected_version, "1.6.16–1.6.18");
        assert_eq!(info.minimum_version, "1.7.0");
    }

    #[tokio::test]
    async fn legacy_incompatible_router_returns_503_for_other_api_routes() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let app = build_legacy_incompatible_router(
            tmp.path(),
            &default_security(),
            sample_incompatible_info(),
        );

        let resp = app
            .clone()
            .oneshot(
                http::Request::builder()
                    .uri("/api/collections")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.expect("body");
        let json: serde_json::Value = serde_json::from_slice(&bytes).expect("valid JSON");
        assert_eq!(json["status"], 503);
        assert_eq!(json["title"], "Database Upgrade Required");
        assert_eq!(json["legacyDbIncompatible"]["minimumVersion"], "1.7.0");

        let login_resp = app
            .oneshot(
                http::Request::builder()
                    .method(Method::POST)
                    .uri("/api/auth/login")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(login_resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn pages_of_the_app_answer_200_and_missing_files_404() {
        let tmp = tempfile::tempdir().expect("tempdir");
        std::fs::write(tmp.path().join("index.html"), "the app").expect("index.html");
        std::fs::write(tmp.path().join("app.js"), "a script").expect("app.js");
        let app = build_legacy_incompatible_router(
            tmp.path(),
            &default_security(),
            sample_incompatible_info(),
        );

        for (path, status, body) in [
            ("/", StatusCode::OK, "the app"),
            ("/collections", StatusCode::OK, "the app"),
            ("/user/alice", StatusCode::OK, "the app"),
            ("/search?term=a.b", StatusCode::OK, "the app"),
            ("/app.js", StatusCode::OK, "a script"),
            ("/missing.js", StatusCode::NOT_FOUND, "the app"),
            ("/assets/missing.js", StatusCode::NOT_FOUND, "the app"),
        ] {
            let request = http::Request::builder()
                .uri(path)
                .body(Body::empty())
                .expect("request");
            let resp = app.clone().oneshot(request).await.expect("response");
            assert_eq!(resp.status(), status, "{path}");
            let bytes = to_bytes(resp.into_body(), usize::MAX).await.expect("body");
            assert_eq!(bytes, body, "{path}");
        }
    }
}
