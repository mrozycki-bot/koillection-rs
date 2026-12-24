use koillection_shared::{
    AdminConfigurationDto, AdminDashboardDto, AdminErrorDto, AdminRefreshCachesResultDto,
    AdminUserCreateRequest, AdminUserDto, LocalGitServers, PublicGitServers,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::{refresh_user, AuthContext};
use crate::branding::BrandingContext;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::form_state::{use_edited, use_load, use_page_open};
use crate::components::layout::AppLayout;
use crate::formats::use_formats;
use crate::logic::account_changes::{
    configuration_changes, disk_space_mib, roles_with_admin, UserInput,
};
use crate::logic::format::format_bytes;
use crate::logic::git_server_lists::{from_lines, lines};
use crate::router::Route;

fn is_current_user_admin(auth: &AuthContext) -> bool {
    auth.user
        .as_ref()
        .is_some_and(|u| u.roles.iter().any(|r| r == "ROLE_ADMIN"))
}

#[derive(Properties, PartialEq)]
struct AdminNavProps {
    active: &'static str,
}

#[function_component(AdminNav)]
fn admin_nav(props: &AdminNavProps) -> Html {
    html! {
        <div class="admin-tabs" data-testid="admin-tabs">
            <Link<Route>
                to={Route::AdminDashboard}
                classes={if props.active == "dashboard" { "btn btn-primary btn-sm" } else { "btn btn-secondary btn-sm" }}
            >
                {"Dashboard"}
            </Link<Route>>
            <Link<Route>
                to={Route::AdminUsers}
                classes={if props.active == "users" { "btn btn-primary btn-sm" } else { "btn btn-secondary btn-sm" }}
            >
                {"Users"}
            </Link<Route>>
            <Link<Route>
                to={Route::AdminConfiguration}
                classes={if props.active == "configuration" { "btn btn-primary btn-sm" } else { "btn btn-secondary btn-sm" }}
            >
                {"Configuration"}
            </Link<Route>>
            <Link<Route>
                to={Route::AdminErrors}
                classes={if props.active == "errors" { "btn btn-primary btn-sm" } else { "btn btn-secondary btn-sm" }}
            >
                {"Errors"}
            </Link<Route>>
        </div>
    }
}

#[function_component(AdminDashboardPage)]
pub fn admin_dashboard_page() -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let dashboard = use_state(|| Option::<AdminDashboardDto>::None);
    let loading = use_state(|| true);
    let error = use_state(|| Option::<String>::None);
    let refreshing = use_state(|| false);
    let refresh_result = use_state(|| Option::<AdminRefreshCachesResultDto>::None);

    {
        let dashboard = dashboard.clone();
        let loading = loading.clone();
        let error = error.clone();
        use_effect_with((), move |()| {
            spawn_local(async move {
                match api::fetch_admin_dashboard().await {
                    Ok(data) => dashboard.set(Some(data)),
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    let on_refresh_caches = {
        let refreshing = refreshing.clone();
        let refresh_result = refresh_result.clone();
        let error = error.clone();
        Callback::from(move |_| {
            refreshing.set(true);
            error.set(None);
            refresh_result.set(None);
            let refreshing = refreshing.clone();
            let refresh_result = refresh_result.clone();
            let error = error.clone();
            spawn_local(async move {
                match api::admin_refresh_caches().await {
                    Ok(res) => refresh_result.set(Some(res)),
                    Err(err) => error.set(Some(err)),
                }
                refreshing.set(false);
            });
        })
    };

    html! {
        <AppLayout title="Admin Dashboard">
            <div class="page-container" data-testid="admin-dashboard-page">
                if !is_current_user_admin(&auth) {
                    <div class="error-banner" data-testid="admin-forbidden">
                        {"Admin access required."}
                    </div>
                } else {
                    <div class="page-header">
                        <h1>{"Admin Dashboard"}</h1>
                        <div class="action-group">
                            <button
                                type="button"
                                class="btn btn-primary btn-sm"
                                disabled={*refreshing}
                                data-testid="admin-refresh-caches-btn"
                                onclick={on_refresh_caches}
                            >
                                { if *refreshing { "Refreshing Caches..." } else { "Refresh Caches" } }
                            </button>
                            <a
                                href="/api/admin/export/images"
                                class="btn btn-secondary btn-sm"
                                data-testid="admin-export-images-link"
                            >
                                {"Export All Images"}
                            </a>
                        </div>
                    </div>

                    <AdminNav active="dashboard" />

                    if let Some(ref err) = *error {
                        <div class="error-banner">{ err }</div>
                    }
                    if let Some(ref res) = *refresh_result {
                        <div class="success-banner" data-testid="admin-refresh-caches-success">
                            { format!(
                                "Caches refreshed for {} users ({} collections, {} wishlists, {} albums).",
                                res.users_refreshed,
                                res.collections_refreshed,
                                res.wishlists_refreshed,
                                res.albums_refreshed
                            ) }
                        </div>
                    }

                    if *loading {
                        <p>{"Loading dashboard..."}</p>
                    } else if let Some(ref d) = *dashboard {
                        <div class="card" style="margin-bottom: 1.25rem;" data-testid="admin-version-card">
                            <div style="display: flex; align-items: center; gap: 1rem; flex-wrap: wrap;">
                                <span>
                                    <strong>{"Version: "}</strong>
                                    { &d.current_version }
                                </span>
                                if let Some(ref latest) = d.latest_version {
                                    <span class="badge">
                                        { if d.update_available {
                                            format!("Update available: {latest}")
                                        } else {
                                            format!("Up to date ({latest})")
                                        } }
                                    </span>
                                }
                                <span>
                                    <strong>{"Disk Usage: "}</strong>
                                    { format!(
                                        "{} / {}",
                                        format_bytes(d.used_disk_space_bytes),
                                        format_bytes(d.available_disk_space_bytes.max(0) as u64)
                                    ) }
                                </span>
                            </div>
                        </div>

                        <div class="stats-grid" data-testid="admin-counts-grid">
                            <div class="stat-card"><div class="stat-value">{ d.users_count }</div><div class="stat-label">{"Users"}</div></div>
                            <div class="stat-card"><div class="stat-value">{ d.collections_count }</div><div class="stat-label">{"Collections"}</div></div>
                            <div class="stat-card"><div class="stat-value">{ d.items_count }</div><div class="stat-label">{"Items"}</div></div>
                            <div class="stat-card"><div class="stat-value">{ d.data_count }</div><div class="stat-label">{"Data"}</div></div>
                            <div class="stat-card"><div class="stat-value">{ d.tags_count }</div><div class="stat-label">{"Tags"}</div></div>
                            <div class="stat-card"><div class="stat-value">{ d.tag_categories_count }</div><div class="stat-label">{"Tag Categories"}</div></div>
                            <div class="stat-card"><div class="stat-value">{ d.wishlists_count }</div><div class="stat-label">{"Wishlists"}</div></div>
                            <div class="stat-card"><div class="stat-value">{ d.wishes_count }</div><div class="stat-label">{"Wishes"}</div></div>
                            <div class="stat-card"><div class="stat-value">{ d.albums_count }</div><div class="stat-label">{"Albums"}</div></div>
                            <div class="stat-card"><div class="stat-value">{ d.photos_count }</div><div class="stat-label">{"Photos"}</div></div>
                            <div class="stat-card"><div class="stat-value">{ d.templates_count }</div><div class="stat-label">{"Templates"}</div></div>
                            <div class="stat-card"><div class="stat-value">{ d.scrapers_count }</div><div class="stat-label">{"Scrapers"}</div></div>
                            <div class="stat-card"><div class="stat-value">{ d.errors_count }</div><div class="stat-label">{"Errors"}</div></div>
                        </div>
                    }
                }
            </div>
        </AppLayout>
    }
}

#[function_component(AdminUsersPage)]
pub fn admin_users_page() -> Html {
    let formats = use_formats();
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let users = use_state(Vec::<AdminUserDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| Option::<String>::None);
    let reload_tick = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);

    {
        let users = users.clone();
        let loading = loading.clone();
        let error = error.clone();
        use_effect_with(*reload_tick, move |_| {
            spawn_local(async move {
                match api::fetch_admin_users().await {
                    Ok(list) => users.set(list),
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    let on_delete = {
        let reload_tick = reload_tick.clone();
        let confirm = confirm.clone();
        Callback::from(move |(id, username): (String, String)| {
            let reload_tick = reload_tick.clone();
            confirm.set(Some(ConfirmRequest::delete(
                "user",
                &username,
                "Everything this user owns is deleted too: collections, items, wishlists, albums, tags and uploaded files.",
                move || {
                    let id = id.clone();
                    let reload_tick = reload_tick.clone();
                    async move {
                        api::delete_admin_user(&id).await?;
                        reload_tick.set((*reload_tick).wrapping_add(1));
                        Ok(())
                    }
                },
            )));
        })
    };

    html! {
        <AppLayout title="Admin Users">
            <div class="page-container" data-testid="admin-users-page">
                if !is_current_user_admin(&auth) {
                    <div class="error-banner">{"Admin access required."}</div>
                } else {
                    <div class="page-header">
                        <h1>{"Users"}</h1>
                        <Link<Route> to={Route::AdminUserAdd} classes="btn btn-primary btn-sm">
                            <span data-testid="admin-add-user-btn">{"+ Add User"}</span>
                        </Link<Route>>
                    </div>

                    <AdminNav active="users" />

                    if let Some(ref err) = *error {
                        <div class="error-banner">{ err }</div>
                    }

                    if *loading {
                        <p>{"Loading users..."}</p>
                    } else {
                        <div class="card">
                            <table class="data-table" data-testid="admin-users-table">
                                <thead>
                                    <tr>
                                        <th>{"Username"}</th>
                                        <th>{"Email"}</th>
                                        <th>{"Roles"}</th>
                                        <th>{"Status"}</th>
                                        <th>{"Disk Usage"}</th>
                                        <th>{"Last Activity"}</th>
                                        <th>{"Actions"}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    { for users.iter().map(|u| {
                                        let to_delete = (u.id.clone(), u.username.clone());
                                        let on_del = on_delete.clone();
                                        html! {
                                            <tr key={u.id.clone()}>
                                                <td>{ &u.username }</td>
                                                <td>{ &u.email }</td>
                                                <td>{ u.roles.join(", ") }</td>
                                                <td>
                                                    <span class="badge">
                                                        { if u.enabled { "Enabled" } else { "Disabled" } }
                                                    </span>
                                                </td>
                                                <td>
                                                    { format!(
                                                        "{} / {}",
                                                        format_bytes(u.used_disk_space),
                                                        format_bytes(u.disk_space_allowed.max(0) as u64)
                                                    ) }
                                                </td>
                                                <td>{ formats.day(u.last_date_of_activity.as_deref().unwrap_or("-")) }</td>
                                                <td>
                                                    <div class="action-group">
                                                        <Link<Route>
                                                            to={Route::AdminUserEdit { id: u.id.clone() }}
                                                            classes="btn btn-secondary btn-sm"
                                                        >
                                                            {"Edit"}
                                                        </Link<Route>>
                                                        <button
                                                            type="button"
                                                            class="btn btn-danger btn-sm"
                                                            disabled={u.is_admin}
                                                            title={if u.is_admin { "Admin users cannot be deleted" } else { "Delete user" }}
                                                            data-testid="delete-user-btn"
                                                            onclick={Callback::from(move |_| on_del.emit(to_delete.clone()))}
                                                        >
                                                            {"Delete"}
                                                        </button>
                                                    </div>
                                                </td>
                                            </tr>
                                        }
                                    }) }
                                </tbody>
                            </table>
                        </div>
                    }
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
pub struct AdminUserFormProps {
    #[prop_or_default]
    pub id: Option<String>,
}

#[function_component(AdminUserFormPage)]
pub fn admin_user_form_page(props: &AdminUserFormProps) -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let loader = {
        let id = props.id.clone();
        use_load(move || {
            let id = id.clone();
            async move {
                Ok(match id {
                    Some(id) => Some(api::fetch_admin_user(&id).await?),
                    None => None,
                })
            }
        })
    };
    let title = if props.id.is_some() {
        "Edit User"
    } else {
        "Add User"
    };

    html! {
        <AppLayout {title}>
            <div class="page-container" data-testid="admin-user-form-page">
                if !is_current_user_admin(&auth) {
                    <div class="error-banner">{"Admin access required."}</div>
                } else {
                    <div class="page-header">
                        <h1>{ title }</h1>
                    </div>
                    <AdminNav active="users" />
                    { loader.view(|user| html! { <AdminUserForm user={(*user).clone()} /> }) }
                }
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct AdminUserFormInnerProps {
    /// `None` for a new user.
    user: Option<AdminUserDto>,
}

#[function_component(AdminUserForm)]
fn admin_user_form(props: &AdminUserFormInnerProps) -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let saved = props.user.as_ref();
    let is_own_account = saved.is_some_and(|u| auth.user.as_ref().is_some_and(|me| me.id == u.id));

    let username = use_state(|| saved.map(|u| u.username.clone()).unwrap_or_default());
    let email = use_state(|| saved.map(|u| u.email.clone()).unwrap_or_default());
    let password = use_state(String::new);
    let disk_space_mib = use_state(|| saved.map_or_else(|| "512".to_string(), disk_space_mib));
    let enabled = use_state(|| saved.is_none_or(|u| u.enabled));
    let is_admin_role = use_state(|| saved.is_some_and(|u| u.is_admin));
    let saving = use_state(|| false);
    let error = use_state(|| Option::<String>::None);

    let on_submit = {
        let saved = props.user.clone();
        let username = username.clone();
        let email = email.clone();
        let password = password.clone();
        let disk_space_mib = disk_space_mib.clone();
        let enabled = enabled.clone();
        let is_admin_role = is_admin_role.clone();
        let saving = saving.clone();
        let error = error.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            saving.set(true);
            error.set(None);

            let input = UserInput {
                username: (*username).clone(),
                email: (*email).clone(),
                password: (*password).clone(),
                disk_space_mib: (*disk_space_mib).clone(),
                enabled: *enabled,
                is_admin: *is_admin_role,
            };
            let saved = saved.clone();
            let saving = saving.clone();
            let error = error.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();

            spawn_local(async move {
                let save = async {
                    if let Some(user) = saved {
                        api::update_admin_user(&user.id, &input.update_request(&user)?).await
                    } else {
                        let payload = AdminUserCreateRequest {
                            disk_space_allowed: Some(input.disk_space()?),
                            enabled: Some(input.enabled),
                            roles: Some(roles_with_admin(
                                &["ROLE_USER".to_string()],
                                input.is_admin,
                            )),
                            username: input.username,
                            email: input.email,
                            password: input.password,
                        };
                        api::create_admin_user(&payload).await
                    }
                };
                match save.await {
                    Ok(_) if page_open.get() => navigator.push(&Route::AdminUsers),
                    Ok(_) => {}
                    Err(err) => {
                        error.set(Some(err));
                        saving.set(false);
                    }
                }
            });
        })
    };

    html! {
        <>
            if let Some(ref err) = *error {
                <div class="error-banner" data-testid="admin-user-error">{ err }</div>
            }

            <form class="card" data-testid="admin-user-form" onsubmit={on_submit}>
                <div class="form-row">
                    <div class="form-group">
                        <label for="admin_user_username">{"Username"}</label>
                        <input
                            id="admin_user_username"
                            type="text"
                            required=true
                            data-testid="admin-user-username"
                            value={(*username).clone()}
                            oninput={Callback::from(move |e: InputEvent| {
                                username.set(e.target_unchecked_into::<HtmlInputElement>().value());
                            })}
                        />
                    </div>
                    <div class="form-group">
                        <label for="admin_user_email">{"Email"}</label>
                        <input
                            id="admin_user_email"
                            type="email"
                            required=true
                            data-testid="admin-user-email"
                            value={(*email).clone()}
                            oninput={Callback::from(move |e: InputEvent| {
                                email.set(e.target_unchecked_into::<HtmlInputElement>().value());
                            })}
                        />
                    </div>
                </div>

                <div class="form-row">
                    <div class="form-group">
                        <label for="admin_user_password">
                            { if saved.is_some() { "Password (leave blank to keep)" } else { "Password" } }
                        </label>
                        <input
                            id="admin_user_password"
                            type="password"
                            required={saved.is_none()}
                            data-testid="admin-user-password"
                            value={(*password).clone()}
                            oninput={Callback::from(move |e: InputEvent| {
                                password.set(e.target_unchecked_into::<HtmlInputElement>().value());
                            })}
                        />
                    </div>
                    <div class="form-group">
                        <label for="admin_user_disk_space">{"Disk Space Allowed (MiB)"}</label>
                        <input
                            id="admin_user_disk_space"
                            type="number"
                            min="0"
                            required=true
                            data-testid="admin-user-disk-space"
                            value={(*disk_space_mib).clone()}
                            oninput={Callback::from(move |e: InputEvent| {
                                disk_space_mib.set(e.target_unchecked_into::<HtmlInputElement>().value());
                            })}
                        />
                    </div>
                </div>

                <div class="form-group">
                    <label>
                        <input
                            type="checkbox"
                            data-testid="admin-user-enabled"
                            checked={*enabled}
                            onchange={Callback::from(move |e: Event| {
                                enabled.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                            })}
                        />
                        {"Enabled"}
                    </label>
                </div>

                <div class="form-group">
                    <label>
                        <input
                            type="checkbox"
                            data-testid="admin-user-is-admin"
                            checked={*is_admin_role}
                            disabled={is_own_account}
                            onchange={Callback::from(move |e: Event| {
                                is_admin_role.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                            })}
                        />
                        {"Administrator (ROLE_ADMIN)"}
                    </label>
                    if is_own_account {
                        <small class="text-muted" data-testid="admin-user-own-role-help">
                            {"You cannot remove your own administrator role. Another administrator can do it."}
                        </small>
                    }
                </div>

                <div class="action-group">
                    <button
                        type="submit"
                        class="btn btn-primary"
                        disabled={*saving}
                        data-testid="admin-user-submit"
                    >
                        { if *saving { "Saving..." } else { "Save User" } }
                    </button>
                    <Link<Route> to={Route::AdminUsers} classes="btn btn-secondary">
                        {"Cancel"}
                    </Link<Route>>
                </div>
            </form>
        </>
    }
}

#[function_component(AdminConfigurationPage)]
pub fn admin_configuration_page() -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let loader = use_load(api::fetch_admin_configuration);

    html! {
        <AppLayout title="Admin Configuration">
            <div class="page-container" data-testid="admin-configuration-page">
                if !is_current_user_admin(&auth) {
                    <div class="error-banner">{"Admin access required."}</div>
                } else {
                    <div class="page-header">
                        <h1>{"Configuration & Branding"}</h1>
                    </div>
                    <AdminNav active="configuration" />
                    { loader.view(|config| html! {
                        <AdminConfigurationForm config={(*config).clone()} />
                    }) }
                }
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct AdminConfigurationFormProps {
    config: AdminConfigurationDto,
}

#[function_component(AdminConfigurationForm)]
fn admin_configuration_form(props: &AdminConfigurationFormProps) -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let branding = use_context::<BrandingContext>().expect("BrandingContext must be provided");
    // The values of the form when it was opened or last saved, and the current logo
    let saved = use_edited(|| props.config.clone());
    let draft = use_edited(|| props.config.clone());
    let saving = use_state(|| false);
    let error = use_state(|| Option::<String>::None);
    let success = use_state(|| Option::<String>::None);
    let confirm = use_state(|| None::<ConfirmRequest>);

    let on_submit = {
        let branding = branding.clone();
        let saved = saved.clone();
        let draft = draft.clone();
        let saving = saving.clone();
        let error = error.clone();
        let success = success.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            saving.set(true);
            error.set(None);
            success.set(None);

            let mut now = (*draft).clone();
            let payload = configuration_changes(&saved, &now);
            let auth = auth.clone();
            let branding = branding.clone();
            let saved = saved.clone();
            let draft = draft.clone();
            let saving = saving.clone();
            let error = error.clone();
            let success = success.clone();

            spawn_local(async move {
                match api::update_admin_configuration(&payload).await {
                    Ok(updated) => {
                        // Show the lists as they were stored, unless they were edited meanwhile
                        let sent = now.git_export_servers.clone();
                        let stored = updated.git_export_servers;
                        now.app_logo = updated.app_logo;
                        now.git_export_servers = stored.clone();
                        saved.edit(move |saved| *saved = now);
                        draft.edit(move |draft| {
                            if draft.git_export_servers == sent {
                                draft.git_export_servers = stored;
                            }
                        });
                        branding.refresh.emit(());
                        success.set(Some("Configuration saved successfully.".to_string()));
                        // The menu depends on the features of the instance
                        refresh_user(auth).await;
                    }
                    Err(err) => error.set(Some(err)),
                }
                saving.set(false);
            });
        })
    };

    let on_logo_upload = {
        let branding = branding.clone();
        let saved = saved.clone();
        let error = error.clone();
        let success = success.clone();
        Callback::from(move |e: Event| {
            let input: HtmlInputElement = e.target_unchecked_into();
            let Some(files) = input.files() else {
                return;
            };
            let Some(file) = files.get(0) else {
                return;
            };
            let branding = branding.clone();
            let saved = saved.clone();
            let error = error.clone();
            let success = success.clone();
            error.set(None);
            success.set(None);
            spawn_local(async move {
                match api::upload_admin_logo(&file).await {
                    Ok(updated) => {
                        saved.edit(|saved| saved.app_logo = updated.app_logo);
                        branding.refresh.emit(());
                        success.set(Some("App logo updated.".to_string()));
                    }
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };

    let on_logo_delete = {
        let branding = branding.clone();
        let saved = saved.clone();
        let error = error.clone();
        let success = success.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let branding = branding.clone();
            let saved = saved.clone();
            let error = error.clone();
            let success = success.clone();
            confirm.set(Some(ConfirmRequest::new(
                "Remove the app logo?",
                "The default logo is shown to all users again.",
                "Remove Logo",
                move || {
                    let branding = branding.clone();
                    let saved = saved.clone();
                    let error = error.clone();
                    let success = success.clone();
                    async move {
                        error.set(None);
                        success.set(None);
                        let updated = api::delete_admin_logo().await?;
                        saved.edit(|saved| saved.app_logo = updated.app_logo);
                        branding.refresh.emit(());
                        success.set(Some("App logo removed.".to_string()));
                        Ok(())
                    }
                },
            )));
        })
    };

    let on_input = |set: fn(&mut AdminConfigurationDto, String)| {
        let draft = draft.clone();
        Callback::from(move |e: InputEvent| {
            let text = e.target_unchecked_into::<HtmlInputElement>().value();
            draft.edit(move |draft| set(draft, text));
        })
    };
    let on_textarea = |set: fn(&mut AdminConfigurationDto, String)| {
        let draft = draft.clone();
        Callback::from(move |e: InputEvent| {
            let text = e.target_unchecked_into::<HtmlTextAreaElement>().value();
            draft.edit(move |draft| set(draft, text));
        })
    };
    let on_select = |set: fn(&mut AdminConfigurationDto, String)| {
        let draft = draft.clone();
        Callback::from(move |e: Event| {
            let text = e.target_unchecked_into::<HtmlSelectElement>().value();
            draft.edit(move |draft| set(draft, text));
        })
    };
    let on_toggle = |set: fn(&mut AdminConfigurationDto, bool)| {
        let draft = draft.clone();
        Callback::from(move |e: Event| {
            let checked = e.target_unchecked_into::<HtmlInputElement>().checked();
            draft.edit(move |draft| set(draft, checked));
        })
    };

    let git_servers = &draft.git_export_servers;

    html! {
        <>
            if let Some(ref err) = *error {
                <div class="error-banner" data-testid="admin-config-error">{ err }</div>
            }
            if let Some(ref msg) = *success {
                <div class="success-banner" data-testid="admin-config-success">{ msg }</div>
            }

            <div class="card" style="margin-bottom: 1.25rem;">
                <h3>{"App Logo"}</h3>
                <div style="display: flex; align-items: center; gap: 1rem; margin-top: 0.75rem;">
                    if let Some(ref logo_path) = saved.app_logo {
                        <img
                            src={format!("/{logo_path}")}
                            alt="App logo"
                            style="width: 48px; height: 48px; object-fit: contain;"
                            data-testid="admin-config-logo-img"
                        />
                    }
                    <input
                        type="file"
                        accept="image/png,image/jpeg,image/webp"
                        data-testid="admin-config-logo-input"
                        onchange={on_logo_upload}
                    />
                    if saved.app_logo.is_some() {
                        <button
                            type="button"
                            class="btn btn-danger btn-sm"
                            data-testid="admin-config-logo-delete"
                            onclick={on_logo_delete}
                        >
                            {"Remove Logo"}
                        </button>
                    }
                </div>
            </div>

            <form class="card" data-testid="admin-config-form" onsubmit={on_submit}>
                <div class="form-row">
                    <div class="form-group">
                        <label for="admin_config_app_name">{"Application Name"}</label>
                        <input
                            id="admin_config_app_name"
                            type="text"
                            placeholder="Koillection"
                            data-testid="admin-config-app-name"
                            value={draft.app_name.clone().unwrap_or_default()}
                            oninput={on_input(|config, text| config.app_name = Some(text))}
                        />
                    </div>
                    <div class="form-group">
                        <label for="admin_config_thumbnails_format">{"Thumbnails Format"}</label>
                        <select
                            id="admin_config_thumbnails_format"
                            data-testid="admin-config-thumbnails-format"
                            onchange={on_select(|config, text| config.thumbnails_format = Some(text))}
                        >
                            <option value="" selected={draft.thumbnails_format.as_deref().unwrap_or_default().is_empty()}>{"Keep original"}</option>
                            <option value="jpeg" selected={draft.thumbnails_format.as_deref().unwrap_or_default() == "jpeg"}>{"JPEG"}</option>
                            <option value="png" selected={draft.thumbnails_format.as_deref().unwrap_or_default() == "png"}>{"PNG"}</option>
                            <option value="webp" selected={draft.thumbnails_format.as_deref().unwrap_or_default() == "webp"}>{"WebP"}</option>
                            <option value="avif" selected={draft.thumbnails_format.as_deref().unwrap_or_default() == "avif"}>{"AVIF"}</option>
                        </select>
                    </div>
                </div>

                <div class="form-group">
                    <label for="admin_config_light_css">{"Custom Light Theme CSS"}</label>
                    <textarea
                        id="admin_config_light_css"
                        rows="3"
                        data-testid="admin-config-light-css"
                        value={draft.custom_light_theme_css.clone().unwrap_or_default()}
                        oninput={on_textarea(|config, text| config.custom_light_theme_css = Some(text))}
                    />
                </div>

                <div class="form-group">
                    <label for="admin_config_dark_css">{"Custom Dark Theme CSS"}</label>
                    <textarea
                        id="admin_config_dark_css"
                        rows="3"
                        data-testid="admin-config-dark-css"
                        value={draft.custom_dark_theme_css.clone().unwrap_or_default()}
                        oninput={on_textarea(|config, text| config.custom_dark_theme_css = Some(text))}
                    />
                </div>

                <h3 style="margin-top: 1rem; margin-bottom: 0.5rem;">{"Instance Feature Toggles"}</h3>
                <div class="form-group">
                    <label>
                        <input
                            type="checkbox"
                            data-testid="admin-config-enable-metrics"
                            checked={draft.enable_metrics}
                            onchange={on_toggle(|config, on| config.enable_metrics = on)}
                        />
                        {"Enable Prometheus Metrics (/api/metrics)"}
                    </label>
                </div>
                <div class="form-group">
                    <label>
                        <input
                            type="checkbox"
                            data-testid="admin-config-enable-scraping"
                            checked={draft.enable_scraping}
                            onchange={on_toggle(|config, on| config.enable_scraping = on)}
                        />
                        {"Enable Scraping"}
                    </label>
                </div>
                <div class="form-group">
                    <label>
                        <input
                            type="checkbox"
                            data-testid="admin-config-enable-import"
                            checked={draft.enable_import}
                            onchange={on_toggle(|config, on| config.enable_import = on)}
                        />
                        {"Enable Imports"}
                    </label>
                </div>

                <h3 style="margin-top: 1rem; margin-bottom: 0.5rem;">{"Git Servers for the GitHub Pages Export"}</h3>
                <p class="text-muted">
                    {"Applies to the exports of all users. Public servers are reached only with https on port 443, or ssh on port 22 or 443. Cloud metadata and link-local addresses are always blocked."}
                </p>
                <div class="form-group">
                    <label for="admin_config_git_public">{"Public servers"}</label>
                    <select
                        id="admin_config_git_public"
                        data-testid="admin-config-git-public"
                        onchange={on_select(|config, value| {
                            config.git_export_servers.public = match value.as_str() {
                                "all" => PublicGitServers::All,
                                _ => PublicGitServers::Listed,
                            };
                        })}
                    >
                        <option value="all" selected={git_servers.public == PublicGitServers::All}>{"All"}</option>
                        <option value="listed" selected={git_servers.public == PublicGitServers::Listed}>{"Only listed"}</option>
                    </select>
                </div>
                if git_servers.public == PublicGitServers::Listed {
                    <div class="form-group">
                        <label for="admin_config_git_public_list">{"Allowed public servers, one per line"}</label>
                        <textarea
                            id="admin_config_git_public_list"
                            rows="3"
                            placeholder="github.com"
                            data-testid="admin-config-git-public-list"
                            value={lines(&git_servers.public_list)}
                            oninput={on_textarea(|config, text| config.git_export_servers.public_list = from_lines(&text))}
                        />
                    </div>
                }
                <div class="form-group">
                    <label for="admin_config_git_local">{"Local servers"}</label>
                    <select
                        id="admin_config_git_local"
                        data-testid="admin-config-git-local"
                        onchange={on_select(|config, value| {
                            config.git_export_servers.local = match value.as_str() {
                                "all" => LocalGitServers::All,
                                "listed" => LocalGitServers::Listed,
                                _ => LocalGitServers::None,
                            };
                        })}
                    >
                        <option value="none" selected={git_servers.local == LocalGitServers::None}>{"None"}</option>
                        <option value="listed" selected={git_servers.local == LocalGitServers::Listed}>{"Only listed"}</option>
                        <option value="all" selected={git_servers.local == LocalGitServers::All}>{"All"}</option>
                    </select>
                </div>
                if git_servers.local != LocalGitServers::None {
                    <div class="alert-warning" data-testid="admin-config-git-local-warning">
                        {"Users can then make this server connect to your local network. Allowed local servers can also be used over http://, which sends access tokens unencrypted."}
                    </div>
                    <div class="form-group">
                        <label for="admin_config_git_local_list">
                            { if git_servers.local == LocalGitServers::All {
                                "Allowed addresses of this server itself, one per line"
                            } else {
                                "Allowed local servers, one per line"
                            } }
                        </label>
                        <textarea
                            id="admin_config_git_local_list"
                            rows="3"
                            placeholder={ if git_servers.local == LocalGitServers::All { "localhost:3000" } else { "nas.lan:3000" } }
                            data-testid="admin-config-git-local-list"
                            value={lines(&git_servers.local_list)}
                            oninput={on_textarea(|config, text| config.git_export_servers.local_list = from_lines(&text))}
                        />
                    </div>
                }
                if git_servers.public == PublicGitServers::Listed || git_servers.local != LocalGitServers::None {
                    <ul class="text-muted" data-testid="admin-config-git-list-help">
                        <li>{"An entry without a port allows every port of that server. Add a port, such as nas.lan:3000, to allow only that one."}</li>
                        <li>{"*.example.com allows all names below example.com, but not example.com itself. Add both if you need both."}</li>
                        <li>{"This server's own loopback address, such as localhost or 127.0.0.1, works only if it is in the list of local servers under exactly the name used in the repository URL. \"All\" and entries with * do not include it."}</li>
                    </ul>
                }

                <button
                    type="submit"
                    class="btn btn-primary"
                    disabled={*saving}
                    data-testid="admin-config-submit"
                >
                    { if *saving { "Saving..." } else { "Save Configuration" } }
                </button>
            </form>
            <ConfirmDialog request={confirm} />
        </>
    }
}

#[function_component(AdminErrorsPage)]
pub fn admin_errors_page() -> Html {
    let formats = use_formats();
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let errors = use_state(Vec::<AdminErrorDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| Option::<String>::None);

    {
        let errors = errors.clone();
        let loading = loading.clone();
        let error = error.clone();
        use_effect_with((), move |()| {
            spawn_local(async move {
                match api::fetch_admin_errors().await {
                    Ok(list) => errors.set(list),
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    html! {
        <AppLayout title="Admin Error Log">
            <div class="page-container" data-testid="admin-errors-page">
                if !is_current_user_admin(&auth) {
                    <div class="error-banner">{"Admin access required."}</div>
                } else {
                    <div class="page-header">
                        <h1>{"Error Log"}</h1>
                    </div>
                    <AdminNav active="errors" />

                    if let Some(ref err) = *error {
                        <div class="error-banner">{ err }</div>
                    }

                    if *loading {
                        <p>{"Loading errors..."}</p>
                    } else if errors.is_empty() {
                        if error.is_none() {
                            <div class="card"><p>{"No server errors recorded."}</p></div>
                        }
                    } else {
                        <div class="card">
                            <table class="data-table" data-testid="admin-errors-table">
                                <thead>
                                    <tr>
                                        <th>{"Level"}</th>
                                        <th>{"Message"}</th>
                                        <th>{"Count"}</th>
                                        <th>{"Last Occurrence"}</th>
                                        <th>{"Details"}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    { for errors.iter().map(|e| html! {
                                        <tr key={e.id.clone()}>
                                            <td><span class="badge">{ &e.level_name }</span></td>
                                            <td>{ &e.message }</td>
                                            <td>{ e.count }</td>
                                            <td>{ formats.timestamp(&e.last_occurrence_at) }</td>
                                            <td>
                                                <Link<Route>
                                                    to={Route::AdminErrorDetail { id: e.id.clone() }}
                                                    classes="btn btn-secondary btn-sm"
                                                >
                                                    {"View"}
                                                </Link<Route>>
                                            </td>
                                        </tr>
                                    }) }
                                </tbody>
                            </table>
                        </div>
                    }
                }
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
pub struct AdminErrorDetailProps {
    pub id: String,
}

#[function_component(AdminErrorDetailPage)]
pub fn admin_error_detail_page(props: &AdminErrorDetailProps) -> Html {
    let formats = use_formats();
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let entry = use_state(|| Option::<AdminErrorDto>::None);
    let loading = use_state(|| true);
    let error = use_state(|| Option::<String>::None);

    {
        let id = props.id.clone();
        let entry = entry.clone();
        let loading = loading.clone();
        let error = error.clone();
        use_effect_with(id, move |id| {
            let id = id.clone();
            spawn_local(async move {
                match api::fetch_admin_error(&id).await {
                    Ok(item) => entry.set(Some(item)),
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    html! {
        <AppLayout title="Error Details">
            <div class="page-container" data-testid="admin-error-detail-page">
                if !is_current_user_admin(&auth) {
                    <div class="error-banner">{"Admin access required."}</div>
                } else {
                    <div class="page-header">
                        <h1>{"Error Details"}</h1>
                        <Link<Route> to={Route::AdminErrors} classes="btn btn-secondary btn-sm">
                            {"Back to Errors"}
                        </Link<Route>>
                    </div>
                    <AdminNav active="errors" />

                    if let Some(ref err) = *error {
                        <div class="error-banner">{ err }</div>
                    } else if *loading {
                        <p>{"Loading error details..."}</p>
                    } else if let Some(ref item) = *entry {
                        <div class="card">
                            <p><strong>{"Level: "}</strong>{ format!("{} ({})", item.level_name, item.level) }</p>
                            <p><strong>{"Message: "}</strong>{ &item.message }</p>
                            <p><strong>{"Occurrences: "}</strong>{ item.count }</p>
                            <p><strong>{"First Seen: "}</strong>{ formats.timestamp(&item.created_at) }</p>
                            <p><strong>{"Last Seen: "}</strong>{ formats.timestamp(&item.last_occurrence_at) }</p>
                            <h3 style="margin-top: 1rem;">{"Trace"}</h3>
                            <pre style="overflow-x: auto; padding: 0.75rem; background: var(--surface-alt); border-radius: 6px;">
                                { serde_json::to_string_pretty(&item.trace).unwrap_or_default() }
                            </pre>
                        </div>
                    }
                }
            </div>
        </AppLayout>
    }
}
