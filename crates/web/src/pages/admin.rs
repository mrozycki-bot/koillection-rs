use koillection_shared::{
    AdminConfigurationDto, AdminConfigurationUpdateRequest, AdminDashboardDto, AdminErrorDto,
    AdminRefreshCachesResultDto, AdminUserCreateRequest, AdminUserDto, AdminUserUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::AuthContext;
use crate::branding::BrandingContext;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::layout::AppLayout;
use crate::logic::format::format_bytes;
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
                                                <td>{ u.last_date_of_activity.as_deref().unwrap_or("-") }</td>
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
    let navigator = use_navigator().expect("Navigator must be available");
    let is_edit = props.id.is_some();

    let username = use_state(String::new);
    let email = use_state(String::new);
    let password = use_state(String::new);
    let disk_space_mib = use_state(|| "512".to_string());
    let enabled = use_state(|| true);
    let is_admin_role = use_state(|| false);
    let saving = use_state(|| false);
    let error = use_state(|| Option::<String>::None);

    {
        let id_opt = props.id.clone();
        let username = username.clone();
        let email = email.clone();
        let disk_space_mib = disk_space_mib.clone();
        let enabled = enabled.clone();
        let is_admin_role = is_admin_role.clone();
        let error = error.clone();
        use_effect_with(id_opt, move |id_opt| {
            if let Some(id) = id_opt.clone() {
                spawn_local(async move {
                    match api::fetch_admin_user(&id).await {
                        Ok(u) => {
                            username.set(u.username);
                            email.set(u.email);
                            disk_space_mib.set((u.disk_space_allowed / (1024 * 1024)).to_string());
                            enabled.set(u.enabled);
                            is_admin_role.set(u.is_admin);
                        }
                        Err(err) => error.set(Some(err)),
                    }
                });
            }
            || ()
        });
    }

    let on_submit = {
        let id_opt = props.id.clone();
        let navigator = navigator.clone();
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

            let quota_bytes = disk_space_mib
                .trim()
                .parse::<i64>()
                .unwrap_or(512)
                .saturating_mul(1024 * 1024);

            let mut roles = vec!["ROLE_USER".to_string()];
            if *is_admin_role {
                roles.push("ROLE_ADMIN".to_string());
            }

            let id_opt = id_opt.clone();
            let navigator = navigator.clone();
            let username_val = (*username).clone();
            let email_val = (*email).clone();
            let password_val = (*password).clone();
            let enabled_val = *enabled;
            let saving = saving.clone();
            let error = error.clone();

            spawn_local(async move {
                let res = if let Some(id) = id_opt {
                    let payload = AdminUserUpdateRequest {
                        username: Some(username_val),
                        email: Some(email_val),
                        password: if password_val.is_empty() {
                            None
                        } else {
                            Some(password_val)
                        },
                        disk_space_allowed: Some(quota_bytes),
                        enabled: Some(enabled_val),
                        roles: Some(roles),
                    };
                    api::update_admin_user(&id, &payload).await
                } else {
                    let payload = AdminUserCreateRequest {
                        username: username_val,
                        email: email_val,
                        password: password_val,
                        disk_space_allowed: Some(quota_bytes),
                        enabled: Some(enabled_val),
                        roles: Some(roles),
                    };
                    api::create_admin_user(&payload).await
                };

                match res {
                    Ok(_) => navigator.push(&Route::AdminUsers),
                    Err(err) => {
                        error.set(Some(err));
                        saving.set(false);
                    }
                }
            });
        })
    };

    html! {
        <AppLayout title={if is_edit { "Edit User" } else { "Add User" }}>
            <div class="page-container" data-testid="admin-user-form-page">
                if !is_current_user_admin(&auth) {
                    <div class="error-banner">{"Admin access required."}</div>
                } else {
                    <div class="page-header">
                        <h1>{ if is_edit { "Edit User" } else { "Add User" } }</h1>
                    </div>
                    <AdminNav active="users" />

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
                                    { if is_edit { "Password (leave blank to keep)" } else { "Password" } }
                                </label>
                                <input
                                    id="admin_user_password"
                                    type="password"
                                    required={!is_edit}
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
                                    onchange={Callback::from(move |e: Event| {
                                        is_admin_role.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                    })}
                                />
                                {"Administrator (ROLE_ADMIN)"}
                            </label>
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
                }
            </div>
        </AppLayout>
    }
}

