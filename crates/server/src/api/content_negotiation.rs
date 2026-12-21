use axum::body::Bytes;
use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::response::{IntoResponse, Response};
use http::header::{ACCEPT, CONTENT_TYPE};
use http::request::Parts;
use http::{HeaderValue, StatusCode};
use koillection_shared::{HydraCollection, HydraView};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::api::error::ApiError;

pub const DEFAULT_ITEMS_PER_PAGE: u64 = 30;

/// Negotiated response format derived from the HTTP `Accept` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseFormat {
    JsonLd,
    Json,
    OpenApi,
    Html,
}

impl ResponseFormat {
    pub fn from_accept(accept: Option<&str>) -> Self {
        let Some(raw) = accept else {
            return Self::JsonLd;
        };
        let lower = raw.to_ascii_lowercase();
        if lower.contains("application/vnd.openapi+json") {
            return Self::OpenApi;
        }
        if lower.contains("application/ld+json") {
            return Self::JsonLd;
        }
        if lower.contains("application/json") {
            return Self::Json;
        }
        if lower.contains("text/html") {
            return Self::Html;
        }
        Self::JsonLd
    }
}

impl<S> FromRequestParts<S> for ResponseFormat
where
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let accept = parts.headers.get(ACCEPT).and_then(|v| v.to_str().ok());
        Ok(Self::from_accept(accept))
    }
}

/// Standard API Platform pagination query parameters (defaults to 30 items/page).
#[derive(Debug, Clone, Deserialize)]
pub struct PaginationParams {
    pub page: Option<u64>,
    #[serde(alias = "itemsPerPage")]
    pub items_per_page: Option<u64>,
}

impl PaginationParams {
    pub fn page(&self) -> u64 {
        self.page.unwrap_or(1).max(1)
    }

    pub fn items_per_page(&self) -> u64 {
        self.items_per_page
            .unwrap_or(DEFAULT_ITEMS_PER_PAGE)
            .clamp(1, 1000)
    }

    pub fn offset(&self) -> u64 {
        (self.page() - 1) * self.items_per_page()
    }
}

/// Builds a `HydraView` pagination block when a collection spans multiple pages or pagination is active.
pub fn build_hydra_view(
    base_path: &str,
    page: u64,
    items_per_page: u64,
    total_items: u64,
) -> Option<HydraView> {
    let last_page = if total_items == 0 {
        1
    } else {
        total_items.div_ceil(items_per_page)
    };

    if last_page <= 1 && page == 1 {
        return None;
    }

    let separator = if base_path.contains('?') { '&' } else { '?' };
    let page_url = |p: u64| format!("{base_path}{separator}page={p}");

    Some(HydraView {
        id: page_url(page),
        kind: "PartialCollectionView".to_string(),
        first: Some(page_url(1)),
        last: Some(page_url(last_page)),
        previous: (page > 1).then(|| page_url(page - 1)),
        next: (page < last_page).then(|| page_url(page + 1)),
    })
}

/// Enriches a serialized JSON object with `@id`, `@type`, and optionally `@context` for JSON-LD.
pub fn enrich_json_ld_item<T: Serialize>(
    item: &T,
    iri: &str,
    type_name: &str,
    context: Option<&str>,
) -> Value {
    let mut value = serde_json::to_value(item).unwrap_or(Value::Object(Map::new()));
    if let Value::Object(ref mut map) = value {
        let mut enriched = Map::new();
        if let Some(ctx) = context {
            enriched.insert("@context".to_string(), Value::String(ctx.to_string()));
        }
        enriched.insert("@id".to_string(), Value::String(iri.to_string()));
        enriched.insert("@type".to_string(), Value::String(type_name.to_string()));
        for (k, v) in std::mem::take(map) {
            enriched.insert(k, v);
        }
        *map = enriched;
    }
    value
}

/// Renders a single resource item with `Accept` content negotiation (`application/ld+json` vs `application/json`).
pub fn item_response<T: Serialize>(
    format: ResponseFormat,
    status: StatusCode,
    resource_type: &str,
    iri: &str,
    item: &T,
) -> Response {
    match format {
        ResponseFormat::Json => json_response(status, "application/json; charset=utf-8", item),
        _ => {
            let context = format!("/api/contexts/{resource_type}");
            let enriched = enrich_json_ld_item(item, iri, resource_type, Some(&context));
            json_response(status, "application/ld+json; charset=utf-8", &enriched)
        }
    }
}

