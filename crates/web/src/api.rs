use std::cell::RefCell;
use std::future::Future;

use gloo_net::http::{Request, RequestBuilder, Response};
use gloo_storage::{LocalStorage, Storage};
use koillection_shared::{
    AdminConfigurationDto, AdminConfigurationUpdateRequest, AdminDashboardDto, AdminErrorDto,
    AdminRefreshCachesResultDto, AdminUserCreateRequest, AdminUserDto, AdminUserUpdateRequest,
    AlbumCreateRequest, AlbumDeleteImpactDto, AlbumDto, AlbumUpdateRequest, ApiErrorBody,
    AuthSessionResponse, AuthStatusResponse, AutocompleteResultDto, BatchTaggingRequest,
    BatchTaggingResponse, BreadcrumbItem, ChoiceListCreateRequest, ChoiceListDto,
    ChoiceListUpdateRequest, CollectionCountersDto, CollectionCreateRequest,
    CollectionDeleteImpactDto, CollectionDto, CollectionTotalsDto, CollectionUpdateRequest,
    ConfirmGitHostKeyRequest, DatumCreateRequest, DatumDto, DatumLabelOptionDto,
    DatumUpdateRequest, DeleteUnusedTagsResponse, DisplayConfigurationPatch,
    DisplayConfigurationSpaDto, FieldCreateRequest, FieldDto, FieldUpdateRequest,
    FirstConnectionRequest, GenerateSshKeyResponse, GitHubPagesActionResponse,
    GitHubPagesConfigDto, GitHubPagesVisibilityCheckRequest, GitHubPagesVisibilityCheckResponse,
    GuessItemNameResponse, HydraCollection, ImportDraftDto, ImportExecuteRequest, ImportJobDto,
    ImportMappingRequest, ImportPreviewDto, InventoryCheckRequest, InventoryCreateRequest,
    InventoryDto, ItemAutocompleteItem, ItemCreateRequest, ItemDto, ItemNeighboursDto,
    ItemUpdateRequest, LoanCreateRequest, LoanDto, LogDto, LoginRequest, MeDto, MeUpdateRequest,
    OidcLinkDto, OidcLinkRequest, OidcLinkStartDto, PhotoCreateRequest, PhotoDto,
    PhotoUpdateRequest, PrintableListDto, PublicConfigDto, RootDisplayConfigurationsResponse,
    ScrapeRequest, ScrapeResultDto, ScraperCreateRequest, ScraperDto, ScraperUpdateRequest,
    SearchCreateRequest, SearchDto, SearchExecuteRequest, SearchExecuteResponse, SearchResultsDto,
    SearchSection, SearchUpdateRequest, SharedAlbumDetailDto, SharedCollectionDetailDto,
    SharedFeaturesDto, SharedHeadingsDto, SharedItemDetailDto, SharedProfileDto,
    SharedTagDetailDto, SharedWishlistDetailDto, SignatureDto, SortWishesRequest, StatisticsDto,
    SuggestedFieldDto, TagAutocompleteItem, TagCategoryCreateRequest, TagCategoryDto,
    TagCategoryUpdateRequest, TagCreateRequest, TagDto, TagUpdateRequest, TagUsagePageDto,
    TemplateCreateRequest, TemplateDto, TemplateUpdateRequest, TransferWishRequest,
    TriggerGitHubPagesExportRequest, UnusedTagsDto, UpdateGitHubPagesConfigRequest,
    WishCreateRequest, WishDto, WishUpdateRequest, WishlistCreateRequest, WishlistDeleteImpactDto,
    WishlistDto, WishlistUpdateRequest, WEB_APP_HEADER,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use web_sys::{File, FormData};
use yew::Callback;

use crate::logic::history_filter::HistoryFilter;
use crate::logic::paging::{fetch_all_pages, Page, PAGE_SIZE};

/// Where earlier versions kept the token. The login now lives only in the `HttpOnly` cookie.
const LEGACY_TOKEN_STORAGE_KEY: &str = "koillection_jwt_token";

thread_local! {
    static ON_UNAUTHORIZED: RefCell<Option<Callback<()>>> = const { RefCell::new(None) };
}

/// Removes the token that earlier versions left in localStorage.
pub fn remove_legacy_stored_token() {
    LocalStorage::delete(LEGACY_TOKEN_STORAGE_KEY);
}

/// Registers what to do when the server answers 401, which means that the login has ended.
pub fn set_on_unauthorized(callback: Callback<()>) {
    ON_UNAUTHORIZED.with_borrow_mut(|slot| *slot = Some(callback));
}

/// Sends a request and turns every unsuccessful response into an error message.
async fn send(request: Result<Request, gloo_net::Error>) -> Result<Response, String> {
    let resp = send_any(request).await?;
    if !resp.ok() {
        return Err(extract_error_message(resp).await);
    }
    Ok(resp)
}

/// Sends a request and returns also unsuccessful responses.
async fn send_any(request: Result<Request, gloo_net::Error>) -> Result<Response, String> {
    let request = request.map_err(|err| format!("Request build error: {err}"))?;
    request.headers().set(WEB_APP_HEADER, "1");
    let resp = request
        .send()
        .await
        .map_err(|err| format!("Network error: {err}"))?;
    if resp.status() == 401 {
        if let Some(callback) = ON_UNAUTHORIZED.with_borrow(Clone::clone) {
            callback.emit(());
        }
    }
    Ok(resp)
}

async fn send_for_json<T: DeserializeOwned>(
    request: Result<Request, gloo_net::Error>,
) -> Result<T, String> {
    send(request)
        .await?
        .json::<T>()
        .await
        .map_err(|err| format!("Failed to decode response: {err}"))
}

async fn get_json<T: DeserializeOwned>(url: &str) -> Result<T, String> {
    send_for_json(accept_json(Request::get(url)).build()).await
}

/// `None` if the entry does not exist or belongs to someone else.
async fn get_json_if_found<T: DeserializeOwned>(url: &str) -> Result<Option<T>, String> {
    let resp = send_any(accept_json(Request::get(url)).build()).await?;
    if matches!(resp.status(), 403 | 404) {
        return Ok(None);
    }
    if !resp.ok() {
        return Err(extract_error_message(resp).await);
    }
    resp.json::<T>()
        .await
        .map(Some)
        .map_err(|err| format!("Failed to decode response: {err}"))
}

/// Loads all pages of a list, and fails if any of them fails. `url` must not contain the page.
async fn get_all_pages<T: DeserializeOwned>(url: &str) -> Result<Vec<T>, String> {
    let separator = if url.contains('?') { '&' } else { '?' };
    fetch_all_pages(PAGE_SIZE, |page| {
        let url = format!("{url}{separator}itemsPerPage={PAGE_SIZE}&page={page}");
        async move { get_json(&url).await }
    })
    .await
}

/// Loads one page of a list. JSON-LD because only that contains the total.
async fn get_page<T: DeserializeOwned>(
    url: String,
    page: usize,
    page_size: usize,
) -> Result<Page<T>, String> {
    let separator = if url.contains('?') { '&' } else { '?' };
    let url = format!("{url}{separator}itemsPerPage={page_size}&page={page}");
    let request = Request::get(&url).header("Accept", "application/ld+json");
    let list: HydraCollection<T> = send_for_json(request.build()).await?;
    Ok(Page {
        entries: list.member,
        total: usize::try_from(list.total_items).unwrap_or(usize::MAX),
    })
}

/// `path` with the parameters that have a value.
fn url_with(path: &str, parameters: &[(&str, Option<&str>)]) -> String {
    let mut url = path.to_string();
    for (name, value) in parameters {
        if let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) {
            url.push(if url.contains('?') { '&' } else { '?' });
            url.push_str(&format!("{name}={}", encode_query_component(value)));
        }
    }
    url
}

