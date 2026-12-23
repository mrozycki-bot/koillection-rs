use std::collections::HashSet;
use std::str::FromStr;

use axum::extract::{FromRequest, Multipart, Path, Query, Request, State};
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use http::{HeaderValue, StatusCode};
use koillection_shared::{
    ConstraintViolation, ScrapeRequest, ScraperContentType, ScraperCreateRequest, ScraperDto,
    ScraperExportDto, ScraperHeaderDto, ScraperPathInput, ScraperType, ScraperUpdateRequest,
};
use serde::Deserialize;
use sqlx::types::Json as SqlxJson;
use uuid::Uuid;

use crate::api::error::ApiError;
use crate::auth::extractor::AuthUser;
use crate::models::scraper::{ScraperPathRow, ScraperRow};
use crate::models::user::UserRow;
use crate::services::scraper_engine::{
    execute_scrape, LiveScrapeTransport, ScrapeExecutionOptions, ScrapeSource, ScraperDefinition,
    ScraperPathSpec,
};
use crate::state::AppState;

/// Enforces BOTH instance configuration (`enable-scraping = '1'`) AND user flag (`scraping_feature_enabled = true`).
async fn require_scraping_enabled(state: &AppState, user: &UserRow) -> Result<(), ApiError> {
    if !user.scraping_feature_enabled {
        return Err(ApiError::forbidden(
            "Scraping feature is disabled for this user.",
        ));
    }

    let instance_flag: Option<String> =
        sqlx::query_scalar("SELECT value FROM koi_configuration WHERE label = 'enable-scraping'")
            .fetch_optional(&state.pool)
            .await
            .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
            .flatten();

    if instance_flag.as_deref() != Some("1") {
        return Err(ApiError::forbidden(
            "Scraping feature is disabled by instance configuration.",
        ));
    }

    Ok(())
}

fn violation(property_path: &str, message: &str) -> ConstraintViolation {
    ConstraintViolation {
        property_path: property_path.to_string(),
        message: message.to_string(),
        code: None,
    }
}

fn validate_scraper_payload(
    name: &str,
    scraper_type_str: &str,
    content_type_str: &str,
    data_paths: &[ScraperPathInput],
) -> Result<(ScraperType, ScraperContentType), ApiError> {
    let mut violations = Vec::new();

    if name.trim().is_empty() {
        violations.push(violation("name", "This value should not be blank."));
    }

    let parsed_type = match ScraperType::from_str(scraper_type_str) {
        Ok(t) => Some(t),
        Err(_) => {
            violations.push(violation(
                "type",
                "The value you selected is not a valid choice.",
            ));
            None
        }
    };

    let parsed_ct = match ScraperContentType::from_str(content_type_str) {
        Ok(ct) => Some(ct),
        Err(_) => {
            violations.push(violation(
                "contentType",
                "The value you selected is not a valid choice.",
            ));
            None
        }
    };

    let mut seen_labels = HashSet::new();
    for (idx, p) in data_paths.iter().enumerate() {
        let label_trimmed = p.name.trim();
        if label_trimmed.is_empty() {
            violations.push(violation(
                &format!("dataPaths[{idx}].name"),
                "This value should not be blank.",
            ));
        } else if !seen_labels.insert(label_trimmed.to_lowercase()) {
            violations.push(violation(
                &format!("dataPaths[{idx}].name"),
                "Duplicate datum label in scraper.",
            ));
        }

        if p.path.trim().is_empty() {
            violations.push(violation(
                &format!("dataPaths[{idx}].path"),
                "This value should not be blank.",
            ));
        }

        if let Some(st) = parsed_type {
            let allowed = st.allowed_datum_types();
            if !allowed.contains(&p.path_type.as_str()) {
                violations.push(violation(
                    &format!("dataPaths[{idx}].type"),
                    "This datum type is not available for scraping.",
                ));
            }
        }
    }

    if !violations.is_empty() {
        return Err(ApiError::unprocessable("Validation failed.", violations));
    }

    Ok((
        parsed_type.unwrap_or(ScraperType::Item),
        parsed_ct.unwrap_or(ScraperContentType::Html),
    ))
}

