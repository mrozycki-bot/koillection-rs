use gloo_net::http::Request;
use gloo_storage::{LocalStorage, Storage};
use koillection_shared::{
    AdminConfigurationDto, AdminConfigurationUpdateRequest, AdminDashboardDto, AdminErrorDto,
    AdminRefreshCachesResultDto, AdminUserCreateRequest, AdminUserDto, AdminUserUpdateRequest,
    AlbumCreateRequest, AlbumDto, AlbumUpdateRequest, ApiErrorBody, AuthSessionResponse,
    AuthStatusResponse, AutocompleteResultDto, BatchTaggingRequest, BatchTaggingResponse,
    BreadcrumbItem, ChoiceListCreateRequest, ChoiceListDto, ChoiceListUpdateRequest,
    CollectionCreateRequest, CollectionDto, CollectionUpdateRequest, DatumCreateRequest, DatumDto,
    DatumLabelOptionDto, DatumUpdateRequest, DeleteUnusedTagsResponse, DisplayConfigurationPatch,
    DisplayConfigurationSpaDto, FieldCreateRequest, FieldDto, FieldUpdateRequest,
    FirstConnectionRequest, GenerateSshKeyResponse, GitHubPagesActionResponse,
    GitHubPagesConfigDto, GitHubPagesVisibilityCheckRequest, GitHubPagesVisibilityCheckResponse,
    GuessItemNameResponse, ImportDraftDto, ImportExecuteRequest, ImportJobDto,
    ImportMappingRequest, ImportPreviewDto, InventoryCheckRequest, InventoryCreateRequest,
    InventoryDto, ItemAutocompleteItem, ItemCreateRequest, ItemDto, ItemUpdateRequest,
    LoanCreateRequest, LoanDto, LogDto, LoginRequest, MeDto, MeUpdateRequest, PhotoCreateRequest,
    PhotoDto, PhotoUpdateRequest, PrintableListDto, PublicConfigDto,
    RootDisplayConfigurationsResponse, ScrapeRequest, ScrapeResultDto, ScraperCreateRequest,
    ScraperDto, ScraperUpdateRequest, SearchCreateRequest, SearchDto, SearchExecuteRequest,
    SearchExecuteResponse, SearchResultsDto, SearchUpdateRequest, SharedAlbumDetailDto,
    SharedCollectionDetailDto, SharedItemDetailDto, SharedProfileDto, SharedTagDetailDto,
    SharedWishlistDetailDto, SignatureDto, SortWishesRequest, StatisticsDto, SuggestedFieldDto,
    TagAutocompleteItem, TagCategoryCreateRequest, TagCategoryDto, TagCategoryUpdateRequest,
    TagCreateRequest, TagDto, TagUpdateRequest, TemplateCreateRequest, TemplateDto,
    TemplateUpdateRequest, TransferWishRequest, TriggerGitHubPagesExportRequest,
    UpdateGitHubPagesConfigRequest, WishCreateRequest, WishDto, WishUpdateRequest,
    WishlistCreateRequest, WishlistDto, WishlistUpdateRequest,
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

async fn put_json<B: Serialize, T: DeserializeOwned>(url: &str, body: &B) -> Result<T, String> {
    let mut builder = Request::put(url).header("Accept", "application/json");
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

// --- Wishlists & Wishes ---

pub async fn fetch_root_wishlists(
    sort: Option<&str>,
    direction: Option<&str>,
) -> Result<Vec<WishlistDto>, String> {
    let mut url = "/api/wishlists?parent=null&itemsPerPage=200".to_string();
    if let Some(s) = sort.filter(|s| !s.is_empty()) {
        url.push_str(&format!("&sort={s}"));
    }
    if let Some(d) = direction.filter(|d| !d.is_empty()) {
        url.push_str(&format!("&direction={d}"));
    }
    get_json(&url).await
}

pub async fn fetch_all_wishlists() -> Result<Vec<WishlistDto>, String> {
    get_json("/api/wishlists?itemsPerPage=500").await
}

pub async fn fetch_wishlist(id: &str) -> Result<WishlistDto, String> {
    get_json(&format!("/api/wishlists/{id}")).await
}

pub async fn fetch_wishlist_children(id: &str) -> Result<Vec<WishlistDto>, String> {
    get_json(&format!("/api/wishlists/{id}/children?itemsPerPage=200")).await
}

pub async fn fetch_wishlist_wishes(id: &str) -> Result<Vec<WishDto>, String> {
    get_json(&format!("/api/wishlists/{id}/wishes?itemsPerPage=200")).await
}

pub async fn fetch_wishlist_breadcrumbs(id: &str) -> Result<Vec<BreadcrumbItem>, String> {
    get_json(&format!("/api/wishlists/{id}/breadcrumbs")).await
}

pub async fn create_wishlist(req: &WishlistCreateRequest) -> Result<WishlistDto, String> {
    post_json("/api/wishlists", req).await
}

pub async fn update_wishlist(id: &str, req: &WishlistUpdateRequest) -> Result<WishlistDto, String> {
    patch_json(&format!("/api/wishlists/{id}"), req).await
}

pub async fn delete_wishlist(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/wishlists/{id}")).await
}

pub async fn upload_wishlist_image(id: &str, file: &File) -> Result<WishlistDto, String> {
    upload_file(&format!("/api/wishlists/{id}/image"), "file", file).await
}

pub async fn sort_wishlist_wishes(
    id: &str,
    req: &SortWishesRequest,
) -> Result<Vec<WishDto>, String> {
    post_json(&format!("/api/wishlists/{id}/sort-wishes"), req).await
}

pub async fn fetch_wish(id: &str) -> Result<WishDto, String> {
    get_json(&format!("/api/wishes/{id}")).await
}

pub async fn create_wish(req: &WishCreateRequest) -> Result<WishDto, String> {
    post_json("/api/wishes", req).await
}

pub async fn update_wish(id: &str, req: &WishUpdateRequest) -> Result<WishDto, String> {
    patch_json(&format!("/api/wishes/{id}"), req).await
}

pub async fn delete_wish(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/wishes/{id}")).await
}

pub async fn upload_wish_image(id: &str, file: &File) -> Result<WishDto, String> {
    upload_file(&format!("/api/wishes/{id}/image"), "file", file).await
}

pub async fn transfer_wish(id: &str, req: &TransferWishRequest) -> Result<ItemDto, String> {
    post_json(&format!("/api/wishes/{id}/transfer"), req).await
}

// --- Albums & Photos ---

pub async fn fetch_root_albums(
    sort: Option<&str>,
    direction: Option<&str>,
) -> Result<Vec<AlbumDto>, String> {
    let mut url = "/api/albums?parent=null&itemsPerPage=200".to_string();
    if let Some(s) = sort.filter(|s| !s.is_empty()) {
        url.push_str(&format!("&sort={s}"));
    }
    if let Some(d) = direction.filter(|d| !d.is_empty()) {
        url.push_str(&format!("&direction={d}"));
    }
    get_json(&url).await
}

pub async fn fetch_all_albums() -> Result<Vec<AlbumDto>, String> {
    get_json("/api/albums?itemsPerPage=500").await
}

pub async fn fetch_album(id: &str) -> Result<AlbumDto, String> {
    get_json(&format!("/api/albums/{id}")).await
}

pub async fn fetch_album_children(id: &str) -> Result<Vec<AlbumDto>, String> {
    get_json(&format!("/api/albums/{id}/children?itemsPerPage=200")).await
}

pub async fn fetch_album_photos(id: &str) -> Result<Vec<PhotoDto>, String> {
    get_json(&format!("/api/albums/{id}/photos?itemsPerPage=200")).await
}

pub async fn fetch_album_breadcrumbs(id: &str) -> Result<Vec<BreadcrumbItem>, String> {
    get_json(&format!("/api/albums/{id}/breadcrumbs")).await
}

pub async fn create_album(req: &AlbumCreateRequest) -> Result<AlbumDto, String> {
    post_json("/api/albums", req).await
}

pub async fn update_album(id: &str, req: &AlbumUpdateRequest) -> Result<AlbumDto, String> {
    patch_json(&format!("/api/albums/{id}"), req).await
}

pub async fn delete_album(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/albums/{id}")).await
}

pub async fn upload_album_image(id: &str, file: &File) -> Result<AlbumDto, String> {
    upload_file(&format!("/api/albums/{id}/image"), "file", file).await
}

pub async fn fetch_photo(id: &str) -> Result<PhotoDto, String> {
    get_json(&format!("/api/photos/{id}")).await
}

pub async fn create_photo(req: &PhotoCreateRequest) -> Result<PhotoDto, String> {
    post_json("/api/photos", req).await
}

pub async fn update_photo(id: &str, req: &PhotoUpdateRequest) -> Result<PhotoDto, String> {
    patch_json(&format!("/api/photos/{id}"), req).await
}

pub async fn delete_photo(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/photos/{id}")).await
}

pub async fn upload_photo_image(id: &str, file: &File) -> Result<PhotoDto, String> {
    upload_file(&format!("/api/photos/{id}/image"), "file", file).await
}

// --- Loans ---

pub async fn fetch_loans() -> Result<Vec<LoanDto>, String> {
    get_json("/api/loans?itemsPerPage=200").await
}

pub async fn create_loan(req: &LoanCreateRequest) -> Result<LoanDto, String> {
    post_json("/api/loans", req).await
}

pub async fn return_loan(id: &str) -> Result<LoanDto, String> {
    post_json(&format!("/api/loans/{id}/return"), &serde_json::json!({})).await
}

pub async fn delete_loan(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/loans/{id}")).await
}

// --- Inventories ---

pub async fn fetch_inventories() -> Result<Vec<InventoryDto>, String> {
    get_json("/api/inventories?itemsPerPage=200").await
}

pub async fn fetch_inventory(id: &str) -> Result<InventoryDto, String> {
    get_json(&format!("/api/inventories/{id}")).await
}

pub async fn create_inventory(req: &InventoryCreateRequest) -> Result<InventoryDto, String> {
    post_json("/api/inventories", req).await
}

pub async fn delete_inventory(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/inventories/{id}")).await
}

pub async fn check_inventory_item(
    id: &str,
    req: &InventoryCheckRequest,
) -> Result<InventoryDto, String> {
    post_json(&format!("/api/inventories/{id}/check"), req).await
}

// --- History / Logs ---

pub async fn fetch_logs(
    log_type: Option<&str>,
    object_class: Option<&str>,
    page: u64,
) -> Result<Vec<LogDto>, String> {
    let mut url = format!("/api/logs?itemsPerPage=50&page={page}");
    if let Some(t) = log_type.map(str::trim).filter(|s| !s.is_empty()) {
        url.push_str(&format!("&type={t}"));
    }
    if let Some(c) = object_class.map(str::trim).filter(|s| !s.is_empty()) {
        url.push_str(&format!("&objectClass={c}"));
    }
    get_json(&url).await
}

// --- Public / Internal Shared Views ---

pub async fn fetch_shared_profile(username: &str) -> Result<SharedProfileDto, String> {
    get_json(&format!("/api/shared/{username}")).await
}

pub async fn fetch_shared_collection(
    username: &str,
    id: &str,
) -> Result<SharedCollectionDetailDto, String> {
    get_json(&format!("/api/shared/{username}/collections/{id}")).await
}

pub async fn fetch_shared_collection_items(
    username: &str,
    id: &str,
) -> Result<Vec<ItemDto>, String> {
    get_json(&format!("/api/shared/{username}/collections/{id}/items")).await
}

pub async fn fetch_shared_item(username: &str, id: &str) -> Result<SharedItemDetailDto, String> {
    get_json(&format!("/api/shared/{username}/items/{id}")).await
}

pub async fn fetch_shared_tags(username: &str) -> Result<Vec<TagDto>, String> {
    get_json(&format!("/api/shared/{username}/tags")).await
}

pub async fn fetch_shared_tag(username: &str, id: &str) -> Result<SharedTagDetailDto, String> {
    get_json(&format!("/api/shared/{username}/tags/{id}")).await
}

pub async fn fetch_shared_tag_item(
    username: &str,
    tag_id: &str,
    item_id: &str,
) -> Result<SharedItemDetailDto, String> {
    get_json(&format!(
        "/api/shared/{username}/tags/{tag_id}/items/{item_id}"
    ))
    .await
}

pub async fn fetch_shared_wishlists(username: &str) -> Result<Vec<WishlistDto>, String> {
    get_json(&format!("/api/shared/{username}/wishlists")).await
}

pub async fn fetch_shared_wishlist(
    username: &str,
    id: &str,
) -> Result<SharedWishlistDetailDto, String> {
    get_json(&format!("/api/shared/{username}/wishlists/{id}")).await
}

pub async fn fetch_shared_albums(username: &str) -> Result<Vec<AlbumDto>, String> {
    get_json(&format!("/api/shared/{username}/albums")).await
}

pub async fn fetch_shared_album(username: &str, id: &str) -> Result<SharedAlbumDetailDto, String> {
    get_json(&format!("/api/shared/{username}/albums/{id}")).await
}

pub async fn fetch_shared_signatures(username: &str) -> Result<Vec<SignatureDto>, String> {
    get_json(&format!("/api/shared/{username}/signatures")).await
}

// --- Stage 8: Quick Search, Advanced Saved Searches & Statistics ---

fn encode_query_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            _ => {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

pub async fn fetch_quick_search(
    term: &str,
    search_in_data: Option<bool>,
) -> Result<SearchResultsDto, String> {
    let encoded = encode_query_component(term);
    let url = match search_in_data {
        Some(flag) => format!("/api/search?term={encoded}&searchInData={flag}"),
        None => format!("/api/search?term={encoded}"),
    };
    get_json(&url).await
}

pub async fn fetch_search_autocomplete(term: &str) -> Result<AutocompleteResultDto, String> {
    let encoded = encode_query_component(term);
    get_json(&format!("/api/search/autocomplete?term={encoded}")).await
}

pub async fn fetch_shared_quick_search(
    username: &str,
    term: &str,
    search_in_data: Option<bool>,
) -> Result<SearchResultsDto, String> {
    let encoded = encode_query_component(term);
    let url = match search_in_data {
        Some(flag) => format!("/api/shared/{username}/search?term={encoded}&searchInData={flag}"),
        None => format!("/api/shared/{username}/search?term={encoded}"),
    };
    get_json(&url).await
}

pub async fn fetch_advanced_searches() -> Result<Vec<SearchDto>, String> {
    get_json("/api/advanced-searches").await
}

pub async fn fetch_advanced_search(id: &str) -> Result<SearchDto, String> {
    get_json(&format!("/api/advanced-searches/{id}")).await
}

pub async fn create_advanced_search(payload: &SearchCreateRequest) -> Result<SearchDto, String> {
    post_json("/api/advanced-searches", payload).await
}

pub async fn update_advanced_search(
    id: &str,
    payload: &SearchUpdateRequest,
) -> Result<SearchDto, String> {
    put_json(&format!("/api/advanced-searches/{id}"), payload).await
}

pub async fn delete_advanced_search(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/advanced-searches/{id}")).await
}

pub async fn execute_advanced_search(
    payload: &SearchExecuteRequest,
) -> Result<SearchExecuteResponse, String> {
    post_json("/api/advanced-searches/execute", payload).await
}

pub async fn fetch_datum_label_options() -> Result<Vec<DatumLabelOptionDto>, String> {
    get_json("/api/advanced-searches/datum-labels").await
}

pub async fn fetch_statistics() -> Result<StatisticsDto, String> {
    get_json("/api/statistics").await
}

pub async fn fetch_shared_statistics(username: &str) -> Result<StatisticsDto, String> {
    get_json(&format!("/api/shared/{username}/statistics")).await
}

pub async fn logout() {
    let mut builder = Request::post("/api/auth/logout");
    if let Some(auth) = auth_header() {
        builder = builder.header("Authorization", &auth);
    }
    let _ = builder.send().await;
}

pub async fn fetch_printable_list() -> Result<PrintableListDto, String> {
    get_json("/api/exports/printable-list").await
}

pub async fn upload_import_files(
    collection_id: &str,
    csv_file: &File,
    archive_file: Option<&File>,
) -> Result<ImportDraftDto, String> {
    let form = FormData::new().map_err(|_| "Failed to create FormData".to_string())?;
    form.append_with_blob_and_filename("file", csv_file, &csv_file.name())
        .map_err(|_| "Failed to append CSV file".to_string())?;
    if let Some(archive) = archive_file {
        form.append_with_blob_and_filename("archive", archive, &archive.name())
            .map_err(|_| "Failed to append archive file".to_string())?;
    }

    let url = format!("/api/collections/{collection_id}/imports/upload");
    let mut builder = Request::post(&url).header("Accept", "application/json");
    if let Some(auth) = auth_header() {
        builder = builder.header("Authorization", &auth);
    }
    let resp = builder
        .body(form)
        .map_err(|err| format!("Request body error: {err}"))?
        .send()
        .await
        .map_err(|err| format!("Network error: {err}"))?;
    if !resp.ok() {
        return Err(extract_error_message(resp).await);
    }
    resp.json::<ImportDraftDto>()
        .await
        .map_err(|err| format!("Failed to decode import draft: {err}"))
}

pub async fn fetch_import_draft(
    collection_id: &str,
    draft_id: &str,
) -> Result<ImportDraftDto, String> {
    get_json(&format!(
        "/api/collections/{collection_id}/imports/{draft_id}"
    ))
    .await
}

pub async fn update_import_mapping(
    collection_id: &str,
    draft_id: &str,
    payload: &ImportMappingRequest,
) -> Result<ImportDraftDto, String> {
    put_json(
        &format!("/api/collections/{collection_id}/imports/{draft_id}/mapping"),
        payload,
    )
    .await
}

pub async fn fetch_import_preview(
    collection_id: &str,
    draft_id: &str,
) -> Result<ImportPreviewDto, String> {
    get_json(&format!(
        "/api/collections/{collection_id}/imports/{draft_id}/preview"
    ))
    .await
}

pub async fn execute_import(
    collection_id: &str,
    draft_id: &str,
    payload: &ImportExecuteRequest,
) -> Result<ImportJobDto, String> {
    post_json(
        &format!("/api/collections/{collection_id}/imports/{draft_id}/execute"),
        payload,
    )
    .await
}

pub async fn fetch_imports() -> Result<Vec<ImportJobDto>, String> {
    get_json("/api/imports").await
}

// --- Scrapers (Stage 10) ---

pub async fn fetch_scrapers(scraper_type: Option<&str>) -> Result<Vec<ScraperDto>, String> {
    let url = match scraper_type {
        Some(t) if !t.is_empty() => format!("/api/scrapers?type={t}"),
        _ => "/api/scrapers".to_string(),
    };
    get_json(&url).await
}

pub async fn fetch_scraper(id: &str) -> Result<ScraperDto, String> {
    get_json(&format!("/api/scrapers/{id}")).await
}

pub async fn create_scraper(payload: &ScraperCreateRequest) -> Result<ScraperDto, String> {
    post_json("/api/scrapers", payload).await
}

pub async fn update_scraper(
    id: &str,
    payload: &ScraperUpdateRequest,
) -> Result<ScraperDto, String> {
    put_json(&format!("/api/scrapers/{id}"), payload).await
}

pub async fn delete_scraper(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/scrapers/{id}")).await
}

pub async fn import_scraper_file(scraper_type: &str, file: &File) -> Result<ScraperDto, String> {
    let form = FormData::new().map_err(|_| "Failed to create FormData".to_string())?;
    form.append_with_str("type", scraper_type)
        .map_err(|_| "Failed to append scraper type".to_string())?;
    form.append_with_blob_and_filename("file", file, &file.name())
        .map_err(|_| "Failed to append scraper file".to_string())?;

    let mut builder = Request::post("/api/scrapers/import").header("Accept", "application/json");
    if let Some(auth) = auth_header() {
        builder = builder.header("Authorization", &auth);
    }
    let resp = builder
        .body(form)
        .map_err(|err| format!("Failed to attach form body: {err}"))?
        .send()
        .await
        .map_err(|err| format!("Network error: {err}"))?;
    if !resp.ok() {
        return Err(extract_error_message(resp).await);
    }
    resp.json::<ScraperDto>()
        .await
        .map_err(|err| format!("Failed to decode imported scraper: {err}"))
}

pub async fn export_scraper_json(id: &str) -> Result<String, String> {
    let mut builder =
        Request::get(&format!("/api/scrapers/{id}/export")).header("Accept", "application/json");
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
    resp.text()
        .await
        .map_err(|err| format!("Failed to read exported scraper: {err}"))
}

pub async fn scrape_url(
    scraper_id: &str,
    payload: &ScrapeRequest,
) -> Result<ScrapeResultDto, String> {
    post_json(&format!("/api/scrapers/{scraper_id}/scrape"), payload).await
}

pub async fn scrape_file(
    scraper_id: &str,
    file: &File,
    scrap_name: bool,
    scrap_image: bool,
    scrap_price: bool,
) -> Result<ScrapeResultDto, String> {
    let form = FormData::new().map_err(|_| "Failed to create FormData".to_string())?;
    form.append_with_blob_and_filename("file", file, &file.name())
        .map_err(|_| "Failed to append file".to_string())?;
    form.append_with_str("scrapName", if scrap_name { "true" } else { "false" })
        .map_err(|_| "Failed to append scrapName".to_string())?;
    form.append_with_str("scrapImage", if scrap_image { "true" } else { "false" })
        .map_err(|_| "Failed to append scrapImage".to_string())?;
    form.append_with_str("scrapPrice", if scrap_price { "true" } else { "false" })
        .map_err(|_| "Failed to append scrapPrice".to_string())?;

    let mut builder = Request::post(&format!("/api/scrapers/{scraper_id}/scrape"))
        .header("Accept", "application/json");
    if let Some(auth) = auth_header() {
        builder = builder.header("Authorization", &auth);
    }
    let resp = builder
        .body(form)
        .map_err(|err| format!("Failed to attach form body: {err}"))?
        .send()
        .await
        .map_err(|err| format!("Network error: {err}"))?;
    if !resp.ok() {
        return Err(extract_error_message(resp).await);
    }
    resp.json::<ScrapeResultDto>()
        .await
        .map_err(|err| format!("Failed to decode scrape result: {err}"))
}

// --- Stage 11: Public Config, Profile/Settings & Admin ---

pub async fn fetch_public_config() -> Result<PublicConfigDto, String> {
    get_json("/api/config/public").await
}

pub async fn fetch_me() -> Result<MeDto, String> {
    get_json("/api/me").await
}

pub async fn update_me(payload: &MeUpdateRequest) -> Result<MeDto, String> {
    patch_json("/api/me", payload).await
}

pub async fn upload_me_avatar(file: &File) -> Result<MeDto, String> {
    let form = FormData::new().map_err(|_| "Failed to create FormData".to_string())?;
    form.append_with_blob_and_filename("file", file, &file.name())
        .map_err(|_| "Failed to append file".to_string())?;
    let mut builder = Request::post("/api/me/avatar").header("Accept", "application/json");
    if let Some(auth) = auth_header() {
        builder = builder.header("Authorization", &auth);
    }
    let resp = builder
        .body(form)
        .map_err(|err| format!("Failed to attach form body: {err}"))?
        .send()
        .await
        .map_err(|err| format!("Network error: {err}"))?;
    if !resp.ok() {
        return Err(extract_error_message(resp).await);
    }
    resp.json::<MeDto>()
        .await
        .map_err(|err| format!("Failed to decode response: {err}"))
}

pub async fn delete_me_avatar() -> Result<MeDto, String> {
    let mut builder = Request::delete("/api/me/avatar").header("Accept", "application/json");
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
    resp.json::<MeDto>()
        .await
        .map_err(|err| format!("Failed to decode response: {err}"))
}

pub async fn fetch_admin_dashboard() -> Result<AdminDashboardDto, String> {
    get_json("/api/admin/dashboard").await
}

pub async fn fetch_admin_users() -> Result<Vec<AdminUserDto>, String> {
    get_json("/api/admin/users").await
}

pub async fn fetch_admin_user(id: &str) -> Result<AdminUserDto, String> {
    get_json(&format!("/api/admin/users/{id}")).await
}

pub async fn create_admin_user(payload: &AdminUserCreateRequest) -> Result<AdminUserDto, String> {
    post_json("/api/admin/users", payload).await
}

pub async fn update_admin_user(
    id: &str,
    payload: &AdminUserUpdateRequest,
) -> Result<AdminUserDto, String> {
    put_json(&format!("/api/admin/users/{id}"), payload).await
}

pub async fn delete_admin_user(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/admin/users/{id}")).await
}

pub async fn fetch_admin_configuration() -> Result<AdminConfigurationDto, String> {
    get_json("/api/admin/configuration").await
}

pub async fn update_admin_configuration(
    payload: &AdminConfigurationUpdateRequest,
) -> Result<AdminConfigurationDto, String> {
    put_json("/api/admin/configuration", payload).await
}

pub async fn upload_admin_logo(file: &File) -> Result<AdminConfigurationDto, String> {
    let form = FormData::new().map_err(|_| "Failed to create FormData".to_string())?;
    form.append_with_blob_and_filename("file", file, &file.name())
        .map_err(|_| "Failed to append file".to_string())?;
    let mut builder =
        Request::post("/api/admin/configuration/logo").header("Accept", "application/json");
    if let Some(auth) = auth_header() {
        builder = builder.header("Authorization", &auth);
    }
    let resp = builder
        .body(form)
        .map_err(|err| format!("Failed to attach form body: {err}"))?
        .send()
        .await
        .map_err(|err| format!("Network error: {err}"))?;
    if !resp.ok() {
        return Err(extract_error_message(resp).await);
    }
    resp.json::<AdminConfigurationDto>()
        .await
        .map_err(|err| format!("Failed to decode response: {err}"))
}

pub async fn delete_admin_logo() -> Result<AdminConfigurationDto, String> {
    let mut builder =
        Request::delete("/api/admin/configuration/logo").header("Accept", "application/json");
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
    resp.json::<AdminConfigurationDto>()
        .await
        .map_err(|err| format!("Failed to decode response: {err}"))
}

pub async fn fetch_admin_errors() -> Result<Vec<AdminErrorDto>, String> {
    get_json("/api/admin/errors").await
}

pub async fn fetch_admin_error(id: &str) -> Result<AdminErrorDto, String> {
    get_json(&format!("/api/admin/errors/{id}")).await
}

pub async fn admin_refresh_caches() -> Result<AdminRefreshCachesResultDto, String> {
    post_json("/api/admin/refresh-caches", &serde_json::json!({})).await
}

// ---- GitHub Pages Automated Export ----

pub async fn fetch_github_pages_config() -> Result<GitHubPagesConfigDto, String> {
    get_json("/api/exports/github-pages/config").await
}

pub async fn update_github_pages_config(
    req: &UpdateGitHubPagesConfigRequest,
) -> Result<GitHubPagesConfigDto, String> {
    put_json("/api/exports/github-pages/config", req).await
}

pub async fn generate_github_pages_ssh_key() -> Result<GenerateSshKeyResponse, String> {
    post_json("/api/exports/github-pages/ssh-key", &serde_json::json!({})).await
}

pub async fn check_github_pages_visibility(
    req: &GitHubPagesVisibilityCheckRequest,
) -> Result<GitHubPagesVisibilityCheckResponse, String> {
    post_json("/api/exports/github-pages/check-visibility", req).await
}

pub async fn test_github_pages_connection() -> Result<GitHubPagesActionResponse, String> {
    post_json(
        "/api/exports/github-pages/test-connection",
        &serde_json::json!({}),
    )
    .await
}

pub async fn trigger_github_pages_export(
    allow_non_public: bool,
    confirmation_token: Option<String>,
) -> Result<GitHubPagesActionResponse, String> {
    post_json(
        "/api/exports/github-pages/trigger",
        &TriggerGitHubPagesExportRequest {
            allow_non_public,
            confirmation_token,
        },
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
