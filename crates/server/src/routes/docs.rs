use axum::extract::Path;
use axum::response::{Html, IntoResponse, Response};
use http::StatusCode;
use serde_json::json;

use crate::api::content_negotiation::{json_response, ResponseFormat};

/// `GET /api`
pub async fn api_entrypoint(format: ResponseFormat) -> Response {
    match format {
        ResponseFormat::OpenApi => api_docs_openapi().await,
        ResponseFormat::Json => api_entrypoint_json().await,
        ResponseFormat::Html => api_docs_html().await.into_response(),
        ResponseFormat::JsonLd => api_entrypoint_jsonld().await,
    }
}

/// `GET /api/index.json`
pub async fn api_entrypoint_json() -> Response {
    let payload = json!({
        "album": "/api/albums",
        "choiceList": "/api/choice_lists",
        "collection": "/api/collections",
        "datum": "/api/data",
        "field": "/api/fields",
        "inventory": "/api/inventories",
        "item": "/api/items",
        "loan": "/api/loans",
        "log": "/api/logs",
        "photo": "/api/photos",
        "tag": "/api/tags",
        "tagCategory": "/api/tag_categories",
        "template": "/api/templates",
        "user": "/api/users",
        "wish": "/api/wishes",
        "wishlist": "/api/wishlists"
    });
    json_response(StatusCode::OK, "application/json; charset=utf-8", &payload)
}

/// `GET /api/index.jsonld`
pub async fn api_entrypoint_jsonld() -> Response {
    let payload = json!({
        "@context": "/api/contexts/Entrypoint",
        "@id": "/api",
        "@type": "Entrypoint",
        "album": "/api/albums",
        "choiceList": "/api/choice_lists",
        "collection": "/api/collections",
        "datum": "/api/data",
        "field": "/api/fields",
        "inventory": "/api/inventories",
        "item": "/api/items",
        "loan": "/api/loans",
        "log": "/api/logs",
        "photo": "/api/photos",
        "tag": "/api/tags",
        "tagCategory": "/api/tag_categories",
        "template": "/api/templates",
        "user": "/api/users",
        "wish": "/api/wishes",
        "wishlist": "/api/wishlists"
    });
    json_response(
        StatusCode::OK,
        "application/ld+json; charset=utf-8",
        &payload,
    )
}

/// `GET /api/docs`
pub async fn api_docs(format: ResponseFormat) -> Response {
    match format {
        ResponseFormat::OpenApi | ResponseFormat::Json => api_docs_openapi().await,
        ResponseFormat::Html => api_docs_html().await.into_response(),
        ResponseFormat::JsonLd => api_docs_hydra().await,
    }
}

/// `GET /api/docs.json` (or `Accept: application/vnd.openapi+json`)
pub async fn api_docs_openapi() -> Response {
    let spec = json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Koillection",
            "version": "1.9.1"
        },
        "paths": {
            "/api/authentication_token": {
                "post": {
                    "summary": "Creates a user JWT token",
                    "responses": {
                        "200": { "description": "User JWT token created" },
                        "401": { "description": "Invalid credentials" },
                        "429": { "description": "Too many failed attempts" }
                    }
                }
            },
            "/api/users": {
                "get": {
                    "summary": "Retrieves the collection of User resources.",
                    "responses": {
                        "200": { "description": "User collection" }
                    }
                }
            },
            "/api/users/{id}": {
                "get": {
                    "summary": "Retrieves a User resource.",
                    "responses": {
                        "200": { "description": "User resource" },
                        "404": { "description": "Resource not found" }
                    }
                }
            }
        }
    });
    json_response(
        StatusCode::OK,
        "application/vnd.openapi+json; charset=utf-8",
        &spec,
    )
}

/// `GET /api/docs.jsonld`
pub async fn api_docs_hydra() -> Response {
    let doc = json!({
        "@context": {
            "@vocab": "http://localhost/api/docs.jsonld#",
            "hydra": "http://www.w3.org/ns/hydra/core#",
            "rdf": "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
            "rdfs": "http://www.w3.org/2000/01/rdf-schema#"
        },
        "@id": "/api/docs.jsonld",
        "@type": "hydra:ApiDocumentation",
        "hydra:title": "Koillection",
        "hydra:entrypoint": "/api"
    });
    json_response(StatusCode::OK, "application/ld+json; charset=utf-8", &doc)
}

/// `GET /api/index.html`
pub async fn api_docs_html() -> impl IntoResponse {
    (
        StatusCode::OK,
        Html(
            "<!doctype html><html><head><meta charset=\"utf-8\"><title>Koillection API</title></head>\
             <body><h1>Koillection API</h1><p>OpenAPI spec available at <a href=\"/api/docs.json\">/api/docs.json</a>.</p></body></html>",
        ),
    )
}

/// `GET /api/contexts/{name}`
pub async fn api_context(Path(name): Path<String>) -> Response {
    let payload = json!({
        "@context": {
            "@vocab": "/api/docs.jsonld#",
            "hydra": "http://www.w3.org/ns/hydra/core#",
            "resource": name
        }
    });
    json_response(
        StatusCode::OK,
        "application/ld+json; charset=utf-8",
        &payload,
    )
}
