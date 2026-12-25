use std::collections::HashSet;

use gloo_timers::future::TimeoutFuture;
use koillection_shared::{
    AlbumDto, CollectionDto, Feature, GitHubPagesConfigDto, GitHubPagesVisibilityCheckRequest,
    GitHubPagesVisibilityCheckResponse, UpdateGitHubPagesConfigRequest, VisibilityWarningItemDto,
    WishlistDto, GITHUB_PAGES_MAX_FILE_SIZE_MIB_LIMIT, GITHUB_PAGES_MAX_SITE_SIZE,
    GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{Element, HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::features::IfFeature;
use crate::components::form_state::{
    list_or_warning, view_load_error, view_loading, view_warnings,
};
use crate::components::host_key_card::{HostKeyCard, UnconfirmedHostKey};
use crate::components::layout::AppLayout;
use crate::formats::use_formats;
use crate::logic::format::format_bytes;
use crate::logic::github_pages_labels::{sends_token_unencrypted, status_label, warning_label};
use crate::router::Route;

#[function_component(GitHubPagesExportPage)]
pub fn github_pages_export_page() -> Html {
    let formats = use_formats();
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
    let confirm_box = use_node_ref();
    {
        // The review button is at the top of the page, far from the confirmation box
        let confirm_box = confirm_box.clone();
        use_effect_with(pending_confirm_msg.is_some(), move |shown| {
            if let Some(el) = confirm_box.cast::<Element>().filter(|_| *shown) {
                el.scroll_into_view();
            }
        });
    }

    // Initial load
    {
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
                        selected_collections
                            .set(cfg.selected_collection_ids.iter().cloned().collect());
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

    // Helper to refresh visibility check when selection or public-only toggle changes
    let run_vis_check = {
        let vis_check = vis_check.clone();
        Callback::from(
            move |(cols, wls, albs, public_only): (
                HashSet<String>,
                HashSet<String>,
                HashSet<String>,
                bool,
            )| {
                let vis_check = vis_check.clone();
                spawn_local(async move {
                    let req = GitHubPagesVisibilityCheckRequest {
                        selected_collection_ids: cols.into_iter().collect(),
                        selected_wishlist_ids: wls.into_iter().collect(),
                        selected_album_ids: albs.into_iter().collect(),
                        respect_public_visibility_only: public_only,
                    };
                    if let Ok(res) = api::check_github_pages_visibility(&req).await {
                        vis_check.set(Some(res));
                    }
                });
            },
        )
    };

    // Save handler
    let on_save = {
        let saving = saving.clone();
        let error = error.clone();
        let notice = notice.clone();
        let config = config.clone();
        let enabled = enabled.clone();
        let repo_url = repo_url.clone();
        let branch = branch.clone();
        let target_subdir = target_subdir.clone();
        let auth_method = auth_method.clone();
        let pat_token = pat_token.clone();
        let clear_pat = clear_pat.clone();
        let ssh_private_key = ssh_private_key.clone();
        let clear_ssh = clear_ssh.clone();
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
        let pending_confirm_warnings = pending_confirm_warnings.clone();
        let pending_confirm_msg = pending_confirm_msg.clone();
        let host_key = host_key.clone();

        Callback::from(move |ev: SubmitEvent| {
            ev.prevent_default();
            let Ok(max_file_size_mib) = max_file_size.trim().parse::<i32>() else {
                error.set(Some(
                    "The maximum file size must be a whole number.".to_string(),
                ));
                return;
            };
            saving.set(true);
            error.set(None);
            notice.set(None);
            pending_confirm_warnings.set(None);
            pending_confirm_msg.set(None);
            host_key.set(None);

            let pat_opt = if *clear_pat {
                Some(String::new())
            } else if !pat_token.trim().is_empty() {
                Some((*pat_token).clone())
            } else {
                None
            };

            let ssh_opt = if *clear_ssh {
                Some(String::new())
            } else if !ssh_private_key.trim().is_empty() {
                Some((*ssh_private_key).clone())
            } else {
                None
            };

            let req = UpdateGitHubPagesConfigRequest {
                enabled: *enabled,
                repo_url: (*repo_url).clone(),
                branch: (*branch).clone(),
                target_subdir: (*target_subdir).clone(),
                auth_method: (*auth_method).clone(),
                pat_token: pat_opt,
                ssh_private_key: ssh_opt,
                site_title: (*site_title).clone(),
                custom_domain: if custom_domain.trim().is_empty() {
                    None
                } else {
                    Some((*custom_domain).clone())
                },
                selected_collection_ids: selected_collections.iter().cloned().collect(),
                selected_wishlist_ids: selected_wishlists.iter().cloned().collect(),
                selected_album_ids: selected_albums.iter().cloned().collect(),
                respect_public_visibility_only: *respect_public_only,
                image_mode: (*image_mode).clone(),
                interactive_js: *interactive_js,
                debounce_seconds: *debounce_seconds,
                max_file_size_mib: Some(max_file_size_mib),
            };

            let saving = saving.clone();
            let error = error.clone();
            let notice = notice.clone();
            let config = config.clone();
            let pat_token = pat_token.clone();
            let clear_pat = clear_pat.clone();
            let ssh_private_key = ssh_private_key.clone();
            let clear_ssh = clear_ssh.clone();
            let ssh_public_key = ssh_public_key.clone();

            spawn_local(async move {
                match api::update_github_pages_config(&req).await {
                    Ok(updated) => {
                        ssh_public_key.set(updated.ssh_public_key.clone());
                        config.set(Some(updated));
                        pat_token.set(String::new());
                        clear_pat.set(false);
                        ssh_private_key.set(String::new());
                        clear_ssh.set(false);
                        notice.set(Some("GitHub Pages configuration saved.".to_string()));
                    }
                    Err(e) => error.set(Some(e)),
                }
                saving.set(false);
            });
        })
    };

    // Generate SSH keypair handler
    let generate_ssh_key = {
        let generating_key = generating_key.clone();
        let error = error.clone();
        let notice = notice.clone();
        let auth_method = auth_method.clone();
        let ssh_public_key = ssh_public_key.clone();
        let config = config.clone();

        move || {
            let generating_key = generating_key.clone();
            let error = error.clone();
            let notice = notice.clone();
            let auth_method = auth_method.clone();
            let ssh_public_key = ssh_public_key.clone();
            let config = config.clone();

            async move {
                generating_key.set(true);
                error.set(None);
                notice.set(None);
                let result = api::generate_github_pages_ssh_key().await;
                if let Ok(ref resp) = result {
                    auth_method.set("ssh".to_string());
                    ssh_public_key.set(Some(resp.ssh_public_key.clone()));
                    if let Ok(cfg) = api::fetch_github_pages_config().await {
                        config.set(Some(cfg));
                    }
                    notice.set(Some(
                        "New Ed25519 SSH deploy key generated. Add the public key below to your GitHub repository Deploy Keys with write access."
                            .to_string(),
                    ));
                }
                generating_key.set(false);
                result.map(|_| ())
            }
        }
    };
    let on_generate_ssh_key = {
        let error = error.clone();
        let config = config.clone();
        let ssh_public_key = ssh_public_key.clone();
        let confirm = confirm.clone();

        Callback::from(move |_: MouseEvent| {
            // Ask also if the configuration could not be loaded, because there may be a key
            let may_have_key =
                ssh_public_key.is_some() || config.as_ref().is_none_or(|c| c.has_ssh_private_key);
            if may_have_key {
                confirm.set(Some(ConfirmRequest::new(
                    "Replace the existing SSH deploy key?",
                    "The current key is deleted. Exports over SSH fail until you add the new public key to the GitHub repository.",
                    "Replace Key",
                    generate_ssh_key.clone(),
                )));
                return;
            }
            let error = error.clone();
            let generated = generate_ssh_key();
            spawn_local(async move {
                if let Err(err) = generated.await {
                    error.set(Some(err));
                }
            });
        })
    };

    // Test connection handler
    let test_connection = {
        let testing = testing.clone();
        let error = error.clone();
        let notice = notice.clone();
        let host_key = host_key.clone();

        Callback::from(move |()| {
            testing.set(true);
            error.set(None);
            notice.set(None);
            host_key.set(None);

            let testing = testing.clone();
            let error = error.clone();
            let notice = notice.clone();
            let host_key = host_key.clone();

            spawn_local(async move {
                match api::test_github_pages_connection().await {
                    Ok(resp) if resp.ok => notice.set(Some(resp.message)),
                    Ok(resp) => match resp.host_key {
                        Some(key) => host_key.set(Some(UnconfirmedHostKey {
                            message: resp.message,
                            key,
                            previous_fingerprint: resp.previous_fingerprint,
                        })),
                        None => error.set(Some(resp.message)),
                    },
                    Err(e) => error.set(Some(e)),
                }
                testing.set(false);
            });
        })
    };
    let on_test_connection = {
        let test_connection = test_connection.clone();
        Callback::from(move |_: MouseEvent| test_connection.emit(()))
    };

    // Trusts exactly the key that is shown, and then tests the login
    let on_confirm_host_key = {
        let testing = testing.clone();
        let error = error.clone();
        let config = config.clone();
        let host_key = host_key.clone();

        Callback::from(move |_: MouseEvent| {
            let Some(shown) = (*host_key).clone() else {
                return;
            };
            testing.set(true);
            error.set(None);

            let testing = testing.clone();
            let error = error.clone();
            let config = config.clone();
            let host_key = host_key.clone();
            let test_connection = test_connection.clone();

            spawn_local(async move {
                match api::confirm_github_pages_host_key(shown.key.key).await {
                    Ok(updated) => {
                        config.set(Some(updated));
                        test_connection.emit(());
                    }
                    Err(e) => {
                        host_key.set(None);
                        error.set(Some(e));
                        testing.set(false);
                    }
                }
            });
        })
    };
    let on_cancel_host_key = {
        let host_key = host_key.clone();
        Callback::from(move |_: MouseEvent| host_key.set(None))
    };

    // Trigger manual export handler (optionally confirming non-public content)
    let trigger_export = {
        let triggering = triggering.clone();
        let error = error.clone();
        let notice = notice.clone();
        let config = config.clone();
        let pending_confirm_warnings = pending_confirm_warnings.clone();
        let pending_confirm_msg = pending_confirm_msg.clone();
        let pending_confirm_token = pending_confirm_token.clone();

        Callback::from(move |allow_non_public: bool| {
            triggering.set(true);
            error.set(None);
            notice.set(None);

            let triggering = triggering.clone();
            let error = error.clone();
            let notice = notice.clone();
            let config = config.clone();
            let pending_confirm_warnings = pending_confirm_warnings.clone();
            let pending_confirm_msg = pending_confirm_msg.clone();
            let pending_confirm_token = pending_confirm_token.clone();
            // Confirm only the list that was shown
            let token = (*pending_confirm_token)
                .clone()
                .filter(|_| allow_non_public);
            let previous_export_at = config.as_ref().and_then(|c| c.last_export_at.clone());

            spawn_local(async move {
                match api::trigger_github_pages_export(allow_non_public, token).await {
                    Ok(resp) if resp.requires_confirmation => {
                        pending_confirm_msg.set(Some(resp.message));
                        pending_confirm_warnings.set(Some(resp.warnings));
                        pending_confirm_token.set(resp.confirmation_token);
                    }
                    Ok(resp) if resp.ok => {
                        pending_confirm_warnings.set(None);
                        pending_confirm_msg.set(None);
                        notice.set(Some(resp.message));
                        // Poll until this run has finished. The worker starts it with a short delay, so
                        // an unchanged finish time means the status still describes the previous run.
                        for _ in 0..8 {
                            TimeoutFuture::new(1500).await;
                            if let Ok(cfg) = api::fetch_github_pages_config().await {
                                let still_running = cfg.last_export_status.as_deref()
                                    == Some("running")
                                    || cfg.last_export_at == previous_export_at;
                                config.set(Some(cfg));
                                if !still_running {
                                    break;
                                }
                            }
                        }
                    }
                    Ok(resp) => error.set(Some(resp.message)),
                    Err(e) => error.set(Some(e)),
                }
                triggering.set(false);
            });
        })
    };

    let on_trigger_click = {
        let trigger_export = trigger_export.clone();
        Callback::from(move |_: MouseEvent| trigger_export.emit(false))
    };

    let on_confirm_trigger_click = {
        let trigger_export = trigger_export.clone();
        Callback::from(move |_: MouseEvent| trigger_export.emit(true))
    };

    let on_refresh_status = {
        let config = config.clone();
        Callback::from(move |_: MouseEvent| {
            let config = config.clone();
            spawn_local(async move {
                if let Ok(cfg) = api::fetch_github_pages_config().await {
                    config.set(Some(cfg));
                }
            });
        })
    };

    let warning_total = vis_check
        .as_ref()
        .map(|vc| vc.non_public_root_count + vc.non_public_nested_count)
        .unwrap_or(0);
    let needs_confirmation = config.as_ref().is_some_and(|c| {
        c.last_export_status.as_deref() == Some(GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION)
            && !c.respect_public_visibility_only
    });
    let needs_host_key = config.as_ref().is_some_and(|c| c.needs_host_key);
    let git_available = config.as_ref().map(|c| c.git_available).unwrap_or(true);
    let has_pat_token = config.as_ref().map(|c| c.has_pat_token).unwrap_or(false);
    let has_ssh_key = config
        .as_ref()
        .map(|c| c.has_ssh_private_key)
        .unwrap_or(false);

    html! {
        <AppLayout title="Export to GitHub Pages">
            <div data-testid="github-pages-page">
                <div class="page-header">
                    <h2>{"Export to GitHub Pages"}</h2>
                    <div class="page-actions">
                        <Link<Route> to={Route::Tools} classes="btn btn-secondary">
                            {"Back to Tools"}
                        </Link<Route>>
                    </div>
                </div>

                <p class="text-muted" style="margin-bottom: 1.25rem;">
                    {"Automatically build and push selected collections, wishlists, and albums as a static HTML site to a GitHub repository so others can browse them without exposing your Koillection server."}
                </p>

                if !git_available {
                    <div class="alert-error" style="margin-bottom: 1rem;">
                        {"The git CLI binary was not found on the server PATH. Install git (and openssh-client for SSH deploy keys) to enable pushing to GitHub."}
                    </div>
                }

                if let Some(ref err) = *error {
                    <div class="alert-error" style="margin-bottom: 1rem;">{ err }</div>
                }
                if let Some(ref msg) = *notice {
                    <div class="alert-success" style="margin-bottom: 1rem; padding: 0.75rem 1rem; border-radius: 6px; background: #ecfdf5; color: #065f46; border: 1px solid #a7f3d0;">
                        { msg }
                    </div>
                }

                if needs_confirmation && pending_confirm_msg.is_none() {
                    <div
                        data-testid="gh-needs-confirmation"
                        style="margin-bottom: 1rem; padding: 0.85rem 1rem; border-radius: 6px; background: #fffbeb; color: #92400e; border: 1px solid #f59e0b;"
                    >
                        <strong>{"The last export was stopped and needs your confirmation. "}</strong>
                        {"It contains non-public content you have not confirmed, so nothing was published. See the details under Export Status."}
                        <div class="page-actions" style="margin-top: 0.6rem;">
                            <button
                                type="button"
                                class="btn btn-primary btn-sm"
                                disabled={*triggering || !git_available}
                                onclick={on_trigger_click.clone()}
                                data-testid="gh-review-non-public-btn"
                            >
                                {"Review Non-Public Content"}
                            </button>
                        </div>
                    </div>
                }

                if let Some(ref unconfirmed) = *host_key {
                    <HostKeyCard
                        unconfirmed={unconfirmed.clone()}
                        busy={*testing}
                        on_confirm={on_confirm_host_key}
                        on_cancel={on_cancel_host_key}
                    />
                } else if needs_host_key {
                    <div
                        data-testid="gh-needs-host-key"
                        style="margin-bottom: 1rem; padding: 0.85rem 1rem; border-radius: 6px; background: #fffbeb; color: #92400e; border: 1px solid #f59e0b;"
                    >
                        <strong>{"Exports wait until you confirm the key of your git server. "}</strong>
                        {"The key proves that Koillection sends your export to the right server. Without your confirmation, nothing is published."}
                        <div class="page-actions" style="margin-top: 0.6rem;">
                            <button
                                type="button"
                                class="btn btn-primary btn-sm"
                                disabled={*testing || !git_available}
                                onclick={on_test_connection.clone()}
                                data-testid="gh-check-host-key-btn"
                            >
                                { if *testing { "Checking..." } else { "Check the Server's Key" } }
                            </button>
                        </div>
                    </div>
                }

                if *loading {
                    { view_loading() }
                } else if let Some(ref err) = *load_error {
                    { view_load_error(err, {
                        let load_attempt = load_attempt.clone();
                        Callback::from(move |_: MouseEvent| load_attempt.set(*load_attempt + 1))
                    }) }
                } else {
                    { view_warnings(&load_warnings) }
                    <form onsubmit={on_save} data-testid="gh-pages-form">
                        // 1. Repository & Authentication
                        <section class="card" style="margin-bottom: 1.5rem;">
                            <h3>{"Repository & Authentication"}</h3>

                            <div class="form-group" style="margin-top: 1rem;">
                                <label style="display:flex;align-items:center;gap:0.5rem;cursor:pointer;">
                                    <input
                                        type="checkbox"
                                        checked={*enabled}
                                        data-testid="gh-pages-enabled"
                                        onchange={
                                            let enabled = enabled.clone();
                                            Callback::from(move |ev: Event| {
                                                let input: HtmlInputElement = ev.target_unchecked_into();
                                                enabled.set(input.checked());
                                            })
                                        }
                                    />
                                    <strong>{"Enable automated export on change"}</strong>
                                </label>
                                <small class="text-muted">
                                    {"When enabled, changes to your collections, items, wishlists, or albums will automatically rebuild and push the static site after the debounce delay."}
                                </small>
                            </div>

                            <div class="form-group">
                                <label for="gh-repo-url">{"GitHub Repository URL"}</label>
                                <input
                                    id="gh-repo-url"
                                    type="text"
                                    class="form-control"
                                    placeholder="https://github.com/username/my-collection.git or git@github.com:username/my-collection.git"
                                    value={(*repo_url).clone()}
                                    oninput={
                                        let repo_url = repo_url.clone();
                                        Callback::from(move |ev: InputEvent| {
                                            let input: HtmlInputElement = ev.target_unchecked_into();
                                            repo_url.set(input.value());
                                        })
                                    }
                                />
                                if sends_token_unencrypted(&repo_url, &auth_method) {
                                    <div class="alert-warning" data-testid="gh-unencrypted-token">
                                        {"This address starts with http://, so your access token is sent unencrypted and others on the network can read it. Use https:// or an SSH key if the server supports it. Such addresses work only for local servers that an admin has allowed."}
                                    </div>
                                }
                            </div>

                            <div style="display:grid;grid-template-columns:repeat(auto-fit, minmax(200px, 1fr));gap:1rem;">
                                <div class="form-group">
                                    <label for="gh-branch">{"Target Branch"}</label>
                                    <input
                                        id="gh-branch"
                                        type="text"
                                        class="form-control"
                                        placeholder="gh-pages"
                                        value={(*branch).clone()}
                                        oninput={
                                            let branch = branch.clone();
                                            Callback::from(move |ev: InputEvent| {
                                                let input: HtmlInputElement = ev.target_unchecked_into();
                                                branch.set(input.value());
                                            })
                                        }
                                    />
                                </div>

                                <div class="form-group">
                                    <label for="gh-subdir">{"Target Subdirectory (optional)"}</label>
                                    <input
                                        id="gh-subdir"
                                        type="text"
                                        class="form-control"
                                        placeholder="Leave blank for repo root, or e.g. docs"
                                        value={(*target_subdir).clone()}
                                        oninput={
                                            let target_subdir = target_subdir.clone();
                                            Callback::from(move |ev: InputEvent| {
                                                let input: HtmlInputElement = ev.target_unchecked_into();
                                                target_subdir.set(input.value());
                                            })
                                        }
                                    />
                                    <small class="text-muted" data-testid="gh-existing-files-note">
                                        {"Files that are already in this folder stay, unless a file of the exported site has the same path: that one is overwritten. Exports delete only files that an earlier export created. If you change the folder or the branch, delete the site in the old place yourself."}
                                    </small>
                                </div>

                                <div class="form-group">
                                    <label for="gh-debounce">{"Auto-export Debounce (seconds)"}</label>
                                    <input
                                        id="gh-debounce"
                                        type="number"
                                        min="5"
                                        max="3600"
                                        class="form-control"
                                        value={debounce_seconds.to_string()}
                                        oninput={
                                            let debounce_seconds = debounce_seconds.clone();
                                            Callback::from(move |ev: InputEvent| {
                                                let input: HtmlInputElement = ev.target_unchecked_into();
                                                if let Ok(v) = input.value().parse::<i32>() {
                                                    debounce_seconds.set(v);
                                                }
                                            })
                                        }
                                    />
                                </div>
                            </div>

                            <div class="form-group">
                                <label for="gh-auth-method">{"Authentication Method"}</label>
                                <select
                                    id="gh-auth-method"
                                    class="form-control"
                                    value={(*auth_method).clone()}
                                    onchange={
                                        let auth_method = auth_method.clone();
                                        Callback::from(move |ev: Event| {
                                            let sel: HtmlSelectElement = ev.target_unchecked_into();
                                            auth_method.set(sel.value());
                                        })
                                    }
                                >
                                    <option value="pat" selected={*auth_method == "pat"}>
                                        {"Personal Access Token (PAT over HTTPS)"}
                                    </option>
                                    <option value="ssh" selected={*auth_method == "ssh"}>
                                        {"SSH Deploy Key"}
                                    </option>
                                </select>
                            </div>

                            if *auth_method == "pat" {
                                <div class="form-group">
                                    <label for="gh-pat">
                                        {"GitHub Personal Access Token (PAT) "}
                                        if has_pat_token && !*clear_pat {
                                            <span class="badge" style="margin-left:0.4rem;">{"Saved"}</span>
                                        }
                                    </label>
                                    <input
                                        id="gh-pat"
                                        type="password"
                                        class="form-control"
                                        placeholder={if has_pat_token { "Leave blank to keep existing token" } else { "github_pat_... or ghp_..." }}
                                        value={(*pat_token).clone()}
                                        oninput={
                                            let pat_token = pat_token.clone();
                                            let clear_pat = clear_pat.clone();
                                            Callback::from(move |ev: InputEvent| {
                                                let input: HtmlInputElement = ev.target_unchecked_into();
                                                pat_token.set(input.value());
                                                clear_pat.set(false);
                                            })
                                        }
                                    />
                                    if has_pat_token {
                                        <label style="display:inline-flex;align-items:center;gap:0.4rem;margin-top:0.35rem;font-size:0.85rem;">
                                            <input
                                                type="checkbox"
                                                checked={*clear_pat}
                                                onchange={
                                                    let clear_pat = clear_pat.clone();
                                                    Callback::from(move |ev: Event| {
                                                        let input: HtmlInputElement = ev.target_unchecked_into();
                                                        clear_pat.set(input.checked());
                                                    })
                                                }
                                            />
                                            {"Clear stored token on save"}
                                        </label>
                                    }
                                    <div style="margin-top:0.4rem;">
                                        <small class="text-muted">
                                            <strong>{"Required permissions: "}</strong>
                                            {"Fine-grained PAT (recommended): "}
                                            <code>{"Contents: Read and write"}</code>
                                            {" on the target repository (Metadata: Read-only is added automatically). Classic PAT: "}
                                            <code>{"public_repo"}</code>
                                            {" (public repo) or "}
                                            <code>{"repo"}</code>
                                            {" (private repo). Stored encrypted at rest."}
                                        </small>
                                        <details style="margin-top:0.5rem;font-size:0.85rem;">
                                            <summary style="cursor:pointer;font-weight:500;">
                                                {"How to generate a GitHub Personal Access Token"}
                                            </summary>
                                            <ol style="margin:0.5rem 0 0 1.25rem;padding:0;line-height:1.5;">
                                                <li>{"On GitHub, open "}<strong>{"Settings → Developer settings → Personal access tokens → Fine-grained tokens"}</strong>{" and click "}<strong>{"Generate new token"}</strong>{"."}</li>
                                                <li>{"Enter a token name (e.g. "}<code>{"Koillection Pages Export"}</code>{") and select an expiration."}</li>
                                                <li>{"Under "}<strong>{"Repository access"}</strong>{", choose "}<strong>{"Only select repositories"}</strong>{" and select your target GitHub Pages repository."}</li>
                                                <li>{"Expand "}<strong>{"Repository permissions"}</strong>{", locate "}<strong>{"Contents"}</strong>{", and set it to "}<strong>{"Read and write"}</strong>{" (no other permissions such as Administration or Pages are needed)."}</li>
                                                <li>{"Click "}<strong>{"Generate token"}</strong>{", paste the resulting "}<code>{"github_pat_..."}</code>{" token above, click "}<strong>{"Save Configuration"}</strong>{", and verify with "}<strong>{"Test Connection"}</strong>{"."}</li>
                                            </ol>
                                        </details>
                                    </div>
                                </div>
                            } else {
                                <div class="form-group">
                                    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:0.5rem;">
                                        <label>
                                            {"SSH Deploy Key "}
                                            if has_ssh_key && !*clear_ssh {
                                                <span class="badge" style="margin-left:0.4rem;">{"Configured"}</span>
                                            }
                                        </label>
                                        <button
                                            type="button"
                                            class="btn btn-secondary btn-sm"
                                            disabled={*generating_key}
                                            onclick={on_generate_ssh_key}
                                            data-testid="gh-generate-ssh-btn"
                                        >
                                            { if *generating_key { "Generating..." } else { "Generate SSH Deploy Keypair" } }
                                        </button>
                                    </div>

                                    if let Some(ref pub_key) = *ssh_public_key {
                                        <div style="margin-bottom:0.75rem;padding:0.75rem;border-radius:6px;background:var(--bg-secondary, #f3f4f6);border:1px solid var(--border-color, #d1d5db);">
                                            <div style="font-size:0.85rem;font-weight:600;margin-bottom:0.35rem;">
                                                {"Public Deploy Key (add to GitHub Repo -> Settings -> Deploy keys with 'Allow write access'):"}
                                            </div>
                                            <textarea
                                                readonly=true
                                                rows="2"
                                                class="form-control"
                                                data-testid="gh-ssh-public-key"
                                                style="font-family:monospace;font-size:0.8rem;"
                                                value={pub_key.clone()}
                                            />
                                        </div>
                                    }

                                    if let Some(key) = config.as_ref().and_then(|c| c.ssh_host_key.as_ref()) {
                                        <p data-testid="gh-confirmed-host-key" style="font-size:0.85rem;overflow-wrap:anywhere;">
                                            {"Confirmed key of "}<code>{ &key.server }</code>{": "}<code>{ &key.fingerprint }</code>
                                        </p>
                                    }

                                    <label for="gh-ssh-key" style="font-size:0.9rem;">{"Or paste an existing SSH Private Key (optional)"}</label>
                                    <textarea
                                        id="gh-ssh-key"
                                        rows="4"
                                        class="form-control"
                                        style="font-family:monospace;font-size:0.8rem;"
                                        placeholder={if has_ssh_key { "Leave blank to keep existing private key" } else { "-----BEGIN OPENSSH PRIVATE KEY-----\n..." }}
                                        value={(*ssh_private_key).clone()}
                                        oninput={
                                            let ssh_private_key = ssh_private_key.clone();
                                            let clear_ssh = clear_ssh.clone();
                                            Callback::from(move |ev: InputEvent| {
                                                let ta: HtmlTextAreaElement = ev.target_unchecked_into();
                                                ssh_private_key.set(ta.value());
                                                clear_ssh.set(false);
                                            })
                                        }
                                    />
                                    if has_ssh_key {
                                        <label style="display:inline-flex;align-items:center;gap:0.4rem;margin-top:0.35rem;font-size:0.85rem;">
                                            <input
                                                type="checkbox"
                                                checked={*clear_ssh}
                                                onchange={
                                                    let clear_ssh = clear_ssh.clone();
                                                    Callback::from(move |ev: Event| {
                                                        let input: HtmlInputElement = ev.target_unchecked_into();
                                                        clear_ssh.set(input.checked());
                                                    })
                                                }
                                            />
                                            {"Clear stored SSH key on save"}
                                        </label>
                                    }
                                </div>
                            }

                            <div class="page-actions" style="margin-top: 0.75rem;">
                                <button
                                    type="button"
                                    class="btn btn-secondary"
                                    disabled={*testing}
                                    onclick={on_test_connection}
                                    data-testid="gh-test-conn-btn"
                                >
                                    { if *testing { "Testing..." } else { "Test Saved Connection" } }
                                </button>
                            </div>
                        </section>

                        // 2. Content Selection & Visibility
                        <section class="card" style="margin-bottom: 1.5rem;">
                            <h3>{"Content to Export"}</h3>
                            <p class="text-muted" style="margin-bottom: 1rem;">
                                {"Select collections, wishlists, or albums to include. Selecting a parent automatically includes its nested sub-collections, items, wishes, and photos."}
                            </p>

                            <div class="form-group" style="margin-bottom: 1rem; padding: 0.75rem; border-radius: 6px; border: 1px solid var(--border-color, #e5e7eb);">
                                <label style="display:flex;align-items:center;gap:0.5rem;cursor:pointer;">
                                    <input
                                        type="checkbox"
                                        checked={*respect_public_only}
                                        data-testid="gh-respect-public-only"
                                        onchange={
                                            let respect_public_only = respect_public_only.clone();
                                            let selected_collections = selected_collections.clone();
                                            let selected_wishlists = selected_wishlists.clone();
                                            let selected_albums = selected_albums.clone();
                                            let run_vis_check = run_vis_check.clone();
                                            Callback::from(move |ev: Event| {
                                                let input: HtmlInputElement = ev.target_unchecked_into();
                                                let val = input.checked();
                                                respect_public_only.set(val);
                                                run_vis_check.emit((
                                                    (*selected_collections).clone(),
                                                    (*selected_wishlists).clone(),
                                                    (*selected_albums).clone(),
                                                    val,
                                                ));
                                            })
                                        }
                                    />
                                    <strong>{"Respect public visibility only"}</strong>
                                </label>
                                <small class="text-muted">
                                    {"When checked, any internal or private items, sub-collections, custom fields, tags, wishes, or photos are automatically skipped during export. When unchecked, you are asked to confirm non-public content before it is published, and automated exports stop until you confirm if new non-public content appears."}
                                </small>
                            </div>

                            // Non-public visibility warning banner
                            if let Some(ref vc) = *vis_check {
                                if vc.has_warnings {
                                    <div
                                        data-testid="gh-visibility-warning"
                                        style="margin-bottom: 1rem; padding: 0.85rem 1rem; border-radius: 6px; background: #fffbeb; color: #92400e; border: 1px solid #f59e0b;"
                                    >
                                        <strong>{"Visibility Warning: "}</strong>
                                        {
                                            if *respect_public_only {
                                                format!(
                                                    "{} selected root item(s) are not public (they will be skipped while 'Respect public visibility only' is enabled).",
                                                    vc.non_public_root_count
                                                )
                                            } else {
                                                format!(
                                                    "Your current selection includes {} non-public selected root(s) and {} non-public nested element(s) that will be published publicly to GitHub Pages unless you enable 'Respect public visibility only'.",
                                                    vc.non_public_root_count,
                                                    vc.non_public_nested_count
                                                )
                                            }
                                        }
                                        if !vc.warnings.is_empty() {
                                            <ul style="margin: 0.5rem 0 0 1.2rem; font-size: 0.88rem;">
                                                { for vc.warnings.iter().take(10).map(|w| {
                                                    html! {
                                                        <li>{ warning_label(w) }</li>
                                                    }
                                                }) }
                                                if warning_total > 10 {
                                                    <li>{ format!("...and {} more", warning_total - 10) }</li>
                                                }
                                            </ul>
                                        }
                                    </div>
                                }
                            }

                            <div style="display:grid;grid-template-columns:repeat(auto-fit, minmax(260px, 1fr));gap:1.25rem;">
                                // Collections list
                                <div>
                                    <h4>{ format!("Collections ({})", collections.len()) }</h4>
                                    if collections.is_empty() {
                                        <p class="text-muted">{"No collections found."}</p>
                                    } else {
                                        <div style="max-height:260px;overflow-y:auto;border:1px solid var(--border-color, #e5e7eb);border-radius:6px;padding:0.5rem;">
                                            { for collections.iter().map(|col| {
                                                let id = col.id.clone();
                                                let checked = selected_collections.contains(&id);
                                                let selected_collections = selected_collections.clone();
                                                let selected_wishlists = selected_wishlists.clone();
                                                let selected_albums = selected_albums.clone();
                                                let respect_public_only = respect_public_only.clone();
                                                let run_vis_check = run_vis_check.clone();
                                                let onchange = Callback::from(move |ev: Event| {
                                                    let input: HtmlInputElement = ev.target_unchecked_into();
                                                    let mut next = (*selected_collections).clone();
                                                    if input.checked() {
                                                        next.insert(id.clone());
                                                    } else {
                                                        next.remove(&id);
                                                    }
                                                    run_vis_check.emit((
                                                        next.clone(),
                                                        (*selected_wishlists).clone(),
                                                        (*selected_albums).clone(),
                                                        *respect_public_only,
                                                    ));
                                                    selected_collections.set(next);
                                                });
                                                html! {
                                                    <label style="display:flex;align-items:center;justify-content:space-between;gap:0.5rem;padding:0.3rem 0.25rem;cursor:pointer;">
                                                        <span style="display:flex;align-items:center;gap:0.45rem;">
                                                            <input type="checkbox" {checked} {onchange} />
                                                            <span>{ &col.title }</span>
                                                        </span>
                                                        <span class="badge" style={visibility_badge_style(&col.final_visibility)}>
                                                            { &col.final_visibility }
                                                        </span>
                                                    </label>
                                                }
                                            }) }
                                        </div>
                                    }
                                </div>

                                // Wishlists list
                                <IfFeature feature={Feature::Wishlists}>
                                    <div data-testid="github-pages-wishlists">
                                        <h4>{ format!("Wishlists ({})", wishlists.len()) }</h4>
                                        if wishlists.is_empty() {
                                            <p class="text-muted">{"No wishlists found."}</p>
                                        } else {
                                            <div style="max-height:260px;overflow-y:auto;border:1px solid var(--border-color, #e5e7eb);border-radius:6px;padding:0.5rem;">
                                                { for wishlists.iter().map(|wl| {
                                                    let id = wl.id.clone();
                                                    let checked = selected_wishlists.contains(&id);
                                                    let selected_collections = selected_collections.clone();
                                                    let selected_wishlists = selected_wishlists.clone();
                                                    let selected_albums = selected_albums.clone();
                                                    let respect_public_only = respect_public_only.clone();
                                                    let run_vis_check = run_vis_check.clone();
                                                    let onchange = Callback::from(move |ev: Event| {
                                                        let input: HtmlInputElement = ev.target_unchecked_into();
                                                        let mut next = (*selected_wishlists).clone();
                                                        if input.checked() {
                                                            next.insert(id.clone());
                                                        } else {
                                                            next.remove(&id);
                                                        }
                                                        run_vis_check.emit((
                                                            (*selected_collections).clone(),
                                                            next.clone(),
                                                            (*selected_albums).clone(),
                                                            *respect_public_only,
                                                        ));
                                                        selected_wishlists.set(next);
                                                    });
                                                    html! {
                                                        <label style="display:flex;align-items:center;justify-content:space-between;gap:0.5rem;padding:0.3rem 0.25rem;cursor:pointer;">
                                                            <span style="display:flex;align-items:center;gap:0.45rem;">
                                                                <input type="checkbox" {checked} {onchange} />
                                                                <span>{ &wl.name }</span>
                                                            </span>
                                                            <span class="badge" style={visibility_badge_style(&wl.final_visibility)}>
                                                                { &wl.final_visibility }
                                                            </span>
                                                        </label>
                                                    }
                                                }) }
                                            </div>
                                        }
                                    </div>
                                </IfFeature>

                                // Albums list
                                <IfFeature feature={Feature::Albums}>
                                    <div data-testid="github-pages-albums">
                                        <h4>{ format!("Albums ({})", albums.len()) }</h4>
                                        if albums.is_empty() {
                                            <p class="text-muted">{"No albums found."}</p>
                                        } else {
                                            <div style="max-height:260px;overflow-y:auto;border:1px solid var(--border-color, #e5e7eb);border-radius:6px;padding:0.5rem;">
                                                { for albums.iter().map(|alb| {
                                                    let id = alb.id.clone();
                                                    let checked = selected_albums.contains(&id);
                                                    let selected_collections = selected_collections.clone();
                                                    let selected_wishlists = selected_wishlists.clone();
                                                    let selected_albums = selected_albums.clone();
                                                    let respect_public_only = respect_public_only.clone();
                                                    let run_vis_check = run_vis_check.clone();
                                                    let onchange = Callback::from(move |ev: Event| {
                                                        let input: HtmlInputElement = ev.target_unchecked_into();
                                                        let mut next = (*selected_albums).clone();
                                                        if input.checked() {
                                                            next.insert(id.clone());
                                                        } else {
                                                            next.remove(&id);
                                                        }
                                                        run_vis_check.emit((
                                                            (*selected_collections).clone(),
                                                            (*selected_wishlists).clone(),
                                                            next.clone(),
                                                            *respect_public_only,
                                                        ));
                                                        selected_albums.set(next);
                                                    });
                                                    html! {
                                                        <label style="display:flex;align-items:center;justify-content:space-between;gap:0.5rem;padding:0.3rem 0.25rem;cursor:pointer;">
                                                            <span style="display:flex;align-items:center;gap:0.45rem;">
                                                                <input type="checkbox" {checked} {onchange} />
                                                                <span>{ &alb.title }</span>
                                                            </span>
                                                            <span class="badge" style={visibility_badge_style(&alb.final_visibility)}>
                                                                { &alb.final_visibility }
                                                            </span>
                                                        </label>
                                                    }
                                                }) }
                                            </div>
                                        }
                                    </div>
                                </IfFeature>
                            </div>
                        </section>

                        // 3. Static Site Output Options
                        <section class="card" style="margin-bottom: 1.5rem;">
                            <h3>{"Static Site Output Options"}</h3>

                            <div style="display:grid;grid-template-columns:repeat(auto-fit, minmax(240px, 1fr));gap:1rem;margin-top:1rem;">
                                <div class="form-group">
                                    <label for="gh-site-title">{"Site Title (optional)"}</label>
                                    <input
                                        id="gh-site-title"
                                        type="text"
                                        class="form-control"
                                        placeholder="Defaults to '<username>'s Collection'"
                                        value={(*site_title).clone()}
                                        oninput={
                                            let site_title = site_title.clone();
                                            Callback::from(move |ev: InputEvent| {
                                                let input: HtmlInputElement = ev.target_unchecked_into();
                                                site_title.set(input.value());
                                            })
                                        }
                                    />
                                </div>

                                <div class="form-group">
                                    <label for="gh-custom-domain">{"Custom Domain / CNAME (optional)"}</label>
                                    <input
                                        id="gh-custom-domain"
                                        type="text"
                                        class="form-control"
                                        placeholder="e.g. collection.example.com"
                                        value={(*custom_domain).clone()}
                                        oninput={
                                            let custom_domain = custom_domain.clone();
                                            Callback::from(move |ev: InputEvent| {
                                                let input: HtmlInputElement = ev.target_unchecked_into();
                                                custom_domain.set(input.value());
                                            })
                                        }
                                    />
                                </div>

                                <div class="form-group">
                                    <label for="gh-image-mode">{"Image Handling"}</label>
                                    <select
                                        id="gh-image-mode"
                                        class="form-control"
                                        value={(*image_mode).clone()}
                                        onchange={
                                            let image_mode = image_mode.clone();
                                            Callback::from(move |ev: Event| {
                                                let sel: HtmlSelectElement = ev.target_unchecked_into();
                                                image_mode.set(sel.value());
                                            })
                                        }
                                    >
                                        <option value="full" selected={*image_mode == "full"}>
                                            {"Thumbnails + Full Images"}
                                        </option>
                                        <option value="thumbnails_only" selected={*image_mode == "thumbnails_only"}>
                                            {"Thumbnails Only (smaller repository)"}
                                        </option>
                                    </select>
                                    <small class="text-muted" data-testid="gh-metadata-note">
                                        {"Metadata such as the GPS position and the camera model is removed from published images and videos. Those from which it cannot be removed are left out and listed in the export status. Other attachments, such as PDF, Office and audio files, are published unchanged. Files from earlier exports stay in the git history of the repository, with their metadata."}
                                    </small>
                                </div>

                                <div class="form-group">
                                    <label for="gh-max-file-size">{"Maximum File Size (MiB)"}</label>
                                    <input
                                        id="gh-max-file-size"
                                        type="number"
                                        min="1"
                                        max={GITHUB_PAGES_MAX_FILE_SIZE_MIB_LIMIT.to_string()}
                                        required=true
                                        class="form-control"
                                        value={(*max_file_size).clone()}
                                        oninput={
                                            let max_file_size = max_file_size.clone();
                                            Callback::from(move |ev: InputEvent| {
                                                let input: HtmlInputElement = ev.target_unchecked_into();
                                                max_file_size.set(input.value());
                                            })
                                        }
                                    />
                                    <small class="text-muted" data-testid="gh-max-file-size-note">
                                        {"Larger images, videos and other files are left out and listed in the export status. GitHub refuses files over 100 MiB. Other git servers may allow more."}
                                    </small>
                                </div>

                                <div class="form-group">
                                    <label for="gh-interactivity">{"Site Interactivity"}</label>
                                    <select
                                        id="gh-interactivity"
                                        class="form-control"
                                        value={if *interactive_js { "js" } else { "nojs" }}
                                        onchange={
                                            let interactive_js = interactive_js.clone();
                                            Callback::from(move |ev: Event| {
                                                let sel: HtmlSelectElement = ev.target_unchecked_into();
                                                interactive_js.set(sel.value() == "js");
                                            })
                                        }
                                    >
                                        <option value="js" selected={*interactive_js}>
                                            {"HTML/CSS + Lightweight JS (search, tag filters, lightbox)"}
                                        </option>
                                        <option value="nojs" selected={!*interactive_js}>
                                            {"Pure HTML/CSS (zero JavaScript)"}
                                        </option>
                                    </select>
                                </div>
                            </div>
                        </section>

                        // Save & Manual Export Actions
                        <div class="page-actions" style="margin-bottom: 1.5rem;">
                            <button
                                type="submit"
                                class="btn btn-primary"
                                disabled={*saving}
                                data-testid="gh-save-btn"
                            >
                                { if *saving { "Saving..." } else { "Save Configuration" } }
                            </button>
                            <button
                                type="button"
                                class="btn btn-secondary"
                                disabled={*triggering || !git_available}
                                onclick={on_trigger_click}
                                data-testid="gh-export-now-btn"
                            >
                                { if *triggering { "Exporting..." } else { "Export Now" } }
                            </button>
                        </div>
                    </form>

                    // Confirmation banner if user clicked Export Now with non-public elements
                    if let Some(ref confirm_msg) = *pending_confirm_msg {
                        <div
                            ref={confirm_box.clone()}
                            class="card"
                            data-testid="gh-confirm-non-public"
                            style="margin-bottom: 1.5rem; border: 2px solid #f59e0b; background: #fffbeb; color: #92400e;"
                        >
                            <h4>{"Confirm Non-Public Export"}</h4>
                            <p>{ confirm_msg }</p>
                            <p>{"Your confirmation is remembered for these elements, so automated exports can publish them too."}</p>
                            if let Some(ref list) = *pending_confirm_warnings {
                                if !list.is_empty() {
                                    <ul style="margin: 0.5rem 0 1rem 0; padding-left: 1.2rem; font-size: 0.9rem; max-height: 260px; overflow-y: auto;">
                                        { for list.iter().map(|w| html! { <li>{ warning_label(w) }</li> }) }
                                    </ul>
                                }
                            }
                            <div class="page-actions">
                                <button
                                    type="button"
                                    class="btn btn-primary"
                                    disabled={*triggering}
                                    onclick={on_confirm_trigger_click}
                                    data-testid="gh-confirm-export-anyway-btn"
                                >
                                    {"Export Anyway"}
                                </button>
                                <button
                                    type="button"
                                    class="btn btn-secondary"
                                    onclick={
                                        let pending_confirm_warnings = pending_confirm_warnings.clone();
                                        let pending_confirm_msg = pending_confirm_msg.clone();
                                        Callback::from(move |_: MouseEvent| {
                                            pending_confirm_warnings.set(None);
                                            pending_confirm_msg.set(None);
                                        })
                                    }
                                >
                                    {"Cancel"}
                                </button>
                            </div>
                        </div>
                    }

                    // 4. Last Export Status
                    if let Some(ref cfg) = *config {
                        <section class="card" data-testid="gh-status-card">
                            <div style="display:flex;justify-content:space-between;align-items:center;">
                                <h3>{"Export Status"}</h3>
                                <button type="button" class="btn btn-secondary btn-sm" onclick={on_refresh_status}>
                                    {"Refresh"}
                                </button>
                            </div>
                            <dl style="margin-top: 0.75rem; display:grid; grid-template-columns: 160px 1fr; gap: 0.4rem 1rem;">
                                <dt class="text-muted">{"Status"}</dt>
                                <dd>
                                    <strong>{ status_label(cfg.last_export_status.as_deref()) }</strong>
                                </dd>
                                <dt class="text-muted">{"Last Export"}</dt>
                                <dd>{ formats.timestamp(cfg.last_export_at.as_deref().unwrap_or("—")) }</dd>
                                <dt class="text-muted">{"Commit SHA"}</dt>
                                <dd style="font-family:monospace;">
                                    { cfg.last_export_commit.as_deref().unwrap_or("—") }
                                </dd>
                                if let Some(ref stats) = cfg.last_export_stats {
                                    <dt class="text-muted">{"Exported Content"}</dt>
                                    <dd>
                                        { format!(
                                            "{} collections, {} items, {} wishlists, {} wishes, {} albums, {} photos ({} files written, {} non-public skipped)",
                                            stats.collections, stats.items, stats.wishlists, stats.wishes,
                                            stats.albums, stats.photos, stats.files_written, stats.skipped_non_public
                                        ) }
                                    </dd>
                                    if let Some(size) = stats.site_size {
                                        <dt class="text-muted">{"Site Size"}</dt>
                                        <dd data-testid="gh-site-size">
                                            { format_bytes(size) }
                                            if size > GITHUB_PAGES_MAX_SITE_SIZE {
                                                <div style="color:#b91c1c;" data-testid="gh-site-size-warning">
                                                    {"GitHub Pages does not publish sites over 1 GB (954 MiB), so the site may be missing or outdated there although the export succeeded. Other servers may allow more. To make the site smaller, lower the maximum file size, publish thumbnails only or select less content."}
                                                </div>
                                            }
                                        </dd>
                                    }
                                    if !stats.skipped_files.is_empty() {
                                        <dt class="text-muted">{"Skipped Files"}</dt>
                                        <dd data-testid="gh-skipped-files">
                                            {"These files were not published:"}
                                            <ul style="margin: 0.25rem 0 0; padding-left: 1.2rem; max-height: 260px; overflow-y: auto; overflow-wrap: anywhere;">
                                                { for stats.skipped_files.iter().map(|file| html! {
                                                    <li>{ format!("{}: {}", file.name, file.reason) }</li>
                                                }) }
                                            </ul>
                                        </dd>
                                    }
                                }
                                if let Some(ref err) = cfg.last_export_error {
                                    <dt class="text-muted">{"Last Error"}</dt>
                                    <dd style="color:#b91c1c;white-space:pre-wrap;">{ err }</dd>
                                }
                            </dl>
                        </section>
                    }
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

fn visibility_badge_style(vis: &str) -> &'static str {
    match vis {
        "public" => "background:#dcfce7;color:#166534;font-size:0.75rem;padding:0.1rem 0.45rem;border-radius:999px;",
        "internal" => "background:#fef3c7;color:#92400e;font-size:0.75rem;padding:0.1rem 0.45rem;border-radius:999px;",
        _ => "background:#fee2e2;color:#991b1b;font-size:0.75rem;padding:0.1rem 0.45rem;border-radius:999px;",
    }
}
