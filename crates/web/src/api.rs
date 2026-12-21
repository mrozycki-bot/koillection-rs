use gloo_net::http::Request;
use gloo_storage::{LocalStorage, Storage};
use koillection_shared::{
    ApiErrorBody, AuthSessionResponse, AuthStatusResponse, BatchTaggingRequest,
    BatchTaggingResponse, BreadcrumbItem, ChoiceListCreateRequest, ChoiceListDto,
    ChoiceListUpdateRequest, CollectionCreateRequest, CollectionDto, CollectionUpdateRequest,
    DatumCreateRequest, DatumDto, DatumUpdateRequest, DeleteUnusedTagsResponse,
    DisplayConfigurationPatch, DisplayConfigurationSpaDto, FieldCreateRequest, FieldDto,
    FieldUpdateRequest, FirstConnectionRequest, GuessItemNameResponse, ItemAutocompleteItem,
    ItemCreateRequest, ItemDto, ItemUpdateRequest, LoginRequest, RootDisplayConfigurationsResponse,
    SignatureDto, SuggestedFieldDto, TagAutocompleteItem, TagCategoryCreateRequest, TagCategoryDto,
    TagCategoryUpdateRequest, TagCreateRequest, TagDto, TagUpdateRequest, TemplateCreateRequest,
    TemplateDto, TemplateUpdateRequest,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use web_sys::{File, FormData};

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

fn auth_header() -> Option<String> {
    get_stored_token().map(|t| format!("Bearer {t}"))
}

async fn get_json<T: DeserializeOwned>(url: &str) -> Result<T, String> {
    let mut builder = Request::get(url).header("Accept", "application/json");
    if let Some(auth) = auth_header() {
        builder = builder.header("Authorization", &auth);
    }
    let resp = builder
        .send()
        .await
        .map_err(|err| format!("Network error: {err}"))?;
    if !resp.ok() {
        return Err(extract_error_message(resp).await);
    }
    resp.json::<T>()
        .await
        .map_err(|err| format!("Failed to decode response: {err}"))
}

async fn post_json<B: Serialize, T: DeserializeOwned>(url: &str, body: &B) -> Result<T, String> {
    let mut builder = Request::post(url).header("Accept", "application/json");
    if let Some(auth) = auth_header() {
        builder = builder.header("Authorization", &auth);
    }
    let resp = builder
        .json(body)
        .map_err(|err| format!("Serialization error: {err}"))?
        .send()
        .await
        .map_err(|err| format!("Network error: {err}"))?;
    if !resp.ok() {
        return Err(extract_error_message(resp).await);
    }
    resp.json::<T>()
        .await
        .map_err(|err| format!("Failed to decode response: {err}"))
}

async fn patch_json<B: Serialize, T: DeserializeOwned>(url: &str, body: &B) -> Result<T, String> {
    let mut builder = Request::patch(url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/merge-patch+json");
    if let Some(auth) = auth_header() {
        builder = builder.header("Authorization", &auth);
    }
    let serialized =
        serde_json::to_string(body).map_err(|err| format!("Serialization error: {err}"))?;
    let resp = builder
        .body(serialized)
        .map_err(|err| format!("Request build error: {err}"))?
        .send()
        .await
        .map_err(|err| format!("Network error: {err}"))?;
    if !resp.ok() {
        return Err(extract_error_message(resp).await);
    }
    resp.json::<T>()
        .await
        .map_err(|err| format!("Failed to decode response: {err}"))
}

async fn delete_req(url: &str) -> Result<(), String> {
    let mut builder = Request::delete(url).header("Accept", "application/json");
    if let Some(auth) = auth_header() {
        builder = builder.header("Authorization", &auth);
    }
    let resp = builder
        .send()
        .await
        .map_err(|err| format!("Network error: {err}"))?;
    if !resp.ok() {
        return Err(extract_error_message(resp).await);
    }
    Ok(())
}

async fn upload_file<T: DeserializeOwned>(
    url: &str,
    field_name: &str,
    file: &File,
) -> Result<T, String> {
    let form_data = FormData::new().map_err(|_| "Failed to create FormData".to_string())?;
    form_data
        .append_with_blob_and_filename(field_name, file, &file.name())
        .map_err(|_| "Failed to append file to FormData".to_string())?;

    let mut builder = Request::post(url).header("Accept", "application/json");
    if let Some(auth) = auth_header() {
        builder = builder.header("Authorization", &auth);
    }
    let resp = builder
        .body(form_data)
        .map_err(|err| format!("Request build error: {err}"))?
        .send()
        .await
        .map_err(|err| format!("Network error: {err}"))?;
    if !resp.ok() {
        return Err(extract_error_message(resp).await);
    }
    resp.json::<T>()
        .await
        .map_err(|err| format!("Failed to decode response: {err}"))
}

// --- Auth ---

pub async fn fetch_auth_status() -> Result<AuthStatusResponse, String> {
    get_json("/api/auth/status").await
}

pub async fn submit_first_connection(
    req: &FirstConnectionRequest,
) -> Result<AuthSessionResponse, String> {
    let session: AuthSessionResponse = post_json("/api/auth/first-connection", req).await?;
    set_stored_token(&session.token);
    Ok(session)
}

pub async fn submit_login(req: &LoginRequest) -> Result<AuthSessionResponse, String> {
    let session: AuthSessionResponse = post_json("/api/auth/login", req).await?;
    set_stored_token(&session.token);
    Ok(session)
}

// --- Display Configurations ---

pub async fn fetch_root_display_configs() -> Result<RootDisplayConfigurationsResponse, String> {
    get_json("/api/me/display-configurations").await
}

pub async fn update_display_config(
    id: &str,
    patch: &DisplayConfigurationPatch,
) -> Result<DisplayConfigurationSpaDto, String> {
    patch_json(&format!("/api/display-configurations/{id}"), patch).await
}

// --- Collections ---

pub async fn fetch_root_collections(
    sort: Option<&str>,
    direction: Option<&str>,
) -> Result<Vec<CollectionDto>, String> {
    let mut url = "/api/collections?parent=null&itemsPerPage=200".to_string();
    if let Some(s) = sort.filter(|s| !s.is_empty()) {
        url.push_str(&format!("&sort={s}"));
    }
    if let Some(d) = direction.filter(|d| !d.is_empty()) {
        url.push_str(&format!("&direction={d}"));
    }
    get_json(&url).await
}

pub async fn fetch_all_collections() -> Result<Vec<CollectionDto>, String> {
    get_json("/api/collections?itemsPerPage=500").await
}

pub async fn fetch_collection(id: &str) -> Result<CollectionDto, String> {
    get_json(&format!("/api/collections/{id}")).await
}

pub async fn fetch_collection_children(
    id: &str,
    sort: Option<&str>,
    direction: Option<&str>,
) -> Result<Vec<CollectionDto>, String> {
    let mut url = format!("/api/collections/{id}/children?itemsPerPage=200");
    if let Some(s) = sort.filter(|s| !s.is_empty()) {
        url.push_str(&format!("&sort={s}"));
    }
    if let Some(d) = direction.filter(|d| !d.is_empty()) {
        url.push_str(&format!("&direction={d}"));
    }
    get_json(&url).await
}

pub async fn fetch_collection_items(
    id: &str,
    sort: Option<&str>,
    direction: Option<&str>,
) -> Result<Vec<ItemDto>, String> {
    let mut url = format!("/api/collections/{id}/items?itemsPerPage=200");
    if let Some(s) = sort.filter(|s| !s.is_empty()) {
        url.push_str(&format!("&sort={s}"));
    }
    if let Some(d) = direction.filter(|d| !d.is_empty()) {
        url.push_str(&format!("&direction={d}"));
    }
    get_json(&url).await
}

pub async fn fetch_collection_breadcrumbs(id: &str) -> Result<Vec<BreadcrumbItem>, String> {
    get_json(&format!("/api/collections/{id}/breadcrumbs")).await
}

pub async fn fetch_guess_item_name(collection_id: &str) -> Result<GuessItemNameResponse, String> {
    get_json(&format!("/api/collections/{collection_id}/guess-item-name")).await
}

pub async fn create_collection(req: &CollectionCreateRequest) -> Result<CollectionDto, String> {
    post_json("/api/collections", req).await
}

pub async fn update_collection(
    id: &str,
    req: &CollectionUpdateRequest,
) -> Result<CollectionDto, String> {
    patch_json(&format!("/api/collections/{id}"), req).await
}

pub async fn delete_collection(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/collections/{id}")).await
}

pub async fn upload_collection_image(id: &str, file: &File) -> Result<CollectionDto, String> {
    upload_file(&format!("/api/collections/{id}/image"), "file", file).await
}

// --- Items ---

pub async fn fetch_item(id: &str) -> Result<ItemDto, String> {
    get_json(&format!("/api/items/{id}")).await
}

pub async fn create_item(req: &ItemCreateRequest) -> Result<ItemDto, String> {
    post_json("/api/items", req).await
}

pub async fn update_item(id: &str, req: &ItemUpdateRequest) -> Result<ItemDto, String> {
    patch_json(&format!("/api/items/{id}"), req).await
}

pub async fn delete_item(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/items/{id}")).await
}

pub async fn upload_item_image(id: &str, file: &File) -> Result<ItemDto, String> {
    upload_file(&format!("/api/items/{id}/image"), "file", file).await
}

// --- Data ---

pub async fn fetch_collection_data(collection_id: &str) -> Result<Vec<DatumDto>, String> {
    get_json(&format!(
        "/api/collections/{collection_id}/data?itemsPerPage=200"
    ))
    .await
}

pub async fn fetch_item_data(item_id: &str) -> Result<Vec<DatumDto>, String> {
    get_json(&format!("/api/items/{item_id}/data?itemsPerPage=200")).await
}

pub async fn create_datum(req: &DatumCreateRequest) -> Result<DatumDto, String> {
    post_json("/api/data", req).await
}

pub async fn update_datum(id: &str, req: &DatumUpdateRequest) -> Result<DatumDto, String> {
    patch_json(&format!("/api/data/{id}"), req).await
}

pub async fn delete_datum(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/data/{id}")).await
}

pub async fn upload_datum_image(id: &str, file: &File) -> Result<DatumDto, String> {
    upload_file(&format!("/api/data/{id}/image"), "fileImage", file).await
}

pub async fn upload_datum_file(id: &str, file: &File) -> Result<DatumDto, String> {
    upload_file(&format!("/api/data/{id}/file"), "fileFile", file).await
}

pub async fn upload_datum_video(id: &str, file: &File) -> Result<DatumDto, String> {
    upload_file(&format!("/api/data/{id}/video"), "fileVideo", file).await
}

pub async fn fetch_signatures() -> Result<Vec<SignatureDto>, String> {
    get_json("/api/signatures").await
}

pub async fn fetch_collection_common_fields(
    collection_id: &str,
) -> Result<Vec<SuggestedFieldDto>, String> {
    get_json(&format!("/api/collections/{collection_id}/common-fields")).await
}

pub async fn fetch_collection_fields(
    collection_id: &str,
) -> Result<Vec<SuggestedFieldDto>, String> {
    get_json(&format!(
        "/api/collections/{collection_id}/collection-fields"
    ))
    .await
}

// --- Templates & Fields ---

pub async fn fetch_templates() -> Result<Vec<TemplateDto>, String> {
    get_json("/api/templates?itemsPerPage=200").await
}

pub async fn fetch_template(id: &str) -> Result<TemplateDto, String> {
    get_json(&format!("/api/templates/{id}")).await
}

pub async fn create_template(req: &TemplateCreateRequest) -> Result<TemplateDto, String> {
    post_json("/api/templates", req).await
}

pub async fn update_template(id: &str, req: &TemplateUpdateRequest) -> Result<TemplateDto, String> {
    patch_json(&format!("/api/templates/{id}"), req).await
}

pub async fn delete_template(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/templates/{id}")).await
}

pub async fn fetch_template_fields(template_id: &str) -> Result<Vec<FieldDto>, String> {
    get_json(&format!(
        "/api/templates/{template_id}/fields?itemsPerPage=200"
    ))
    .await
}

pub async fn create_field(req: &FieldCreateRequest) -> Result<FieldDto, String> {
    post_json("/api/fields", req).await
}

pub async fn update_field(id: &str, req: &FieldUpdateRequest) -> Result<FieldDto, String> {
    patch_json(&format!("/api/fields/{id}"), req).await
}

pub async fn delete_field(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/fields/{id}")).await
}

// --- Choice Lists ---

pub async fn fetch_choice_lists() -> Result<Vec<ChoiceListDto>, String> {
    get_json("/api/choice_lists?itemsPerPage=200").await
}

pub async fn fetch_choice_list(id: &str) -> Result<ChoiceListDto, String> {
    get_json(&format!("/api/choice_lists/{id}")).await
}

pub async fn create_choice_list(req: &ChoiceListCreateRequest) -> Result<ChoiceListDto, String> {
    post_json("/api/choice_lists", req).await
}

pub async fn update_choice_list(
    id: &str,
    req: &ChoiceListUpdateRequest,
) -> Result<ChoiceListDto, String> {
    patch_json(&format!("/api/choice_lists/{id}"), req).await
}

pub async fn delete_choice_list(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/choice_lists/{id}")).await
}

// --- Tag Categories ---

pub async fn fetch_tag_categories() -> Result<Vec<TagCategoryDto>, String> {
    get_json("/api/tag_categories?itemsPerPage=200").await
}

pub async fn fetch_tag_category(id: &str) -> Result<TagCategoryDto, String> {
    get_json(&format!("/api/tag_categories/{id}")).await
}

pub async fn create_tag_category(req: &TagCategoryCreateRequest) -> Result<TagCategoryDto, String> {
    post_json("/api/tag_categories", req).await
}

pub async fn update_tag_category(
    id: &str,
    req: &TagCategoryUpdateRequest,
) -> Result<TagCategoryDto, String> {
    patch_json(&format!("/api/tag_categories/{id}"), req).await
}

pub async fn delete_tag_category(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/tag_categories/{id}")).await
}

// --- Tags & Batch Tagging ---

pub async fn fetch_tags(label: Option<&str>) -> Result<Vec<TagDto>, String> {
    let mut url = "/api/tags?itemsPerPage=200".to_string();
    if let Some(q) = label.map(str::trim).filter(|s| !s.is_empty()) {
        url.push_str(&format!("&label={q}"));
    }
    get_json(&url).await
}

pub async fn fetch_tag(id: &str) -> Result<TagDto, String> {
    get_json(&format!("/api/tags/{id}")).await
}

pub async fn create_tag(req: &TagCreateRequest) -> Result<TagDto, String> {
    post_json("/api/tags", req).await
}

pub async fn update_tag(id: &str, req: &TagUpdateRequest) -> Result<TagDto, String> {
    patch_json(&format!("/api/tags/{id}"), req).await
}

pub async fn delete_tag(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/tags/{id}")).await
}

pub async fn upload_tag_image(id: &str, file: &File) -> Result<TagDto, String> {
    upload_file(&format!("/api/tags/{id}/image"), "file", file).await
}

pub async fn fetch_tag_items(
    id: &str,
    sort: Option<&str>,
    direction: Option<&str>,
) -> Result<Vec<ItemDto>, String> {
    let mut url = format!("/api/tags/{id}/items?itemsPerPage=200");
    if let Some(s) = sort.filter(|s| !s.is_empty()) {
        url.push_str(&format!("&sort={s}"));
    }
    if let Some(d) = direction.filter(|d| !d.is_empty()) {
        url.push_str(&format!("&direction={d}"));
    }
    get_json(&url).await
}

pub async fn fetch_tag_display_config(id: &str) -> Result<DisplayConfigurationSpaDto, String> {
    get_json(&format!("/api/tags/{id}/display-configuration")).await
}

pub async fn delete_unused_tags() -> Result<DeleteUnusedTagsResponse, String> {
    let mut builder = Request::delete("/api/tags/unused").header("Accept", "application/json");
    if let Some(auth) = auth_header() {
        builder = builder.header("Authorization", &auth);
    }
    let resp = builder
        .send()
        .await
        .map_err(|err| format!("Network error: {err}"))?;
    if !resp.ok() {
        return Err(extract_error_message(resp).await);
    }
    resp.json::<DeleteUnusedTagsResponse>()
        .await
        .map_err(|err| format!("Failed to decode response: {err}"))
}

pub async fn autocomplete_tags(q: &str) -> Result<Vec<TagAutocompleteItem>, String> {
    get_json(&format!("/api/tags/autocomplete?q={q}")).await
}

pub async fn fetch_item_tags(item_id: &str) -> Result<Vec<TagDto>, String> {
    get_json(&format!("/api/items/{item_id}/tags?itemsPerPage=200")).await
}

pub async fn fetch_item_related_items(item_id: &str) -> Result<Vec<ItemDto>, String> {
    get_json(&format!(
        "/api/items/{item_id}/related_items?itemsPerPage=200"
    ))
    .await
}

pub async fn fetch_item_all_related_items(item_id: &str) -> Result<Vec<ItemDto>, String> {
    get_json(&format!(
        "/api/items/{item_id}/all-related-items?itemsPerPage=200"
    ))
    .await
}

pub async fn autocomplete_items(q: &str) -> Result<Vec<ItemAutocompleteItem>, String> {
    get_json(&format!("/api/items/autocomplete?q={q}")).await
}

pub async fn batch_tag_collection(
    collection_id: &str,
    req: &BatchTaggingRequest,
) -> Result<BatchTaggingResponse, String> {
    post_json(
        &format!("/api/collections/{collection_id}/batch-tagging"),
        req,
    )
    .await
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
