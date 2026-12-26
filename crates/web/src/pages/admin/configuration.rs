use koillection_shared::{AdminConfigurationDto, LocalGitServers, PublicGitServers};
use wasm_bindgen_futures::spawn_local;
use web_sys::File;
use yew::prelude::*;

use super::AdminPage;
use crate::api;
use crate::auth::{refresh_user, AuthContext};
use crate::branding::BrandingContext;
use crate::components::button::{Button, ButtonKind};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::drop_area::UploadButton;
use crate::components::field::{Checkbox, Radio, SaveBar, SavedMark, SelectField, TextField};
use crate::components::form::{Form, SaveError};
use crate::components::form_state::{use_edited, use_load};
use crate::components::icon::view_logo;
use crate::components::page_head::PageHead;
use crate::components::states::{Message, MessageKind};
use crate::components::toast::use_toaster;
use crate::logic::account_changes::configuration_changes;
use crate::logic::git_server_lists::{from_lines, lines};
use crate::router::Route;

/// Names that custom CSS can set, with what they colour. `tokens.css` says why the design has
/// others too.
const VARIABLES: [(&str, &str); 13] = [
    ("--primary", "buttons, links and what is chosen"),
    ("--primary-hover", "the same under the pointer"),
    ("--on-accent", "text on buttons"),
    ("--sidebar-bg", "menu, and the bars of a phone"),
    ("--sidebar-text", "text of the menu"),
    ("--bg", "background of the page"),
    ("--surface", "dialogs and menus that open"),
    ("--surface-alt", "boxes in a page"),
    ("--border", "lines"),
    ("--text", "text"),
    ("--text-muted", "text of less weight"),
    ("--danger", "errors and buttons that delete"),
    ("--coral", "headings of sections"),
];

#[function_component(AdminConfigurationPage)]
pub fn admin_configuration_page() -> Html {
    html! {
        <AdminPage
            title="Configuration"
            tab={Route::AdminConfiguration}
            test_id="admin-configuration-page"
        >
            <PageHead title="Configuration" />
            <LoadedConfiguration />
        </AdminPage>
    }
}

#[function_component(LoadedConfiguration)]
fn loaded_configuration() -> Html {
    let loader = use_load(api::fetch_admin_configuration);
    loader.view(|config| html! { <ConfigurationForm config={(*config).clone()} /> })
}

#[derive(Properties, PartialEq)]
struct ConfigurationFormProps {
    config: AdminConfigurationDto,
}

