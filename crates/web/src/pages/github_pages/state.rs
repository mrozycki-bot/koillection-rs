use std::collections::HashSet;

use koillection_shared::{
    AlbumDto, CollectionDto, GitHubPagesConfigDto, GitHubPagesVisibilityCheckRequest,
    GitHubPagesVisibilityCheckResponse, VisibilityWarningItemDto, WishlistDto,
};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use crate::api;
use crate::components::confirm_dialog::ConfirmRequest;
use crate::components::form_state::list_or_warning;
use crate::components::host_key_card::UnconfirmedHostKey;

/// Everything that the parts of the page show and change.
#[derive(Clone)]
pub struct PageState {
    pub loading: UseStateHandle<bool>,
    pub load_error: UseStateHandle<Option<String>>,
    pub load_attempt: UseStateHandle<u32>,
    pub load_warnings: UseStateHandle<Vec<String>>,
    pub saving: UseStateHandle<bool>,
    pub testing: UseStateHandle<bool>,
    pub triggering: UseStateHandle<bool>,
    pub generating_key: UseStateHandle<bool>,
    pub confirm: UseStateHandle<Option<ConfirmRequest>>,
    pub error: UseStateHandle<Option<String>>,
    pub notice: UseStateHandle<Option<String>>,
    pub config: UseStateHandle<Option<GitHubPagesConfigDto>>,
    pub collections: UseStateHandle<Vec<CollectionDto>>,
    pub wishlists: UseStateHandle<Vec<WishlistDto>>,
    pub albums: UseStateHandle<Vec<AlbumDto>>,
    pub enabled: UseStateHandle<bool>,
    pub repo_url: UseStateHandle<String>,
    pub branch: UseStateHandle<String>,
    pub target_subdir: UseStateHandle<String>,
    pub auth_method: UseStateHandle<String>,
    pub pat_token: UseStateHandle<String>,
    pub clear_pat: UseStateHandle<bool>,
    pub ssh_private_key: UseStateHandle<String>,
    pub clear_ssh: UseStateHandle<bool>,
    pub ssh_public_key: UseStateHandle<Option<String>>,
    pub site_title: UseStateHandle<String>,
    pub custom_domain: UseStateHandle<String>,
    pub selected_collections: UseStateHandle<HashSet<String>>,
    pub selected_wishlists: UseStateHandle<HashSet<String>>,
    pub selected_albums: UseStateHandle<HashSet<String>>,
    pub respect_public_only: UseStateHandle<bool>,
    pub image_mode: UseStateHandle<String>,
    pub interactive_js: UseStateHandle<bool>,
    pub debounce_seconds: UseStateHandle<i32>,
    pub max_file_size: UseStateHandle<String>,
    pub vis_check: UseStateHandle<Option<GitHubPagesVisibilityCheckResponse>>,
    pub pending_confirm_warnings: UseStateHandle<Option<Vec<VisibilityWarningItemDto>>>,
    pub pending_confirm_msg: UseStateHandle<Option<String>>,
    pub pending_confirm_token: UseStateHandle<Option<String>>,
    pub host_key: UseStateHandle<Option<UnconfirmedHostKey>>,
}

#[hook]
pub fn use_page_state() -> PageState {
    let loading = use_state(|| true);
    let load_error = use_state(|| Option::<String>::None);
    let load_attempt = use_state(|| 0u32);
    let load_warnings = use_state(Vec::<String>::new);
    let saving = use_state(|| false);
    let testing = use_state(|| false);
    let triggering = use_state(|| false);
    let generating_key = use_state(|| false);
    let confirm = use_state(|| None::<ConfirmRequest>);

    let error = use_state(|| Option::<String>::None);
    let notice = use_state(|| Option::<String>::None);

    let config = use_state(|| Option::<GitHubPagesConfigDto>::None);
    let collections = use_state(Vec::<CollectionDto>::new);
    let wishlists = use_state(Vec::<WishlistDto>::new);
    let albums = use_state(Vec::<AlbumDto>::new);

    // Editable form state
    let enabled = use_state(|| false);
    let repo_url = use_state(String::new);
    let branch = use_state(|| "gh-pages".to_string());
    let target_subdir = use_state(String::new);
    let auth_method = use_state(|| "pat".to_string());
    let pat_token = use_state(String::new);
    let clear_pat = use_state(|| false);
    let ssh_private_key = use_state(String::new);
    let clear_ssh = use_state(|| false);
    let ssh_public_key = use_state(|| Option::<String>::None);
    let site_title = use_state(String::new);
    let custom_domain = use_state(String::new);
    let selected_collections = use_state(HashSet::<String>::new);
    let selected_wishlists = use_state(HashSet::<String>::new);
    let selected_albums = use_state(HashSet::<String>::new);
    let respect_public_only = use_state(|| true);
    let image_mode = use_state(|| "full".to_string());
    let interactive_js = use_state(|| true);
    let debounce_seconds = use_state(|| 30i32);
    let max_file_size = use_state(String::new);

    // Visibility check & confirmation state
    let vis_check = use_state(|| Option::<GitHubPagesVisibilityCheckResponse>::None);
    let pending_confirm_warnings = use_state(|| Option::<Vec<VisibilityWarningItemDto>>::None);
    let pending_confirm_msg = use_state(|| Option::<String>::None);
    let pending_confirm_token = use_state(|| Option::<String>::None);
    let host_key = use_state(|| Option::<UnconfirmedHostKey>::None);
    PageState {
        loading,
        load_error,
        load_attempt,
        load_warnings,
        saving,
        testing,
        triggering,
        generating_key,
        confirm,
        error,
        notice,
        config,
        collections,
        wishlists,
        albums,
        enabled,
        repo_url,
        branch,
        target_subdir,
        auth_method,
        pat_token,
        clear_pat,
        ssh_private_key,
        clear_ssh,
        ssh_public_key,
        site_title,
        custom_domain,
        selected_collections,
        selected_wishlists,
        selected_albums,
        respect_public_only,
        image_mode,
        interactive_js,
        debounce_seconds,
        max_file_size,
        vis_check,
        pending_confirm_warnings,
        pending_confirm_msg,
        pending_confirm_token,
        host_key,
    }
}