async fn post_json<B: Serialize, T: DeserializeOwned>(url: &str, body: &B) -> Result<T, String> {
    send_for_json(accept_json(Request::post(url)).json(body)).await
}

async fn put_json<B: Serialize, T: DeserializeOwned>(url: &str, body: &B) -> Result<T, String> {
    send_for_json(accept_json(Request::put(url)).json(body)).await
}

async fn patch_json<B: Serialize, T: DeserializeOwned>(url: &str, body: &B) -> Result<T, String> {
    let serialized =
        serde_json::to_string(body).map_err(|err| format!("Serialization error: {err}"))?;
    send_for_json(
        accept_json(Request::patch(url))
            .header("Content-Type", "application/merge-patch+json")
            .body(serialized),
    )
    .await
}

async fn delete_req(url: &str) -> Result<(), String> {
    send(accept_json(Request::delete(url)).build()).await?;
    Ok(())
}

/// Deletes an entry. One that is already gone counts as deleted, so that a save can be retried.
async fn delete_if_exists(url: &str) -> Result<(), String> {
    let resp = send_any(accept_json(Request::delete(url)).build()).await?;
    if !resp.ok() && resp.status() != 404 {
        return Err(extract_error_message(resp).await);
    }
    Ok(())
}

async fn delete_json<T: DeserializeOwned>(url: &str) -> Result<T, String> {
    send_for_json(accept_json(Request::delete(url)).build()).await
}

