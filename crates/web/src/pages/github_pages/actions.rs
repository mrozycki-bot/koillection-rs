use std::collections::HashSet;

use gloo_timers::future::TimeoutFuture;
use koillection_shared::{GitHubPagesVisibilityCheckRequest, UpdateGitHubPagesConfigRequest};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use super::state::PageState;
use crate::api;
use crate::components::confirm_dialog::ConfirmRequest;
use crate::components::host_key_card::UnconfirmedHostKey;

/// Selected collections, wishlists and albums, and whether only public content is exported.
type Selection = (HashSet<String>, HashSet<String>, HashSet<String>, bool);

/// What the buttons and fields of the page do.
#[derive(Clone)]
pub struct Actions {
    pub run_vis_check: Callback<Selection>,
    pub on_save: Callback<SubmitEvent>,
    pub on_generate_ssh_key: Callback<MouseEvent>,
    pub on_test_connection: Callback<MouseEvent>,
    pub on_confirm_host_key: Callback<MouseEvent>,
    pub on_cancel_host_key: Callback<MouseEvent>,
    pub on_trigger_click: Callback<MouseEvent>,
    pub on_confirm_trigger_click: Callback<MouseEvent>,
    pub on_refresh_status: Callback<MouseEvent>,
}

pub fn page_actions(state: &PageState) -> Actions {
    let PageState {
        saving,
        testing,
        triggering,
        generating_key,
        confirm,
        error,
        notice,
        config,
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
        ..
    } = state.clone();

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

    Actions {
        run_vis_check,
        on_save,
        on_generate_ssh_key,
        on_test_connection,
        on_confirm_host_key,
        on_cancel_host_key,
        on_trigger_click,
        on_confirm_trigger_click,
        on_refresh_status,
    }
}
