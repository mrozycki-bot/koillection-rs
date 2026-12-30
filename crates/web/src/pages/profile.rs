use koillection_shared::{MeDto, MeUpdateRequest, DATE_FORMATS};
use wasm_bindgen_futures::spawn_local;
use web_sys::File;
use yew::prelude::*;

use crate::api;
use crate::auth::{AuthAction, AuthContext};
use crate::components::button::{Button, ButtonKind};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::drop_area::UploadButton;
use crate::components::field::{SaveBar, SavedMark, SelectField, TextField, PASSWORD_RULE};
use crate::components::form::{Form, SaveError};
use crate::components::form_state::{unlisted_option, use_edited, use_load, Edited};
use crate::components::layout::AppLayout;
use crate::components::marks::view_progress;
use crate::components::page_head::PageHead;
use crate::components::toast::use_toaster;
use crate::logic::account_changes::me_changes;
use crate::logic::format::{format_bytes, format_day};
use crate::pages::oidc_link::OidcLink;
use crate::pages::settings::view_account_tabs;
use crate::router::Route;

const CURRENCIES: [&str; 10] = [
    "EUR", "USD", "GBP", "CAD", "AUD", "CHF", "JPY", "PLN", "SEK", "BRL",
];

const TIMEZONES: [&str; 12] = [
    "UTC",
    "Europe/Paris",
    "Europe/London",
    "Europe/Berlin",
    "Europe/Warsaw",
    "America/New_York",
    "America/Chicago",
    "America/Los_Angeles",
    "America/Toronto",
    "America/Sao_Paulo",
    "Asia/Tokyo",
    "Australia/Sydney",
];

/// For example `DD/MM/YYYY (31/01/2026)`.
fn date_format_label(format: &str) -> String {
    let pattern = format
        .replace('Y', "YYYY")
        .replace('m', "MM")
        .replace('d', "DD");
    let example = format_day("2026-01-31", format).unwrap_or_default();
    format!("{pattern} ({example})")
}