async fn post_form<T: DeserializeOwned>(url: &str, form: FormData) -> Result<T, String> {
    send_for_json(accept_json(Request::post(url)).body(form)).await
}

fn accept_json(builder: RequestBuilder) -> RequestBuilder {
    builder.header("Accept", "application/json")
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
    post_form(url, form_data).await
}

// --- Auth ---

pub async fn fetch_auth_status() -> Result<AuthStatusResponse, String> {
    get_json("/api/auth/status").await
}

pub async fn submit_first_connection(
    req: &FirstConnectionRequest,
) -> Result<AuthSessionResponse, String> {
    post_json("/api/auth/first-connection", req).await
}

pub async fn submit_login(req: &LoginRequest) -> Result<AuthSessionResponse, String> {
    post_json("/api/auth/login", req).await
}

pub async fn fetch_oidc_link() -> Result<OidcLinkDto, String> {
    get_json("/api/me/oidc").await
}

/// Returns the page of the provider where the browser has to go.
pub async fn start_oidc_link(req: &OidcLinkRequest) -> Result<OidcLinkStartDto, String> {
    post_json("/api/me/oidc/link", req).await
}

pub async fn unlink_oidc(req: &OidcLinkRequest) -> Result<(), String> {
    send(accept_json(Request::post("/api/me/oidc/unlink")).json(req)).await?;
    Ok(())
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

pub fn fetch_root_collections(
    filter: &str,
    sort: Option<&str>,
    direction: Option<&str>,
    page: usize,
) -> impl Future<Output = Result<Page<CollectionDto>, String>> {
    get_page(
        url_with(
            "/api/collections?parent=null",
            &[
                ("title", Some(filter)),
                ("sort", sort),
                ("direction", direction),
                ("withColumns", Some("always")),
                ("withCounters", Some("true")),
            ],
        ),
        page,
        PAGE_SIZE,
    )
}

pub async fn fetch_all_collections() -> Result<Vec<CollectionDto>, String> {
    get_all_pages("/api/collections").await
}

/// All collections with the numbers of what is below them.
pub async fn fetch_counted_collections() -> Result<Vec<CollectionDto>, String> {
    get_all_pages("/api/collections?withCounters=true").await
}

pub async fn fetch_collection(id: &str) -> Result<CollectionDto, String> {
    get_json(&format!("/api/collections/{id}")).await
}

pub async fn fetch_collection_if_found(id: &str) -> Result<Option<CollectionDto>, String> {
    get_json_if_found(&format!("/api/collections/{id}")).await
}

pub fn fetch_collection_children(
    id: &str,
    filter: &str,
    sort: Option<&str>,
    direction: Option<&str>,
    page: usize,
) -> impl Future<Output = Result<Page<CollectionDto>, String>> {
    get_page(
        url_with(
            &format!("/api/collections/{id}/children"),
            &[
                ("title", Some(filter)),
                ("sort", sort),
                ("direction", direction),
                ("withColumns", Some("always")),
                ("withCounters", Some("true")),
            ],
        ),
        page,
        PAGE_SIZE,
    )
}

pub fn fetch_collection_items(
    id: &str,
    filter: &str,
    sort: Option<&str>,
    direction: Option<&str>,
    page: usize,
) -> impl Future<Output = Result<Page<ItemDto>, String>> {
    get_page(
        url_with(
            &format!("/api/collections/{id}/items"),
            &[
                ("name", Some(filter)),
                ("sort", sort),
                ("direction", direction),
                ("withColumns", Some("always")),
                ("withLoans", Some("true")),
            ],
        ),
        page,
        PAGE_SIZE,
    )
}

/// Like [`fetch_collection_items`], but without columns and loans.
pub fn fetch_bare_collection_items(
    id: &str,
    page: usize,
) -> impl Future<Output = Result<Page<ItemDto>, String>> {
    get_page(format!("/api/collections/{id}/items"), page, PAGE_SIZE)
}

pub async fn fetch_all_counters() -> Result<CollectionCountersDto, String> {
    get_json("/api/collections/counters").await
}

pub async fn fetch_collection_totals(id: &str) -> Result<CollectionTotalsDto, String> {
    get_json(&format!("/api/collections/{id}/totals")).await
}

pub async fn fetch_root_available_columns() -> Result<Vec<String>, String> {
    get_json("/api/collections/available-columns").await
}

pub async fn fetch_children_available_columns(id: &str) -> Result<Vec<String>, String> {
    get_json(&format!("/api/collections/{id}/children/available-columns")).await
}

pub async fn fetch_items_available_columns(id: &str) -> Result<Vec<String>, String> {
    get_json(&format!("/api/collections/{id}/items/available-columns")).await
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

pub async fn fetch_collection_delete_impact(id: &str) -> Result<CollectionDeleteImpactDto, String> {
    get_json(&format!("/api/collections/{id}/delete-impact")).await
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
    get_all_pages(&format!("/api/collections/{collection_id}/data")).await
}

pub async fn fetch_item_data(item_id: &str) -> Result<Vec<DatumDto>, String> {
    get_all_pages(&format!("/api/items/{item_id}/data")).await
}

pub async fn create_datum(req: &DatumCreateRequest) -> Result<DatumDto, String> {
    post_json("/api/data", req).await
}

pub async fn update_datum(id: &str, req: &DatumUpdateRequest) -> Result<DatumDto, String> {
    patch_json(&format!("/api/data/{id}"), req).await
}

pub async fn delete_datum(id: &str) -> Result<(), String> {
    delete_if_exists(&format!("/api/data/{id}")).await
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
    get_all_pages("/api/templates").await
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
    get_all_pages(&format!("/api/templates/{template_id}/fields")).await
}

pub async fn create_field(req: &FieldCreateRequest) -> Result<FieldDto, String> {
    post_json("/api/fields", req).await
}

pub async fn update_field(id: &str, req: &FieldUpdateRequest) -> Result<FieldDto, String> {
    patch_json(&format!("/api/fields/{id}"), req).await
}

pub async fn delete_field(id: &str) -> Result<(), String> {
    delete_if_exists(&format!("/api/fields/{id}")).await
}

// --- Choice Lists ---

pub async fn fetch_choice_lists() -> Result<Vec<ChoiceListDto>, String> {
    get_all_pages("/api/choice_lists").await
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

pub async fn fetch_all_tag_categories() -> Result<Vec<TagCategoryDto>, String> {
    get_all_pages("/api/tag_categories").await
}

pub fn fetch_tag_categories(
    page: usize,
    page_size: usize,
) -> impl Future<Output = Result<Page<TagCategoryDto>, String>> {
    get_page("/api/tag_categories".to_string(), page, page_size)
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

pub async fn fetch_all_tags() -> Result<Vec<TagDto>, String> {
    get_all_pages("/api/tags").await
}

/// Tags whose label contains `label`, the most used first.
pub async fn fetch_tag_usage(
    label: &str,
    page: usize,
    page_size: usize,
) -> Result<TagUsagePageDto, String> {
    let url = url_with(
        "/api/tags/usage",
        &[
            ("label", Some(label)),
            ("page", Some(&page.to_string())),
            ("itemsPerPage", Some(&page_size.to_string())),
        ],
    );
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

pub fn fetch_tag_items(
    id: &str,
    sort: Option<&str>,
    direction: Option<&str>,
    page: usize,
) -> impl Future<Output = Result<Page<ItemDto>, String>> {
    get_page(
        url_with(
            &format!("/api/tags/{id}/items"),
            &[("sort", sort), ("direction", direction)],
        ),
        page,
        PAGE_SIZE,
    )
}

pub async fn fetch_tag_display_config(id: &str) -> Result<DisplayConfigurationSpaDto, String> {
    get_json(&format!("/api/tags/{id}/display-configuration")).await
}

pub async fn fetch_unused_tags() -> Result<UnusedTagsDto, String> {
    get_json("/api/tags/unused").await
}

pub async fn delete_unused_tags() -> Result<DeleteUnusedTagsResponse, String> {
    delete_json("/api/tags/unused").await
}

pub async fn autocomplete_tags(q: &str) -> Result<Vec<TagAutocompleteItem>, String> {
    get_json(&url_with("/api/tags/autocomplete", &[("q", Some(q))])).await
}

pub async fn fetch_item_tags(item_id: &str) -> Result<Vec<TagDto>, String> {
    get_all_pages(&format!("/api/items/{item_id}/tags")).await
}

pub async fn fetch_item_related_items(item_id: &str) -> Result<Vec<ItemDto>, String> {
    get_all_pages(&format!("/api/items/{item_id}/related_items")).await
}

pub async fn fetch_item_neighbours(item_id: &str) -> Result<ItemNeighboursDto, String> {
    get_json(&format!("/api/items/{item_id}/neighbours")).await
}

pub async fn fetch_item_all_related_items(item_id: &str) -> Result<Vec<ItemDto>, String> {
    get_all_pages(&format!("/api/items/{item_id}/all-related-items")).await
}

pub async fn autocomplete_items(q: &str) -> Result<Vec<ItemAutocompleteItem>, String> {
    get_json(&url_with("/api/items/autocomplete", &[("q", Some(q))])).await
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

pub fn fetch_root_wishlists(
    sort: Option<&str>,
    direction: Option<&str>,
    page: usize,
) -> impl Future<Output = Result<Page<WishlistDto>, String>> {
    get_page(
        url_with(
            "/api/wishlists?parent=null",
            &[("sort", sort), ("direction", direction)],
        ),
        page,
        PAGE_SIZE,
    )
}

pub async fn fetch_all_wishlists() -> Result<Vec<WishlistDto>, String> {
    get_all_pages("/api/wishlists").await
}

pub async fn fetch_wishlist(id: &str) -> Result<WishlistDto, String> {
    get_json(&format!("/api/wishlists/{id}")).await
}

pub async fn fetch_wishlist_if_found(id: &str) -> Result<Option<WishlistDto>, String> {
    get_json_if_found(&format!("/api/wishlists/{id}")).await
}

pub fn fetch_wishlist_children(
    id: &str,
    page: usize,
) -> impl Future<Output = Result<Page<WishlistDto>, String>> {
    get_page(format!("/api/wishlists/{id}/children"), page, PAGE_SIZE)
}

pub async fn fetch_wishlist_wishes(id: &str) -> Result<Vec<WishDto>, String> {
    get_all_pages(&format!("/api/wishlists/{id}/wishes")).await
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

pub async fn fetch_wishlist_delete_impact(id: &str) -> Result<WishlistDeleteImpactDto, String> {
    get_json(&format!("/api/wishlists/{id}/delete-impact")).await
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

pub fn fetch_root_albums(
    sort: Option<&str>,
    direction: Option<&str>,
    page: usize,
) -> impl Future<Output = Result<Page<AlbumDto>, String>> {
    get_page(
        url_with(
            "/api/albums?parent=null",
            &[("sort", sort), ("direction", direction)],
        ),
        page,
        PAGE_SIZE,
    )
}

pub async fn fetch_all_albums() -> Result<Vec<AlbumDto>, String> {
    get_all_pages("/api/albums").await
}

pub async fn fetch_album(id: &str) -> Result<AlbumDto, String> {
    get_json(&format!("/api/albums/{id}")).await
}

pub async fn fetch_album_if_found(id: &str) -> Result<Option<AlbumDto>, String> {
    get_json_if_found(&format!("/api/albums/{id}")).await
}

pub fn fetch_album_children(
    id: &str,
    page: usize,
) -> impl Future<Output = Result<Page<AlbumDto>, String>> {
    get_page(format!("/api/albums/{id}/children"), page, PAGE_SIZE)
}

pub fn fetch_album_photos(
    id: &str,
    page: usize,
) -> impl Future<Output = Result<Page<PhotoDto>, String>> {
    get_page(format!("/api/albums/{id}/photos"), page, PAGE_SIZE)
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

pub async fn fetch_album_delete_impact(id: &str) -> Result<AlbumDeleteImpactDto, String> {
    get_json(&format!("/api/albums/{id}/delete-impact")).await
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

/// Either the returned loans or the active ones.
pub fn fetch_loans(
    returned: bool,
    page: usize,
) -> impl Future<Output = Result<Page<LoanDto>, String>> {
    get_page(format!("/api/loans?returned={returned}"), page, PAGE_SIZE)
}

pub async fn create_loan(req: &LoanCreateRequest) -> Result<LoanDto, String> {
    post_json("/api/loans", req).await
}

pub async fn fetch_item_loans(id: &str) -> Result<Vec<LoanDto>, String> {
    get_all_pages(&format!("/api/items/{id}/loans")).await
}

pub async fn return_loan(id: &str) -> Result<LoanDto, String> {
    post_json(&format!("/api/loans/{id}/return"), &serde_json::json!({})).await
}

pub async fn delete_loan(id: &str) -> Result<(), String> {
    delete_req(&format!("/api/loans/{id}")).await
}

// --- Inventories ---

pub async fn fetch_inventories() -> Result<Vec<InventoryDto>, String> {
    get_all_pages("/api/inventories").await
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

pub fn fetch_logs(
    filter: &HistoryFilter,
    page: usize,
    page_size: usize,
) -> impl Future<Output = Result<Page<LogDto>, String>> {
    let types = filter.types.iter().map(|value| ("type[]", Some(*value)));
    let classes = filter
        .classes
        .iter()
        .map(|value| ("objectClass[]", Some(*value)));
    let parameters: Vec<_> = types
        .chain(classes)
        .chain([("objectLabel", Some(filter.term.as_str()))])
        .collect();
    get_page(url_with("/api/logs", &parameters), page, page_size)
}

// --- Public / Internal Shared Views ---

pub async fn fetch_shared_profile(username: &str) -> Result<SharedProfileDto, String> {
    get_json(&format!("/api/shared/{username}")).await
}

pub async fn fetch_shared_features(username: &str) -> Result<SharedFeaturesDto, String> {
    get_json(&format!("/api/shared/{username}/features")).await
}

pub async fn fetch_shared_headings(username: &str) -> Result<SharedHeadingsDto, String> {
    get_json(&format!("/api/shared/{username}/headings")).await
}

/// The outermost collections with the numbers of what is below them.
pub async fn fetch_shared_collections(username: &str) -> Result<Vec<CollectionDto>, String> {
    get_json(&format!("/api/shared/{username}/collections")).await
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

/// Searches the user's own entries, or the shared ones of `username`. With `section` it returns
/// only that page of that section.
pub async fn fetch_quick_search(
    username: Option<&str>,
    term: &str,
    search_in_data: Option<bool>,
    section: Option<(SearchSection, usize)>,
) -> Result<SearchResultsDto, String> {
    let path = match username {
        Some(username) => format!("/api/shared/{username}/search"),
        None => "/api/search".to_string(),
    };
    let search_in_data = search_in_data.map(|flag| flag.to_string());
    let page = section.map(|(_, page)| page.to_string());
    let url = url_with(
        &path,
        &[
            ("term", Some(term)),
            ("searchInData", search_in_data.as_deref()),
            ("section", section.map(|(section, _)| section.as_str())),
            ("page", page.as_deref()),
            // Visitors are not told about loans
            ("withLoans", username.is_none().then_some("true")),
        ],
    );
    get_json(&url).await
}

pub async fn fetch_search_autocomplete(term: &str) -> Result<AutocompleteResultDto, String> {
    get_json(&url_with(
        "/api/search/autocomplete",
        &[("term", Some(term))],
    ))
    .await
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
    post_json("/api/advanced-searches/execute?withLoans=true", payload).await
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

pub async fn logout() -> Result<(), String> {
    send(Request::post("/api/auth/logout").build()).await?;
    Ok(())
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

    post_form(
        &format!("/api/collections/{collection_id}/imports/upload"),
        form,
    )
    .await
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
    get_json(&url_with("/api/scrapers", &[("type", scraper_type)])).await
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

    post_form("/api/scrapers/import", form).await
}

/// Address of the file for another installation. The server names it.
pub fn scraper_file_url(id: &str) -> String {
    format!("/api/scrapers/{id}/export")
}

pub async fn scrape_url(
    scraper_id: &str,
    payload: &ScrapeRequest,
) -> Result<ScrapeResultDto, String> {
    post_json(&format!("/api/scrapers/{scraper_id}/scrape"), payload).await
}

/// Scrapes a file. The address in `options` is not used.
pub async fn scrape_file(
    scraper_id: &str,
    file: &File,
    options: &ScrapeRequest,
) -> Result<ScrapeResultDto, String> {
    let form = FormData::new().map_err(|_| "Failed to create FormData".to_string())?;
    form.append_with_blob_and_filename("file", file, &file.name())
        .map_err(|_| "Failed to append file".to_string())?;
    // Always sent: without the ids the server scrapes all fields
    let path_ids = serde_json::to_string(options.data_path_ids.as_deref().unwrap_or_default())
        .map_err(|err| format!("Serialization error: {err}"))?;
    let flag = |value: Option<bool>| value.unwrap_or(false).to_string();
    for (name, value) in [
        ("scrapName", flag(options.scrap_name)),
        ("scrapImage", flag(options.scrap_image)),
        ("scrapPrice", flag(options.scrap_price)),
        ("downloadImage", flag(options.download_image)),
        ("dataPathIds", path_ids),
    ] {
        form.append_with_str(name, &value)
            .map_err(|_| format!("Failed to append {name}"))?;
    }

    post_form(&format!("/api/scrapers/{scraper_id}/scrape"), form).await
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
    upload_file("/api/me/avatar", "file", file).await
}

pub async fn delete_me_avatar() -> Result<MeDto, String> {
    delete_json("/api/me/avatar").await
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
    upload_file("/api/admin/configuration/logo", "file", file).await
}

pub async fn delete_admin_logo() -> Result<AdminConfigurationDto, String> {
    delete_json("/api/admin/configuration/logo").await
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

/// Trusts the key of the SSH server that `test_github_pages_connection` returned.
pub async fn confirm_github_pages_host_key(key: String) -> Result<GitHubPagesConfigDto, String> {
    put_json(
        "/api/exports/github-pages/host-key",
        &ConfirmGitHostKeyRequest { key },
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

async fn extract_error_message(resp: Response) -> String {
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
