pub mod auth;
pub mod collections;
pub mod display_configurations;
pub mod docs;
pub mod items;
pub mod users;

use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use http::header::{self, HeaderValue};
use http::{Method, StatusCode};
use regex::Regex;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::state::AppState;

pub fn build_router(state: AppState) -> Router {
    let cors = build_cors_layer(state.config.cors_allow_origin.as_deref());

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
        // Auth endpoints
        .route(
            "/api/authentication_token",
            post(auth::authentication_token),
        )
        .route("/api/auth/login", post(auth::spa_login))
        .route("/api/auth/first-connection", post(auth::first_connection))
        .route("/api/auth/refresh", post(auth::refresh))
        .route("/api/auth/status", get(auth::status))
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
        // Items endpoints
        .route(
            "/api/items",
            get(items::list_items).post(items::create_item),
        )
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
        .route("/api/items/{id}/image", post(items::upload_item_image))
        // SPA DisplayConfiguration endpoints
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
        // Protected catch-all for any /api/* route not yet implemented (enforces 401 when unauthenticated)
        .route("/api/{*rest}", axum::routing::any(protected_api_fallback));

    let index_html_path = state.config.static_dir.join("index.html");
    let spa_router = if index_html_path.exists() {
        Router::new().fallback_service(
            ServeDir::new(&state.config.static_dir)
                .not_found_service(ServeFile::new(index_html_path)),
        )
    } else {
        Router::new().fallback(get(spa_placeholder))
    };

    Router::new()
        .merge(api_routes)
        .merge(uploads_service)
        .merge(spa_router)
        .layer(middleware::from_fn(security_headers_middleware))
        .layer(cors)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn protected_api_fallback(_auth: AuthUser) -> impl IntoResponse {
    ApiError::not_found("Resource not found")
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

async fn security_headers_middleware(req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("same-origin"),
    );
    resp
}

fn build_cors_layer(origin_pattern: Option<&str>) -> CorsLayer {
    let allow_origin = match origin_pattern {
        Some(pattern) => match Regex::new(pattern) {
            Ok(re) => AllowOrigin::predicate(move |origin: &HeaderValue, _| {
                origin.to_str().map(|s| re.is_match(s)).unwrap_or(false)
            }),
            Err(_) => AllowOrigin::any(),
        },
        None => AllowOrigin::any(),
    };

    CorsLayer::new()
        .allow_origin(allow_origin)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE, header::ACCEPT])
}
