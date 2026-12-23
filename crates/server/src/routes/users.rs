use axum::extract::{Path, Query, RawQuery};
use axum::response::Response;
use http::StatusCode;
use koillection_shared::user_iri;

use crate::api::content_negotiation::{
    collection_response, item_response, PageMeta, PaginationParams, ResponseFormat,
};
use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;

/// `GET /api/users`
/// Returns only the authenticated user (enforcing ownership isolation).
pub async fn list_users(
    auth: AuthUser,
    format: ResponseFormat,
    RawQuery(raw_query): RawQuery,
    Query(pagination): Query<PaginationParams>,
) -> Response {
    let dto = auth.user.to_dto();
    collection_response(
        format,
        "User",
        "/api/users",
        vec![dto],
        PageMeta {
            page: pagination.page(),
            items_per_page: pagination.items_per_page(),
            total_items: 1,
            query: raw_query.as_deref(),
        },
        |u| user_iri(&u.id),
    )
}

/// `GET /api/users/{id}`
/// Returns the user if `{id}` matches the authenticated user; returns `404 Not Found` otherwise.
pub async fn get_user(
    auth: AuthUser,
    format: ResponseFormat,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    if auth.user.id.trim() != id.trim() {
        return Err(ApiError::not_found("Not Found"));
    }
    let dto = auth.user.to_dto();
    let iri = user_iri(&dto.id);
    Ok(item_response(format, StatusCode::OK, "User", &iri, &dto))
}