#[function_component(ProfilePage)]
pub fn profile_page() -> Html {
    let loader = use_load(api::fetch_me);
    html! {
        <AppLayout title="Profile">
            { view_account_tabs(Route::Profile) }
            <div data-testid="profile-page">
                <PageHead title="Profile" />
                { loader.view(|me| html! { <ProfileForm me={(*me).clone()} /> }) }
                <OidcLink />
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct ProfileFormProps {
    me: MeDto,
}

/// Takes over the avatar, and nothing else, because the form may have unsaved changes.
fn set_avatar(saved: &Edited<MeDto>, updated: MeDto) {
    saved.edit(move |saved| {
        saved.avatar = updated.avatar;
        saved.used_disk_space = updated.used_disk_space;
    });
}

#[function_component(ProfileForm)]
fn profile_form(props: &ProfileFormProps) -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let toaster = use_toaster();
    // The values of the form when it was opened or last saved, and the current avatar
    let saved = use_edited(|| props.me.clone());
    let draft = use_edited(|| props.me.clone());
    let password = use_state(String::new);
    let current_password = use_state(String::new);
    let saving = use_state(|| false);
    let has_saved = use_state(|| false);
    let error = use_state(|| Option::<String>::None);
    let confirm = use_state(|| None::<ConfirmRequest>);

    let on_submit = {
        let auth = auth.clone();
        let saved = saved.clone();
        let draft = draft.clone();
        let saving = saving.clone();
        let has_saved = has_saved.clone();
        let error = error.clone();
        let password = password.clone();
        let current_password = current_password.clone();
        Callback::from(move |()| {
            saving.set(true);
            has_saved.set(false);
            error.set(None);

            let now = (*draft).clone();
            let payload = MeUpdateRequest {
                password: Some((*password).clone()).filter(|pw| !pw.trim().is_empty()),
                current_password: Some((*current_password).clone()).filter(|pw| !pw.is_empty()),
                ..me_changes(&saved, &now)
            };

            let auth = auth.clone();
            let saved = saved.clone();
            let saving = saving.clone();
            let has_saved = has_saved.clone();
            let error = error.clone();
            let password = password.clone();
            let current_password = current_password.clone();
            spawn_local(async move {
                match api::update_me(&payload).await {
                    Ok(updated) => {
                        auth.dispatch(AuthAction::SetUser((&updated).into()));
                        saved.edit(|saved| *saved = now);
                        set_avatar(&saved, updated);
                        password.set(String::new());
                        current_password.set(String::new());
                        has_saved.set(true);
                    }
                    Err(err) => error.set(Some(err)),
                }
                saving.set(false);
            });
        })
    };

    let on_avatar = {
        let auth = auth.clone();
        let saved = saved.clone();
        let error = error.clone();
        let toaster = toaster.clone();
        Callback::from(move |file: File| {
            let auth = auth.clone();
            let saved = saved.clone();
            let error = error.clone();
            let toaster = toaster.clone();
            error.set(None);
            spawn_local(async move {
                match api::upload_me_avatar(&file).await {
                    Ok(updated) => {
                        auth.dispatch(AuthAction::SetUser((&updated).into()));
                        set_avatar(&saved, updated);
                        toaster.show("Picture saved.");
                    }
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };
    let on_avatar_delete = {
        let auth = auth.clone();
        let saved = saved.clone();
        let error = error.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let auth = auth.clone();
            let saved = saved.clone();
            let error = error.clone();
            let toaster = toaster.clone();
            confirm.set(Some(ConfirmRequest::new(
                "Remove your avatar?",
                "The uploaded picture is deleted.",
                "Remove picture",
                move || {
                    let auth = auth.clone();
                    let saved = saved.clone();
                    let error = error.clone();
                    let toaster = toaster.clone();
                    async move {
                        error.set(None);
                        let updated = api::delete_me_avatar().await?;
                        auth.dispatch(AuthAction::SetUser((&updated).into()));
                        set_avatar(&saved, updated);
                        toaster.show("Picture removed.");
                        Ok(())
                    }
                },
            )));
        })
    };

    let on_text = |set: fn(&mut MeDto, String)| {
        let draft = draft.clone();
        Callback::from(move |text| draft.edit(move |me| set(me, text)))
    };
    // The avatar and its size are saved at once, so they are never a change of the form
    let is_saved = {
        let mut form = (*draft).clone();
        form.avatar.clone_from(&saved.avatar);
        form.used_disk_space = saved.used_disk_space;
        form == *saved && password.is_empty() && current_password.is_empty()
    };
    let disk_space = saved.disk_space_allowed.max(0);
    let initial = saved
        .username
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string());

    html! {
        <>
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="profile-error" />
            }
            <Form onsubmit={on_submit} test_id="profile-form">
                <div class="own-picture">
                    if let Some(ref avatar) = saved.avatar {
                        <img src={format!("/{avatar}")} alt="Your picture" data-testid="profile-avatar-img" />
                    } else {
                        <span aria-hidden="true">{ initial }</span>
                    }
                    <div class="act">
                        <UploadButton id="profile-avatar" onfile={on_avatar} test_id="profile-avatar-input">
                            { if saved.avatar.is_some() { "Replace picture" } else { "Choose picture" } }
                        </UploadButton>
                        if saved.avatar.is_some() {
                            <Button
                                kind={ButtonKind::Text}
                                onclick={on_avatar_delete}
                                test_id="profile-avatar-delete"
                            >
                                {"Remove"}
                            </Button>
                        }
                    </div>
                </div>
                <div class="g2">
                    <TextField
                        id="profile_username"
                        label="Username"
                        required=true
                        autocomplete="username"
                        verbatim=true
                        value={draft.username.clone()}
                        oninput={on_text(|me, text| me.username = text)}
                        test_id="profile-username-input"
                    />
                    <TextField
                        id="profile_email"
                        label="Email"
                        kind="email"
                        required=true
                        autocomplete="email"
                        help="A change needs your current password, see below."
                        value={draft.email.clone()}
                        oninput={on_text(|me, text| me.email = text)}
                        test_id="profile-email-input"
                    />
                </div>
                <div class="f">
                    { view_progress("Disk space used", saved.used_disk_space as f64, disk_space as f64) }
                    <p class="help">
                        { format!(
                            "Disk space used: {} / {}",
                            format_bytes(saved.used_disk_space),
                            format_bytes(disk_space as u64)
                        ) }
                    </p>
                </div>

                <section>
                    <h2>{"Region"}</h2>
                    <div class="g3">
                        <SelectField
                            id="profile_timezone"
                            label="Timezone"
                            value={draft.timezone.clone()}
                            onchange={on_text(|me, value| me.timezone = value)}
                            test_id="profile-timezone-select"
                        >
                            { for TIMEZONES.iter().map(|tz| html! {
                                <option value={*tz} selected={draft.timezone == *tz}>{ *tz }</option>
                            }) }
                            { unlisted_option(draft.timezone.as_str(), TIMEZONES.iter().copied(), &draft.timezone) }
                        </SelectField>
                        <SelectField
                            id="profile_date_format"
                            label="Dates"
                            value={draft.date_format.clone()}
                            onchange={on_text(|me, value| me.date_format = value)}
                            test_id="profile-date-format-select"
                        >
                            { for DATE_FORMATS.iter().map(|format| html! {
                                <option value={*format} selected={draft.date_format == *format}>
                                    { date_format_label(format) }
                                </option>
                            }) }
                            { unlisted_option(draft.date_format.as_str(), DATE_FORMATS.iter().copied(), &draft.date_format) }
                        </SelectField>
                        <SelectField
                            id="profile_currency"
                            label="Currency"
                            value={draft.currency.clone()}
                            onchange={on_text(|me, value| me.currency = value)}
                            test_id="profile-currency-select"
                        >
                            { for CURRENCIES.iter().map(|cur| html! {
                                <option value={*cur} selected={draft.currency == *cur}>{ *cur }</option>
                            }) }
                            { unlisted_option(draft.currency.as_str(), CURRENCIES.iter().copied(), &draft.currency) }
                        </SelectField>
                    </div>
                </section>

                <section>
                    <h2>{"Change password"}</h2>
                    <div class="g2">
                        <TextField
                            id="profile_current_password"
                            label="Current password"
                            kind="password"
                            autocomplete="current-password"
                            help="Needed for a new password or a new email address."
                            value={(*current_password).clone()}
                            oninput={Callback::from(move |text| current_password.set(text))}
                            test_id="profile-current-password-input"
                        />
                        <TextField
                            id="profile_password"
                            label="New password"
                            kind="password"
                            autocomplete="new-password"
                            help={format!("Leave empty to keep the current one. {PASSWORD_RULE}")}
                            value={(*password).clone()}
                            oninput={Callback::from(move |text| password.set(text))}
                            test_id="profile-password-input"
                        />
                    </div>
                </section>

                <SaveBar>
                    <Button
                        kind={ButtonKind::Main}
                        submit=true
                        busy={*saving}
                        test_id="profile-submit"
                    >
                        { if *saving { "Saving..." } else { "Save profile" } }
                    </Button>
                    <SavedMark shown={*has_saved && is_saved} test_id="profile-success" />
                </SaveBar>
            </Form>
            <ConfirmDialog request={confirm} />
        </>
    }
}