#[function_component(AdminConfigurationPage)]
pub fn admin_configuration_page() -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let branding = use_context::<BrandingContext>().expect("BrandingContext must be provided");

    let config = use_state(|| Option::<AdminConfigurationDto>::None);
    let loading = use_state(|| true);
    let saving = use_state(|| false);
    let error = use_state(|| Option::<String>::None);
    let success = use_state(|| Option::<String>::None);
    let confirm = use_state(|| None::<ConfirmRequest>);

    let app_name = use_state(String::new);
    let thumbnails_format = use_state(String::new);
    let custom_light_css = use_state(String::new);
    let custom_dark_css = use_state(String::new);
    let enable_metrics = use_state(|| false);
    let enable_scraping = use_state(|| true);
    let enable_import = use_state(|| true);

    {
        let config = config.clone();
        let loading = loading.clone();
        let error = error.clone();
        let app_name = app_name.clone();
        let thumbnails_format = thumbnails_format.clone();
        let custom_light_css = custom_light_css.clone();
        let custom_dark_css = custom_dark_css.clone();
        let enable_metrics = enable_metrics.clone();
        let enable_scraping = enable_scraping.clone();
        let enable_import = enable_import.clone();

        use_effect_with((), move |()| {
            spawn_local(async move {
                match api::fetch_admin_configuration().await {
                    Ok(cfg) => {
                        app_name.set(cfg.app_name.clone().unwrap_or_default());
                        thumbnails_format.set(cfg.thumbnails_format.clone().unwrap_or_default());
                        custom_light_css
                            .set(cfg.custom_light_theme_css.clone().unwrap_or_default());
                        custom_dark_css.set(cfg.custom_dark_theme_css.clone().unwrap_or_default());
                        enable_metrics.set(cfg.enable_metrics);
                        enable_scraping.set(cfg.enable_scraping);
                        enable_import.set(cfg.enable_import);
                        config.set(Some(cfg));
                    }
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    let on_submit = {
        let branding = branding.clone();
        let config = config.clone();
        let saving = saving.clone();
        let error = error.clone();
        let success = success.clone();
        let app_name = app_name.clone();
        let thumbnails_format = thumbnails_format.clone();
        let custom_light_css = custom_light_css.clone();
        let custom_dark_css = custom_dark_css.clone();
        let enable_metrics = enable_metrics.clone();
        let enable_scraping = enable_scraping.clone();
        let enable_import = enable_import.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            saving.set(true);
            error.set(None);
            success.set(None);

            let payload = AdminConfigurationUpdateRequest {
                app_name: Some((*app_name).clone()),
                thumbnails_format: Some((*thumbnails_format).clone()),
                custom_light_theme_css: Some((*custom_light_css).clone()),
                custom_dark_theme_css: Some((*custom_dark_css).clone()),
                enable_metrics: Some(*enable_metrics),
                enable_scraping: Some(*enable_scraping),
                enable_import: Some(*enable_import),
            };

            let branding = branding.clone();
            let config = config.clone();
            let saving = saving.clone();
            let error = error.clone();
            let success = success.clone();

            spawn_local(async move {
                match api::update_admin_configuration(&payload).await {
                    Ok(updated) => {
                        config.set(Some(updated));
                        branding.refresh.emit(());
                        success.set(Some("Configuration saved successfully.".to_string()));
                    }
                    Err(err) => error.set(Some(err)),
                }
                saving.set(false);
            });
        })
    };

    let on_logo_upload = {
        let branding = branding.clone();
        let config = config.clone();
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
            let config = config.clone();
            let error = error.clone();
            let success = success.clone();
            error.set(None);
            success.set(None);
            spawn_local(async move {
                match api::upload_admin_logo(&file).await {
                    Ok(updated) => {
                        config.set(Some(updated));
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
        let config = config.clone();
        let error = error.clone();
        let success = success.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let branding = branding.clone();
            let config = config.clone();
            let error = error.clone();
            let success = success.clone();
            confirm.set(Some(ConfirmRequest::new(
                "Remove the app logo?",
                "The default logo is shown to all users again.",
                "Remove Logo",
                move || {
                    let branding = branding.clone();
                    let config = config.clone();
                    let error = error.clone();
                    let success = success.clone();
                    async move {
                        error.set(None);
                        success.set(None);
                        config.set(Some(api::delete_admin_logo().await?));
                        branding.refresh.emit(());
                        success.set(Some("App logo removed.".to_string()));
                        Ok(())
                    }
                },
            )));
        })
    };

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

                    if let Some(ref err) = *error {
                        <div class="error-banner" data-testid="admin-config-error">{ err }</div>
                    }
                    if let Some(ref msg) = *success {
                        <div class="success-banner" data-testid="admin-config-success">{ msg }</div>
                    }

                    if *loading {
                        <p>{"Loading configuration..."}</p>
                    } else {
                        <div class="card" style="margin-bottom: 1.25rem;">
                            <h3>{"App Logo"}</h3>
                            <div style="display: flex; align-items: center; gap: 1rem; margin-top: 0.75rem;">
                                if let Some(ref logo_path) = config.as_ref().and_then(|c| c.app_logo.as_ref()) {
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
                                if config.as_ref().and_then(|c| c.app_logo.as_ref()).is_some() {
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
                                        value={(*app_name).clone()}
                                        oninput={Callback::from(move |e: InputEvent| {
                                            app_name.set(e.target_unchecked_into::<HtmlInputElement>().value());
                                        })}
                                    />
                                </div>
                                <div class="form-group">
                                    <label for="admin_config_thumbnails_format">{"Thumbnails Format"}</label>
                                    <select
                                        id="admin_config_thumbnails_format"
                                        data-testid="admin-config-thumbnails-format"
                                        onchange={{
                                            let thumbnails_format = thumbnails_format.clone();
                                            Callback::from(move |e: Event| {
                                                thumbnails_format.set(e.target_unchecked_into::<HtmlSelectElement>().value());
                                            })
                                        }}
                                    >
                                        <option value="" selected={thumbnails_format.is_empty()}>{"Keep original"}</option>
                                        <option value="jpeg" selected={*thumbnails_format == "jpeg"}>{"JPEG"}</option>
                                        <option value="png" selected={*thumbnails_format == "png"}>{"PNG"}</option>
                                        <option value="webp" selected={*thumbnails_format == "webp"}>{"WebP"}</option>
                                        <option value="avif" selected={*thumbnails_format == "avif"}>{"AVIF"}</option>
                                    </select>
                                </div>
                            </div>

                            <div class="form-group">
                                <label for="admin_config_light_css">{"Custom Light Theme CSS"}</label>
                                <textarea
                                    id="admin_config_light_css"
                                    rows="3"
                                    data-testid="admin-config-light-css"
                                    value={(*custom_light_css).clone()}
                                    oninput={Callback::from(move |e: InputEvent| {
                                        custom_light_css.set(e.target_unchecked_into::<HtmlTextAreaElement>().value());
                                    })}
                                />
                            </div>

                            <div class="form-group">
                                <label for="admin_config_dark_css">{"Custom Dark Theme CSS"}</label>
                                <textarea
                                    id="admin_config_dark_css"
                                    rows="3"
                                    data-testid="admin-config-dark-css"
                                    value={(*custom_dark_css).clone()}
                                    oninput={Callback::from(move |e: InputEvent| {
                                        custom_dark_css.set(e.target_unchecked_into::<HtmlTextAreaElement>().value());
                                    })}
                                />
                            </div>

                            <h3 style="margin-top: 1rem; margin-bottom: 0.5rem;">{"Instance Feature Toggles"}</h3>
                            <div class="form-group">
                                <label>
                                    <input
                                        type="checkbox"
                                        data-testid="admin-config-enable-metrics"
                                        checked={*enable_metrics}
                                        onchange={Callback::from(move |e: Event| {
                                            enable_metrics.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                        })}
                                    />
                                    {"Enable Prometheus Metrics (/api/metrics)"}
                                </label>
                            </div>
                            <div class="form-group">
                                <label>
                                    <input
                                        type="checkbox"
                                        data-testid="admin-config-enable-scraping"
                                        checked={*enable_scraping}
                                        onchange={Callback::from(move |e: Event| {
                                            enable_scraping.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                        })}
                                    />
                                    {"Enable Scraping"}
                                </label>
                            </div>
                            <div class="form-group">
                                <label>
                                    <input
                                        type="checkbox"
                                        data-testid="admin-config-enable-import"
                                        checked={*enable_import}
                                        onchange={Callback::from(move |e: Event| {
                                            enable_import.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                        })}
                                    />
                                    {"Enable Imports"}
                                </label>
                            </div>

                            <button
                                type="submit"
                                class="btn btn-primary"
                                disabled={*saving}
                                data-testid="admin-config-submit"
                            >
                                { if *saving { "Saving..." } else { "Save Configuration" } }
                            </button>
                        </form>
                    }
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

#[function_component(AdminErrorsPage)]
pub fn admin_errors_page() -> Html {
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
                        <div class="card"><p>{"No server errors recorded."}</p></div>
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
                                            <td>{ &e.last_occurrence_at }</td>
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
                            <p><strong>{"First Seen: "}</strong>{ &item.created_at }</p>
                            <p><strong>{"Last Seen: "}</strong>{ &item.last_occurrence_at }</p>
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