/// Pagination metadata for Hydra collection responses.
#[derive(Debug, Clone, Copy)]
pub struct PageMeta {
    pub page: u64,
    pub items_per_page: u64,
    pub total_items: u64,
}

/// Renders a collection of resources with `Accept` content negotiation (`application/ld+json` Hydra vs `application/json` bare array).
pub fn collection_response<T, F>(
    format: ResponseFormat,
    resource_type: &str,
    collection_iri: &str,
    items: Vec<T>,
    meta: PageMeta,
    item_iri_fn: F,
) -> Response
where
    T: Serialize,
    F: Fn(&T) -> String,
{
    match format {
        ResponseFormat::Json => {
            json_response(StatusCode::OK, "application/json; charset=utf-8", &items)
        }
        _ => {
            let members: Vec<Value> = items
                .iter()
                .map(|item| {
                    let iri = item_iri_fn(item);
                    enrich_json_ld_item(item, &iri, resource_type, None)
                })
                .collect();
            let view = build_hydra_view(
                collection_iri,
                meta.page,
                meta.items_per_page,
                meta.total_items,
            );
            let hydra = HydraCollection::new(
                format!("/api/contexts/{resource_type}"),
                collection_iri,
                meta.total_items,
                members,
                view,
            );
            json_response(StatusCode::OK, "application/ld+json; charset=utf-8", &hydra)
        }
    }
}

/// Helper for cross-user subresource `GetCollection` queries:
/// returns `200 OK` with `totalItems: 0, member: []` (or `[]` for `application/json`) rather than `404`.
pub fn empty_collection_response(
    format: ResponseFormat,
    resource_type: &str,
    collection_iri: &str,
) -> Response {
    collection_response::<Value, _>(
        format,
        resource_type,
        collection_iri,
        Vec::new(),
        PageMeta {
            page: 1,
            items_per_page: DEFAULT_ITEMS_PER_PAGE,
            total_items: 0,
        },
        |_| String::new(),
    )
}

pub fn json_response<T: Serialize>(
    status: StatusCode,
    content_type: &'static str,
    payload: &T,
) -> Response {
    match serde_json::to_vec(payload) {
        Ok(bytes) => {
            let mut resp = Response::new(axum::body::Body::from(bytes));
            *resp.status_mut() = status;
            resp.headers_mut()
                .insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
            resp
        }
        Err(err) => ApiError::internal(format!("Serialization error: {err}")).into_response(),
    }
}

/// Custom JSON extractor accepting `application/merge-patch+json`, `application/ld+json`, and `application/json`.
/// Required for API Platform 5 `PATCH` requests (and usable for `PUT`/`POST`).
#[derive(Debug, Clone)]
pub struct MergePatchJson<T>(pub T);