#[function_component(ConfigurationForm)]
fn configuration_form(props: &ConfigurationFormProps) -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let branding = use_context::<BrandingContext>().expect("BrandingContext must be provided");
    let toaster = use_toaster();
    // The values of the form when it was opened or last saved, and the current logo
    let saved = use_edited(|| props.config.clone());
    let draft = use_edited(|| props.config.clone());
    let saving = use_state(|| false);
    let has_saved = use_state(|| false);
    let error = use_state(|| Option::<String>::None);
    let confirm = use_state(|| None::<ConfirmRequest>);

    let on_submit = {
        let branding = branding.clone();
        let saved = saved.clone();
        let draft = draft.clone();
        let saving = saving.clone();
        let has_saved = has_saved.clone();
        let error = error.clone();
        Callback::from(move |()| {
            saving.set(true);
            has_saved.set(false);
            error.set(None);

            let mut now = (*draft).clone();
            let payload = configuration_changes(&saved, &now);
            let auth = auth.clone();
            let branding = branding.clone();
            let saved = saved.clone();
            let draft = draft.clone();
            let saving = saving.clone();
            let has_saved = has_saved.clone();
            let error = error.clone();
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
                        has_saved.set(true);
                        // The menu depends on the features of the instance
                        refresh_user(auth).await;
                    }
                    Err(err) => error.set(Some(err)),
                }
                saving.set(false);
            });
        })
    };

    let on_logo = {
        let branding = branding.clone();
        let saved = saved.clone();
        let error = error.clone();
        let toaster = toaster.clone();
        Callback::from(move |file: File| {
            let branding = branding.clone();
            let saved = saved.clone();
            let error = error.clone();
            let toaster = toaster.clone();
            error.set(None);
            spawn_local(async move {
                match api::upload_admin_logo(&file).await {
                    Ok(updated) => {
                        saved.edit(|saved| saved.app_logo = updated.app_logo);
                        branding.refresh.emit(());
                        toaster.show("Logo saved.");
                    }
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };
    let on_logo_delete = {
        let saved = saved.clone();
        let error = error.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let branding = branding.clone();
            let saved = saved.clone();
            let error = error.clone();
            let toaster = toaster.clone();
            confirm.set(Some(ConfirmRequest::new(
                "Remove the app logo?",
                "The default logo is shown to all users again.",
                "Remove logo",
                move || {
                    let branding = branding.clone();
                    let saved = saved.clone();
                    let error = error.clone();
                    let toaster = toaster.clone();
                    async move {
                        error.set(None);
                        let updated = api::delete_admin_logo().await?;
                        saved.edit(|saved| saved.app_logo = updated.app_logo);
                        branding.refresh.emit(());
                        toaster.show("Logo removed.");
                        Ok(())
                    }
                },
            )));
        })
    };

    let on_text = |set: fn(&mut AdminConfigurationDto, String)| {
        let draft = draft.clone();
        Callback::from(move |text| draft.edit(move |draft| set(draft, text)))
    };
    let on_toggle = |set: fn(&mut AdminConfigurationDto, bool)| {
        let draft = draft.clone();
        Callback::from(move |on| draft.edit(move |draft| set(draft, on)))
    };
    let on_choice = |set: fn(&mut AdminConfigurationDto)| {
        let draft = draft.clone();
        Callback::from(move |()| draft.edit(set))
    };
    let is_saved = {
        let mut form = (*draft).clone();
        form.app_logo.clone_from(&saved.app_logo);
        form == *saved
    };
    let thumbnails = draft.thumbnails_format.as_deref().unwrap_or_default();
    let servers = &draft.git_export_servers;

    html! {
        <>
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="admin-config-error" />
            }
            <Form onsubmit={on_submit} test_id="admin-config-form">
                <TextField
                    id="admin_config_app_name"
                    label="Name of the app"
                    placeholder="Koillection"
                    help="Everybody sees it in the menu, on the sign-in page and in the tab of the browser."
                    value={draft.app_name.clone().unwrap_or_default()}
                    oninput={on_text(|config, text| config.app_name = Some(text))}
                    test_id="admin-config-app-name"
                />
                <div class="f">
                    <div class="lb"><b>{"Logo"}</b></div>
                    <div class="own-logo">
                        <span>
                            if let Some(ref logo) = saved.app_logo {
                                <img
                                    class="logo"
                                    src={format!("/{logo}")}
                                    alt="Logo of the app"
                                    data-testid="admin-config-logo-img"
                                />
                            } else {
                                { view_logo() }
                            }
                        </span>
                        <div class="act">
                            <UploadButton id="admin-logo" onfile={on_logo} test_id="admin-config-logo-input">
                                { if saved.app_logo.is_some() { "Replace logo" } else { "Choose logo" } }
                            </UploadButton>
                            if saved.app_logo.is_some() {
                                <Button
                                    kind={ButtonKind::Text}
                                    onclick={on_logo_delete}
                                    test_id="admin-config-logo-delete"
                                >
                                    {"Remove"}
                                </Button>
                            }
                        </div>
                    </div>
                </div>
                <SelectField
                    id="admin_config_thumbnails_format"
                    label="Format of thumbnails"
                    value={thumbnails.to_string()}
                    onchange={on_text(|config, text| config.thumbnails_format = Some(text))}
                    test_id="admin-config-thumbnails-format"
                >
                    { for [
                        ("", "Same as the image"),
                        ("jpeg", "JPEG"),
                        ("png", "PNG"),
                        ("webp", "WebP"),
                        ("avif", "AVIF"),
                    ].into_iter().map(|(value, label)| html! {
                        <option {value} selected={thumbnails == value}>{ label }</option>
                    }) }
                </SelectField>

                <section>
                    <h2>{"Features"}</h2>
                    <Checkbox
                        label="Import from CSV"
                        checked={draft.enable_import}
                        onchange={on_toggle(|config, on| config.enable_import = on)}
                        test_id="admin-config-enable-import"
                    />
                    <Checkbox
                        label="Scraping"
                        help="Lets users read names, images and prices from web pages. The server opens these pages."
                        checked={draft.enable_scraping}
                        onchange={on_toggle(|config, on| config.enable_scraping = on)}
                        test_id="admin-config-enable-scraping"
                    />
                    <Checkbox
                        label="Metrics for monitoring"
                        help="For Prometheus, at the address /api/metrics."
                        checked={draft.enable_metrics}
                        onchange={on_toggle(|config, on| config.enable_metrics = on)}
                        test_id="admin-config-enable-metrics"
                    />
                </section>

                <section>
                    <h2>{"Git servers for exports"}</h2>
                    <p class="intro">
                        {"Where all users may send their exported website. Public servers are reached only with https on port 443, or ssh on port 22 or 443. Cloud metadata and link-local addresses are always blocked."}
                    </p>
                    <fieldset>
                        <legend>{"Public servers"}</legend>
                        <Radio
                            name="git-public"
                            label="Any public server"
                            checked={servers.public == PublicGitServers::All}
                            onchange={on_choice(|config| config.git_export_servers.public = PublicGitServers::All)}
                            test_id="admin-config-git-public-all"
                        />
                        <Radio
                            name="git-public"
                            label="Only these servers"
                            checked={servers.public == PublicGitServers::Listed}
                            onchange={on_choice(|config| config.git_export_servers.public = PublicGitServers::Listed)}
                            test_id="admin-config-git-public-listed"
                        />
                    </fieldset>
                    if servers.public == PublicGitServers::Listed {
                        <TextField
                            id="admin_config_git_public_list"
                            kind="textarea"
                            label="Allowed public servers, one per line"
                            placeholder="github.com"
                            value={lines(&servers.public_list)}
                            oninput={on_text(|config, text| config.git_export_servers.public_list = from_lines(&text))}
                            test_id="admin-config-git-public-list"
                        />
                    }
                    <fieldset>
                        <legend>{"Servers in the local network"}</legend>
                        <Radio
                            name="git-local"
                            label="None"
                            checked={servers.local == LocalGitServers::None}
                            onchange={on_choice(|config| config.git_export_servers.local = LocalGitServers::None)}
                            test_id="admin-config-git-local-none"
                        />
                        <Radio
                            name="git-local"
                            label="Only these servers"
                            checked={servers.local == LocalGitServers::Listed}
                            onchange={on_choice(|config| config.git_export_servers.local = LocalGitServers::Listed)}
                            test_id="admin-config-git-local-listed"
                        />
                        <Radio
                            name="git-local"
                            label="Any local server"
                            checked={servers.local == LocalGitServers::All}
                            onchange={on_choice(|config| config.git_export_servers.local = LocalGitServers::All)}
                            test_id="admin-config-git-local-all"
                        />
                    </fieldset>
                    if servers.local != LocalGitServers::None {
                        <Message kind={MessageKind::Warning} test_id="admin-config-git-local-warning">
                            {"Users can then make this server connect to your local network. Allowed local servers can also be used over http://, which sends access tokens unencrypted."}
                        </Message>
                        <TextField
                            id="admin_config_git_local_list"
                            kind="textarea"
                            label={if servers.local == LocalGitServers::All {
                                "Allowed addresses of this server itself, one per line"
                            } else {
                                "Allowed local servers, one per line"
                            }}
                            placeholder={if servers.local == LocalGitServers::All { "localhost:3000" } else { "nas.lan:3000" }}
                            value={lines(&servers.local_list)}
                            oninput={on_text(|config, text| config.git_export_servers.local_list = from_lines(&text))}
                            test_id="admin-config-git-local-list"
                        />
                    }
                    if servers.public == PublicGitServers::Listed || servers.local != LocalGitServers::None {
                        <ul class="help" data-testid="admin-config-git-list-help">
                            <li>{"An entry without a port allows every port of that server. Add a port, such as nas.lan:3000, to allow only that one."}</li>
                            <li>{"*.example.com allows all names below example.com, but not example.com itself. Add both if you need both."}</li>
                            <li>{"This server's own loopback address, such as localhost or 127.0.0.1, works only if it is in the list of local servers under exactly the name used in the repository URL. \"Any local server\" and entries with * do not include it."}</li>
                        </ul>
                    }
                </section>

                <section>
                    <h2>{"Your own styles"}</h2>
                    <TextField
                        id="admin_config_light_css"
                        kind="textarea"
                        label="CSS for light mode"
                        optional=true
                        placeholder=":root { --primary: #7a3e9d; }"
                        value={draft.custom_light_theme_css.clone().unwrap_or_default()}
                        oninput={on_text(|config, text| config.custom_light_theme_css = Some(text))}
                        test_id="admin-config-light-css"
                    />
                    <TextField
                        id="admin_config_dark_css"
                        kind="textarea"
                        label="CSS for dark mode"
                        optional=true
                        placeholder=":root { --primary: #c79be0; }"
                        value={draft.custom_dark_theme_css.clone().unwrap_or_default()}
                        oninput={on_text(|config, text| config.custom_dark_theme_css = Some(text))}
                        test_id="admin-config-dark-css"
                    />
                    <details class="box">
                        <summary>{"Variables that you can set"}</summary>
                        <p>{"Set them for :root. Other CSS works too, but an update of Koillection can change what it applies to."}</p>
                        <dl class="pairs">
                            { for VARIABLES.into_iter().map(|(name, use_for)| html! {
                                <><dt><code>{ name }</code></dt><dd>{ use_for }</dd></>
                            }) }
                        </dl>
                    </details>
                </section>

                <SaveBar>
                    <Button
                        kind={ButtonKind::Main}
                        submit=true
                        busy={*saving}
                        test_id="admin-config-submit"
                    >
                        { if *saving { "Saving..." } else { "Save configuration" } }
                    </Button>
                    <SavedMark shown={*has_saved && is_saved} test_id="admin-config-success" />
                </SaveBar>
            </Form>
            <ConfirmDialog request={confirm} />
        </>
    }
}