/// Loads everything when the page opens and after "Try again".
#[hook]
pub fn use_initial_load(state: &PageState) {
    let PageState {
        loading,
        load_error,
        load_attempt,
        load_warnings,
        config,
        collections,
        wishlists,
        albums,
        enabled,
        repo_url,
        branch,
        target_subdir,
        auth_method,
        ssh_public_key,
        site_title,
        custom_domain,
        selected_collections,
        selected_wishlists,
        selected_albums,
        respect_public_only,
        image_mode,
        interactive_js,
        debounce_seconds,
        max_file_size,
        vis_check,
        ..
    } = state.clone();

    let loading = loading.clone();
    let load_error = load_error.clone();
    let load_warnings = load_warnings.clone();
    let config = config.clone();
    let collections = collections.clone();
    let wishlists = wishlists.clone();
    let albums = albums.clone();
    let enabled = enabled.clone();
    let repo_url = repo_url.clone();
    let branch = branch.clone();
    let target_subdir = target_subdir.clone();
    let auth_method = auth_method.clone();
    let ssh_public_key = ssh_public_key.clone();
    let site_title = site_title.clone();
    let custom_domain = custom_domain.clone();
    let selected_collections = selected_collections.clone();
    let selected_wishlists = selected_wishlists.clone();
    let selected_albums = selected_albums.clone();
    let respect_public_only = respect_public_only.clone();
    let image_mode = image_mode.clone();
    let interactive_js = interactive_js.clone();
    let debounce_seconds = debounce_seconds.clone();
    let max_file_size = max_file_size.clone();
    let vis_check = vis_check.clone();

    use_effect_with(*load_attempt, move |_| {
        loading.set(true);
        load_error.set(None);
        spawn_local(async move {
            let (cfg_res, cols_res, wls_res, albs_res) = (
                api::fetch_github_pages_config().await,
                api::fetch_all_collections().await,
                api::fetch_all_wishlists().await,
                api::fetch_all_albums().await,
            );

            match cfg_res {
                Ok(cfg) => {
                    enabled.set(cfg.enabled);
                    repo_url.set(cfg.repo_url.clone());
                    branch.set(cfg.branch.clone());
                    target_subdir.set(cfg.target_subdir.clone());
                    auth_method.set(cfg.auth_method.clone());
                    ssh_public_key.set(cfg.ssh_public_key.clone());
                    site_title.set(cfg.site_title.clone());
                    custom_domain.set(cfg.custom_domain.clone().unwrap_or_default());
                    selected_collections.set(cfg.selected_collection_ids.iter().cloned().collect());
                    selected_wishlists.set(cfg.selected_wishlist_ids.iter().cloned().collect());
                    selected_albums.set(cfg.selected_album_ids.iter().cloned().collect());
                    respect_public_only.set(cfg.respect_public_visibility_only);
                    image_mode.set(cfg.image_mode.clone());
                    interactive_js.set(cfg.interactive_js);
                    debounce_seconds.set(cfg.debounce_seconds);
                    max_file_size.set(cfg.max_file_size_mib.to_string());

                    let check_req = GitHubPagesVisibilityCheckRequest {
                        selected_collection_ids: cfg.selected_collection_ids.clone(),
                        selected_wishlist_ids: cfg.selected_wishlist_ids.clone(),
                        selected_album_ids: cfg.selected_album_ids.clone(),
                        respect_public_visibility_only: cfg.respect_public_visibility_only,
                    };
                    if let Ok(vc) = api::check_github_pages_visibility(&check_req).await {
                        vis_check.set(Some(vc));
                    }

                    config.set(Some(cfg));
                }
                Err(e) => load_error.set(Some(e)),
            }

            // The selected ids stay as they are, also if their names are unknown
            let mut warnings = Vec::new();
            collections.set(list_or_warning(cols_res, "collections", &mut warnings));
            wishlists.set(list_or_warning(wls_res, "wishlists", &mut warnings));
            albums.set(list_or_warning(albs_res, "albums", &mut warnings));
            load_warnings.set(warnings);
            loading.set(false);
        });
        || ()
    });
}