fn clean_opt_str(val: Option<String>) -> Option<String> {
    val.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn clean_headers(headers: Vec<ScraperHeaderDto>) -> Vec<ScraperHeaderDto> {
    headers
        .into_iter()
        .filter(|h| !h.header.trim().is_empty())
        .map(|h| ScraperHeaderDto {
            header: h.header.trim().to_string(),
            value: h.value.trim().to_string(),
        })
        .collect()
}

async fn load_scraper_paths(
    state: &AppState,
    scraper_id: &str,
) -> Result<Vec<ScraperPathRow>, ApiError> {
    sqlx::query_as::<_, ScraperPathRow>(
        "SELECT id, scraper_id, owner_id, name, type, path, position
         FROM koi_path
         WHERE scraper_id = $1
         ORDER BY position ASC, id ASC",
    )
    .bind(scraper_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))
}

async fn load_owned_scraper(
    state: &AppState,
    scraper_id: &str,
    owner_id: &str,
) -> Result<ScraperRow, ApiError> {
    sqlx::query_as::<_, ScraperRow>(
        "SELECT id, owner_id, name, type, url_pattern, content_type,
                name_path, image_path, price_path, headers, created_at, updated_at
         FROM koi_scraper
         WHERE id = $1 AND owner_id = $2",
    )
    .bind(scraper_id)
    .bind(owner_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    .ok_or_else(|| ApiError::not_found("Scraper not found"))
}

#[derive(Debug, Deserialize)]
pub struct ListScrapersQuery {
    #[serde(rename = "type")]
    pub scraper_type: Option<String>,
}

/// `GET /api/scrapers`
pub async fn list_scrapers(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<ListScrapersQuery>,
) -> Result<impl IntoResponse, ApiError> {
    require_scraping_enabled(&state, &auth.user).await?;
    let owner_id = auth.user.id.trim().to_string();

    let scrapers: Vec<ScraperRow> = if let Some(ref st) = query.scraper_type {
        let parsed = ScraperType::from_str(st)
            .map_err(|_| ApiError::bad_request("Invalid scraper type filter."))?;
        sqlx::query_as(
            "SELECT id, owner_id, name, type, url_pattern, content_type,
                    name_path, image_path, price_path, headers, created_at, updated_at
             FROM koi_scraper
             WHERE owner_id = $1 AND type = $2
             ORDER BY name ASC, id ASC",
        )
        .bind(&owner_id)
        .bind(parsed.as_str())
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    } else {
        sqlx::query_as(
            "SELECT id, owner_id, name, type, url_pattern, content_type,
                    name_path, image_path, price_path, headers, created_at, updated_at
             FROM koi_scraper
             WHERE owner_id = $1
             ORDER BY name ASC, id ASC",
        )
        .bind(&owner_id)
        .fetch_all(&state.pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?
    };

    let mut out = Vec::with_capacity(scrapers.len());
    for row in scrapers {
        let sid = row.id.trim().to_string();
        let paths = load_scraper_paths(&state, &sid).await?;
        out.push(row.to_dto(paths));
    }

    Ok(Json(out))
}

/// `GET /api/scrapers/{id}`
pub async fn get_scraper(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    require_scraping_enabled(&state, &auth.user).await?;
    let owner_id = auth.user.id.trim().to_string();
    let row = load_owned_scraper(&state, &id, &owner_id).await?;
    let paths = load_scraper_paths(&state, &id).await?;
    Ok(Json(row.to_dto(paths)))
}

/// `POST /api/scrapers`
pub async fn create_scraper(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ScraperCreateRequest>,
) -> Result<impl IntoResponse, ApiError> {
    require_scraping_enabled(&state, &auth.user).await?;
    let owner_id = auth.user.id.trim().to_string();
    let dto = persist_new_scraper(&state, &owner_id, req).await?;
    Ok((StatusCode::CREATED, Json(dto)))
}

async fn persist_new_scraper(
    state: &AppState,
    owner_id: &str,
    req: ScraperCreateRequest,
) -> Result<ScraperDto, ApiError> {
    let (scraper_type, content_type) = validate_scraper_payload(
        &req.name,
        &req.scraper_type,
        &req.content_type,
        &req.data_paths,
    )?;

    let scraper_id = Uuid::now_v7().to_string();
    let now = Utc::now().naive_utc();
    let name = req.name.trim().to_string();
    let url_pattern = clean_opt_str(req.url_pattern);
    let name_path = clean_opt_str(req.name_path);
    let image_path = clean_opt_str(req.image_path);
    let price_path = if scraper_type == ScraperType::Wish {
        clean_opt_str(req.price_path)
    } else {
        None
    };
    let headers = clean_headers(req.headers);

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query(
        "INSERT INTO koi_scraper (
            id, owner_id, name, type, url_pattern, content_type,
            name_path, image_path, price_path, headers, created_at, updated_at
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, NULL)",
    )
    .bind(&scraper_id)
    .bind(owner_id)
    .bind(&name)
    .bind(scraper_type.as_str())
    .bind(&url_pattern)
    .bind(content_type.as_str())
    .bind(&name_path)
    .bind(&image_path)
    .bind(&price_path)
    .bind(SqlxJson(&headers))
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    for (idx, path) in req.data_paths.iter().enumerate() {
        let path_id = Uuid::now_v7().to_string();
        let pos = path.position.unwrap_or(idx as i32);
        sqlx::query(
            "INSERT INTO koi_path (id, scraper_id, owner_id, name, type, path, position)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(&path_id)
        .bind(&scraper_id)
        .bind(owner_id)
        .bind(path.name.trim())
        .bind(path.path_type.trim())
        .bind(path.path.trim())
        .bind(pos)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    }

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let row = load_owned_scraper(state, &scraper_id, owner_id).await?;
    let paths = load_scraper_paths(state, &scraper_id).await?;
    Ok(row.to_dto(paths))
}

/// `PUT /api/scrapers/{id}`
pub async fn update_scraper(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<ScraperUpdateRequest>,
) -> Result<impl IntoResponse, ApiError> {
    require_scraping_enabled(&state, &auth.user).await?;
    let owner_id = auth.user.id.trim().to_string();
    let existing = load_owned_scraper(&state, &id, &owner_id).await?;
    let existing_paths = load_scraper_paths(&state, &id).await?;

    let next_name = req.name.unwrap_or_else(|| existing.name.clone());
    let next_type = req
        .scraper_type
        .unwrap_or_else(|| existing.scraper_type.clone());
    let next_ct = req
        .content_type
        .unwrap_or_else(|| existing.content_type.clone());
    let next_url_pattern = if req.url_pattern.is_some() {
        clean_opt_str(req.url_pattern)
    } else {
        existing.url_pattern.clone()
    };
    let next_name_path = if req.name_path.is_some() {
        clean_opt_str(req.name_path)
    } else {
        existing.name_path.clone()
    };
    let next_image_path = if req.image_path.is_some() {
        clean_opt_str(req.image_path)
    } else {
        existing.image_path.clone()
    };
    let next_price_path = if req.price_path.is_some() {
        clean_opt_str(req.price_path)
    } else {
        existing.price_path.clone()
    };
    let next_headers = req
        .headers
        .map(clean_headers)
        .unwrap_or_else(|| existing.headers_vec());

    let effective_paths: Vec<ScraperPathInput> = match req.data_paths {
        Some(paths) => paths,
        None => existing_paths
            .iter()
            .map(|p| ScraperPathInput {
                name: p.name.clone(),
                path_type: p.path_type.clone(),
                path: p.path.clone(),
                position: Some(p.position),
            })
            .collect(),
    };

    let (scraper_type, content_type) =
        validate_scraper_payload(&next_name, &next_type, &next_ct, &effective_paths)?;

    let final_price_path = if scraper_type == ScraperType::Wish {
        next_price_path
    } else {
        None
    };

    let now = Utc::now().naive_utc();
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query(
        "UPDATE koi_scraper
         SET name = $1, type = $2, url_pattern = $3, content_type = $4,
             name_path = $5, image_path = $6, price_path = $7, headers = $8, updated_at = $9
         WHERE id = $10 AND owner_id = $11",
    )
    .bind(next_name.trim())
    .bind(scraper_type.as_str())
    .bind(&next_url_pattern)
    .bind(content_type.as_str())
    .bind(&next_name_path)
    .bind(&next_image_path)
    .bind(&final_price_path)
    .bind(SqlxJson(&next_headers))
    .bind(now)
    .bind(&id)
    .bind(&owner_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query("DELETE FROM koi_path WHERE scraper_id = $1")
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    for (idx, path) in effective_paths.iter().enumerate() {
        let path_id = Uuid::now_v7().to_string();
        let pos = path.position.unwrap_or(idx as i32);
        sqlx::query(
            "INSERT INTO koi_path (id, scraper_id, owner_id, name, type, path, position)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(&path_id)
        .bind(&id)
        .bind(&owner_id)
        .bind(path.name.trim())
        .bind(path.path_type.trim())
        .bind(path.path.trim())
        .bind(pos)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    }

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    let row = load_owned_scraper(&state, &id, &owner_id).await?;
    let paths = load_scraper_paths(&state, &id).await?;
    Ok(Json(row.to_dto(paths)))
}

/// `DELETE /api/scrapers/{id}`
pub async fn delete_scraper(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    require_scraping_enabled(&state, &auth.user).await?;
    let owner_id = auth.user.id.trim().to_string();
    let _ = load_owned_scraper(&state, &id, &owner_id).await?;

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query("DELETE FROM koi_path WHERE scraper_id = $1")
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    sqlx::query("DELETE FROM koi_scraper WHERE id = $1 AND owner_id = $2")
        .bind(&id)
        .bind(&owner_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    tx.commit()
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/scrapers/{id}/export`
pub async fn export_scraper(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    require_scraping_enabled(&state, &auth.user).await?;
    let owner_id = auth.user.id.trim().to_string();
    let row = load_owned_scraper(&state, &id, &owner_id).await?;
    let paths = load_scraper_paths(&state, &id).await?;

    let export = ScraperExportDto {
        name: row.name.clone(),
        scraper_type: Some(row.scraper_type.clone()),
        name_path: row.name_path.clone(),
        image_path: row.image_path.clone(),
        price_path: row.price_path.clone(),
        url_pattern: row.url_pattern.clone(),
        content_type: row.content_type.clone(),
        headers: row.headers_vec(),
        data_paths: paths
            .into_iter()
            .map(|p| ScraperPathInput {
                name: p.name,
                path_type: p.path_type,
                path: p.path,
                position: Some(p.position),
            })
            .collect(),
    };

    let json_bytes = serde_json::to_vec_pretty(&export)
        .map_err(|err| ApiError::internal(format!("JSON serialization error: {err}")))?;

    let slug: String = row
        .name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let filename = format!(
        "{}-scraper-{}.json",
        row.scraper_type,
        if slug.is_empty() { "export" } else { &slug }
    );

    let mut headers = http::HeaderMap::new();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    if let Ok(disp) = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\"")) {
        headers.insert(CONTENT_DISPOSITION, disp);
    }

    Ok((headers, json_bytes))
}

#[derive(Debug, Deserialize)]
pub struct ImportScraperQuery {
    #[serde(rename = "type")]
    pub scraper_type: Option<String>,
}

/// `POST /api/scrapers/import`
/// Accepts either raw JSON (`ScraperExportDto`) or a multipart upload (`file` + optional `type`).
pub async fn import_scraper(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<ImportScraperQuery>,
    req: Request,
) -> Result<impl IntoResponse, ApiError> {
    require_scraping_enabled(&state, &auth.user).await?;
    let owner_id = auth.user.id.trim().to_string();

    let is_multipart = req
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().starts_with("multipart/form-data"));

    let (export_dto, form_type): (ScraperExportDto, Option<String>) = if is_multipart {
        let mut multipart = Multipart::from_request(req, &state)
            .await
            .map_err(|err| ApiError::bad_request(format!("Invalid multipart request: {err}")))?;
        let mut json_bytes: Option<Vec<u8>> = None;
        let mut field_type: Option<String> = None;

        while let Some(field) = multipart
            .next_field()
            .await
            .map_err(|err| ApiError::bad_request(format!("Invalid multipart field: {err}")))?
        {
            let name = field.name().unwrap_or_default().to_string();
            if name == "type" {
                if let Ok(txt) = field.text().await {
                    let trimmed = txt.trim().to_string();
                    if !trimmed.is_empty() {
                        field_type = Some(trimmed);
                    }
                }
            } else if name == "file" {
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|err| ApiError::bad_request(format!("Failed to read file: {err}")))?;
                if !bytes.is_empty() {
                    json_bytes = Some(bytes.to_vec());
                }
            }
        }

        let Some(bytes) = json_bytes else {
            return Err(ApiError::bad_request("A JSON scraper file is required."));
        };
        let parsed: ScraperExportDto = serde_json::from_slice(&bytes)
            .map_err(|err| ApiError::bad_request(format!("Invalid scraper JSON: {err}")))?;
        (parsed, field_type)
    } else {
        let Json(parsed) = Json::<ScraperExportDto>::from_request(req, &state)
            .await
            .map_err(|err| ApiError::bad_request(format!("Invalid scraper JSON: {err}")))?;
        (parsed, None)
    };

    let resolved_type = query
        .scraper_type
        .or(form_type)
        .or(export_dto.scraper_type)
        .unwrap_or_else(|| "item".to_string());

    let create_req = ScraperCreateRequest {
        name: export_dto.name,
        scraper_type: resolved_type,
        url_pattern: export_dto.url_pattern,
        content_type: export_dto.content_type,
        name_path: export_dto.name_path,
        image_path: export_dto.image_path,
        price_path: export_dto.price_path,
        headers: export_dto.headers,
        data_paths: export_dto.data_paths,
    };

    let dto = persist_new_scraper(&state, &owner_id, create_req).await?;
    Ok((StatusCode::CREATED, Json(dto)))
}

/// `POST /api/scrapers/{id}/scrape`
/// Accepts either `application/json` (`ScrapeRequest`) or `multipart/form-data` (with `file` or `url`).
pub async fn execute_scraper(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    req: Request,
) -> Result<impl IntoResponse, ApiError> {
    require_scraping_enabled(&state, &auth.user).await?;
    let owner_id = auth.user.id.trim().to_string();
    let row = load_owned_scraper(&state, &id, &owner_id).await?;
    let paths = load_scraper_paths(&state, &id).await?;

    let is_multipart = req
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().starts_with("multipart/form-data"));

    let opts = if is_multipart {
        parse_multipart_scrape_options(req, &state).await?
    } else {
        let Json(payload) = Json::<ScrapeRequest>::from_request(req, &state)
            .await
            .map_err(|err| ApiError::bad_request(format!("Invalid scrape request: {err}")))?;
        let url = payload
            .url
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty())
            .ok_or_else(|| ApiError::bad_request("A URL or uploaded file is required."))?;
        ScrapeExecutionOptions {
            source: ScrapeSource::Url(url),
            scrap_name: payload.scrap_name.unwrap_or(true),
            scrap_image: payload.scrap_image.unwrap_or(true),
            scrap_price: payload.scrap_price.unwrap_or(true),
            data_path_ids: payload
                .data_path_ids
                .map(|ids| ids.into_iter().collect::<HashSet<_>>()),
            download_image: payload.download_image.unwrap_or(false),
        }
    };

    let def = ScraperDefinition {
        scraper_type: row.scraper_type.clone(),
        content_type: row.content_type.clone(),
        name_path: row.name_path.clone(),
        image_path: row.image_path.clone(),
        price_path: row.price_path.clone(),
        headers: row.headers_vec(),
        data_paths: paths
            .into_iter()
            .map(|p| ScraperPathSpec {
                id: p.id.trim().to_string(),
                name: p.name,
                path_type: p.path_type,
                path: p.path,
                position: p.position,
            })
            .collect(),
    };

    let transport = LiveScrapeTransport {
        allowed_local_servers: state.config.allowed_local_servers.clone(),
    };
    let result = execute_scrape(&def, &opts, &transport)
        .await
        .map_err(ApiError::bad_request)?;

    Ok(Json(result))
}

async fn parse_multipart_scrape_options(
    req: Request,
    state: &AppState,
) -> Result<ScrapeExecutionOptions, ApiError> {
    let mut multipart = Multipart::from_request(req, state)
        .await
        .map_err(|err| ApiError::bad_request(format!("Invalid multipart payload: {err}")))?;

    let mut file_bytes: Option<Vec<u8>> = None;
    let mut url_str: Option<String> = None;
    let mut scrap_name = true;
    let mut scrap_image = true;
    let mut scrap_price = true;
    let mut download_image = false;
    let mut data_path_ids: Option<HashSet<String>> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|err| ApiError::bad_request(format!("Invalid multipart field: {err}")))?
    {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "file" => {
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|err| ApiError::bad_request(format!("Failed to read file: {err}")))?;
                if !bytes.is_empty() {
                    file_bytes = Some(bytes.to_vec());
                }
            }
            "url" => {
                if let Ok(txt) = field.text().await {
                    let trimmed = txt.trim().to_string();
                    if !trimmed.is_empty() {
                        url_str = Some(trimmed);
                    }
                }
            }
            "scrapName" => {
                if let Ok(txt) = field.text().await {
                    scrap_name = parse_bool_str(&txt);
                }
            }
            "scrapImage" => {
                if let Ok(txt) = field.text().await {
                    scrap_image = parse_bool_str(&txt);
                }
            }
            "scrapPrice" => {
                if let Ok(txt) = field.text().await {
                    scrap_price = parse_bool_str(&txt);
                }
            }
            "downloadImage" => {
                if let Ok(txt) = field.text().await {
                    download_image = parse_bool_str(&txt);
                }
            }
            "dataPathIds" => {
                if let Ok(txt) = field.text().await {
                    let set = data_path_ids.get_or_insert_with(HashSet::new);
                    if let Ok(vec) = serde_json::from_str::<Vec<String>>(&txt) {
                        for id in vec {
                            set.insert(id);
                        }
                    } else {
                        for part in txt.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                            set.insert(part.to_string());
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let source = if let Some(bytes) = file_bytes {
        ScrapeSource::File(bytes)
    } else if let Some(url) = url_str {
        ScrapeSource::Url(url)
    } else {
        return Err(ApiError::bad_request(
            "Either a URL or an uploaded file is required.",
        ));
    };

    Ok(ScrapeExecutionOptions {
        source,
        scrap_name,
        scrap_image,
        scrap_price,
        data_path_ids,
        download_image,
    })
}

fn parse_bool_str(val: &str) -> bool {
    matches!(
        val.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}
