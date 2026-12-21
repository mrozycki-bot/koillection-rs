use gloo_net::http::Request;
use gloo_storage::{LocalStorage, Storage};
use koillection_shared::{
    ApiErrorBody, AuthSessionResponse, AuthStatusResponse, FirstConnectionRequest, LoginRequest,
};

const TOKEN_STORAGE_KEY: &str = "koillection_jwt_token";

pub fn get_stored_token() -> Option<String> {
    LocalStorage::get::<String>(TOKEN_STORAGE_KEY)
        .ok()
        .filter(|t| !t.is_empty())
}

pub fn set_stored_token(token: &str) {
    let _ = LocalStorage::set(TOKEN_STORAGE_KEY, token);
}

pub fn clear_stored_token() {
    LocalStorage::delete(TOKEN_STORAGE_KEY);
}

pub async fn fetch_auth_status() -> Result<AuthStatusResponse, String> {
    let mut builder = Request::get("/api/auth/status").header("Accept", "application/json");
    if let Some(token) = get_stored_token() {
        builder = builder.header("Authorization", &format!("Bearer {token}"));
    }

    let resp = builder
        .send()
        .await
        .map_err(|err| format!("Network error: {err}"))?;

    if !resp.ok() {
        return Err(extract_error_message(resp).await);
    }

    resp.json::<AuthStatusResponse>()
        .await
        .map_err(|err| format!("Failed to decode auth status: {err}"))
}

pub async fn submit_first_connection(
    req: &FirstConnectionRequest,
) -> Result<AuthSessionResponse, String> {
    let resp = Request::post("/api/auth/first-connection")
        .header("Accept", "application/json")
        .json(req)
        .map_err(|err| format!("Serialization error: {err}"))?
        .send()
        .await
        .map_err(|err| format!("Network error: {err}"))?;

    if !resp.ok() {
        return Err(extract_error_message(resp).await);
    }

    let session = resp
        .json::<AuthSessionResponse>()
        .await
        .map_err(|err| format!("Failed to decode response: {err}"))?;
    set_stored_token(&session.token);
    Ok(session)
}

pub async fn submit_login(req: &LoginRequest) -> Result<AuthSessionResponse, String> {
    let resp = Request::post("/api/auth/login")
        .header("Accept", "application/json")
        .json(req)
        .map_err(|err| format!("Serialization error: {err}"))?
        .send()
        .await
        .map_err(|err| format!("Network error: {err}"))?;

    if !resp.ok() {
        return Err(extract_error_message(resp).await);
    }

    let session = resp
        .json::<AuthSessionResponse>()
        .await
        .map_err(|err| format!("Failed to decode response: {err}"))?;
    set_stored_token(&session.token);
    Ok(session)
}

async fn extract_error_message(resp: gloo_net::http::Response) -> String {
    let status = resp.status();
    if let Ok(err_body) = resp.json::<ApiErrorBody>().await {
        if !err_body.detail.is_empty() {
            return err_body.detail;
        }
        if !err_body.description.is_empty() {
            return err_body.description;
        }
    }
    format!("Request failed with status {status}")
}