impl<S, T> FromRequest<S> for MergePatchJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        if let Some(ct) = req.headers().get(CONTENT_TYPE) {
            let ct_str = ct.to_str().unwrap_or("").to_ascii_lowercase();
            let allowed = ct_str.starts_with("application/merge-patch+json")
                || ct_str.starts_with("application/json")
                || ct_str.starts_with("application/ld+json");
            if !allowed {
                return Err(ApiError::bad_request(format!(
                    "Unsupported Content-Type: {ct_str}"
                )));
            }
        }

        let bytes = Bytes::from_request(req, state)
            .await
            .map_err(|err| ApiError::bad_request(format!("Failed to read request body: {err}")))?;

        let parsed: T = serde_json::from_slice(&bytes)
            .map_err(|err| ApiError::bad_request(format!("Invalid JSON payload: {err}")))?;

        Ok(Self(parsed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    #[serde(rename_all = "camelCase")]
    struct SampleItem {
        id: String,
        optional_field: Option<String>,
    }

    #[test]
    fn negotiates_accept_headers() {
        assert_eq!(
            ResponseFormat::from_accept(Some("application/ld+json")),
            ResponseFormat::JsonLd
        );
        assert_eq!(
            ResponseFormat::from_accept(Some("application/json")),
            ResponseFormat::Json
        );
        assert_eq!(
            ResponseFormat::from_accept(Some("application/vnd.openapi+json")),
            ResponseFormat::OpenApi
        );
        assert_eq!(
            ResponseFormat::from_accept(Some("text/html,application/xhtml+xml")),
            ResponseFormat::Html
        );
        assert_eq!(ResponseFormat::from_accept(None), ResponseFormat::JsonLd);
        assert_eq!(
            ResponseFormat::from_accept(Some("*/*")),
            ResponseFormat::JsonLd
        );
    }

    #[tokio::test]
    async fn serializes_hydra_and_plain_json_with_nulls_preserved() {
        let item = SampleItem {
            id: "123".to_string(),
            optional_field: None,
        };

        // JSON-LD collection
        let ld_resp = collection_response(
            ResponseFormat::JsonLd,
            "Sample",
            "/api/samples",
            vec![SampleItem {
                id: "123".to_string(),
                optional_field: None,
            }],
            PageMeta {
                page: 1,
                items_per_page: 30,
                total_items: 45,
            },
            |s| format!("/api/samples/{}", s.id),
        );
        assert_eq!(ld_resp.status(), StatusCode::OK);
        assert_eq!(
            ld_resp.headers().get(CONTENT_TYPE).unwrap(),
            "application/ld+json; charset=utf-8"
        );
        let ld_bytes = to_bytes(ld_resp.into_body(), usize::MAX)
            .await
            .expect("body bytes");
        let ld_val: Value = serde_json::from_slice(&ld_bytes).expect("parse json-ld");
        assert_eq!(ld_val["@context"], "/api/contexts/Sample");
        assert_eq!(ld_val["totalItems"], 45);
        assert_eq!(ld_val["member"][0]["@id"], "/api/samples/123");
        assert!(ld_val["member"][0]
            .as_object()
            .unwrap()
            .contains_key("optionalField"));
        assert!(ld_val["member"][0]["optionalField"].is_null());
        assert_eq!(ld_val["view"]["first"], "/api/samples?page=1");
        assert_eq!(ld_val["view"]["last"], "/api/samples?page=2");
        assert_eq!(ld_val["view"]["next"], "/api/samples?page=2");

        // Plain JSON item
        let json_resp = item_response(
            ResponseFormat::Json,
            StatusCode::OK,
            "Sample",
            "/api/samples/123",
            &item,
        );
        let json_bytes = to_bytes(json_resp.into_body(), usize::MAX)
            .await
            .expect("body bytes");
        let json_val: Value = serde_json::from_slice(&json_bytes).expect("parse json");
        assert_eq!(json_val["id"], "123");
        assert!(json_val.get("@id").is_none());
        assert!(json_val.as_object().unwrap().contains_key("optionalField"));
        assert!(json_val["optionalField"].is_null());
    }

    #[tokio::test]
    async fn empty_collection_helper_returns_200_zero_items() {
        let resp =
            empty_collection_response(ResponseFormat::JsonLd, "Item", "/api/collections/x/items");
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), usize::MAX)
            .await
            .expect("body bytes");
        let val: Value = serde_json::from_slice(&bytes).expect("parse json-ld");
        assert_eq!(val["totalItems"], 0);
        assert_eq!(val["member"].as_array().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn merge_patch_json_accepts_merge_patch_and_json() {
        let req_patch = Request::builder()
            .method("PATCH")
            .header(CONTENT_TYPE, "application/merge-patch+json")
            .body(axum::body::Body::from(
                r#"{"id":"abc","optionalField":null}"#,
            ))
            .unwrap();
        let extracted: MergePatchJson<SampleItem> = MergePatchJson::from_request(req_patch, &())
            .await
            .expect("extract merge-patch+json");
        assert_eq!(extracted.0.id, "abc");

        let req_json = Request::builder()
            .method("PATCH")
            .header(CONTENT_TYPE, "application/json")
            .body(axum::body::Body::from(
                r#"{"id":"def","optionalField":"hi"}"#,
            ))
            .unwrap();
        let extracted2: MergePatchJson<SampleItem> = MergePatchJson::from_request(req_json, &())
            .await
            .expect("extract application/json");
        assert_eq!(extracted2.0.id, "def");
    }
}
