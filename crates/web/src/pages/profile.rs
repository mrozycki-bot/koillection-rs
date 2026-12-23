use koillection_shared::{MeDto, MeUpdateRequest, UserSummary};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;

use crate::api;
use crate::auth::{AuthAction, AuthContext};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::form_state::{unlisted_option, use_edited, use_load, Edited};
use crate::components::layout::AppLayout;
use crate::logic::account_changes::me_changes;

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

const DATE_FORMATS: [(&str, &str); 4] = [
    ("Y-m-d", "YYYY-MM-DD (2026-01-31)"),
    ("d/m/Y", "DD/MM/YYYY (31/01/2026)"),
    ("m/d/Y", "MM/DD/YYYY (01/31/2026)"),
    ("d.m.Y", "DD.MM.YYYY (31.01.2026)"),
];

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.2} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn me_to_summary(me: &MeDto) -> UserSummary {
    UserSummary {
        id: me.id.clone(),
        username: me.username.clone(),
        email: me.email.clone(),
        roles: me.roles.clone(),
        avatar: me.avatar.clone(),
        theme: me.theme.clone(),
        locale: me.locale.clone(),
        currency: me.currency.clone(),
        visibility: me.visibility.clone(),
    }
}

#[function_component(ProfilePage)]
pub fn profile_page() -> Html {
    let loader = use_load(api::fetch_me);

    html! {
        <AppLayout title="Profile">
            <div class="page-container" data-testid="profile-page">
                <div class="page-header">
                    <h1>{"Profile"}</h1>
                </div>
                { loader.view(|me| html! { <ProfileForm me={(*me).clone()} /> }) }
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
    // The values of the form when it was opened or last saved, and the current avatar
    let saved = use_edited(|| props.me.clone());
    let draft = use_edited(|| props.me.clone());
    let password = use_state(String::new);
    let current_password = use_state(String::new);
    let saving = use_state(|| false);
    let error = use_state(|| Option::<String>::None);
    let success = use_state(|| Option::<String>::None);
    let confirm = use_state(|| None::<ConfirmRequest>);

    let on_submit = {
        let auth = auth.clone();
        let saved = saved.clone();
        let draft = draft.clone();
        let saving = saving.clone();
        let error = error.clone();
        let success = success.clone();
        let password = password.clone();
        let current_password = current_password.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            saving.set(true);
            error.set(None);
            success.set(None);

            let now = (*draft).clone();
            let payload = MeUpdateRequest {
                password: Some((*password).clone()).filter(|pw| !pw.trim().is_empty()),
                current_password: Some((*current_password).clone()).filter(|pw| !pw.is_empty()),
                ..me_changes(&saved, &now)
            };

            let auth = auth.clone();
            let saved = saved.clone();
            let saving = saving.clone();
            let error = error.clone();
            let success = success.clone();
            let password = password.clone();
            let current_password = current_password.clone();
            spawn_local(async move {
                match api::update_me(&payload).await {
                    Ok(updated) => {
                        auth.dispatch(AuthAction::SetUser(me_to_summary(&updated)));
                        saved.edit(|saved| *saved = now);
                        set_avatar(&saved, updated);
                        password.set(String::new());
                        current_password.set(String::new());
                        success.set(Some("Profile saved successfully.".to_string()));
                    }
                    Err(err) => error.set(Some(err)),
                }
                saving.set(false);
            });
        })
    };

    let on_avatar_change = {
        let auth = auth.clone();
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
            let auth = auth.clone();
            let saved = saved.clone();
            let error = error.clone();
            let success = success.clone();
            error.set(None);
            success.set(None);
            spawn_local(async move {
                match api::upload_me_avatar(&file).await {
                    Ok(updated) => {
                        auth.dispatch(AuthAction::SetUser(me_to_summary(&updated)));
                        set_avatar(&saved, updated);
                        success.set(Some("Avatar updated.".to_string()));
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
        let success = success.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let auth = auth.clone();
            let saved = saved.clone();
            let error = error.clone();
            let success = success.clone();
            confirm.set(Some(ConfirmRequest::new(
                "Remove your avatar?",
                "The uploaded picture is deleted.",
                "Remove Avatar",
                move || {
                    let auth = auth.clone();
                    let saved = saved.clone();
                    let error = error.clone();
                    let success = success.clone();
                    async move {
                        error.set(None);
                        success.set(None);
                        let updated = api::delete_me_avatar().await?;
                        auth.dispatch(AuthAction::SetUser(me_to_summary(&updated)));
                        set_avatar(&saved, updated);
                        success.set(Some("Avatar removed.".to_string()));
                        Ok(())
                    }
                },
            )));
        })
    };

    let on_input = |set: fn(&mut MeDto, String)| {
        let draft = draft.clone();
        Callback::from(move |e: InputEvent| {
            let text = e.target_unchecked_into::<HtmlInputElement>().value();
            draft.edit(move |draft| set(draft, text));
        })
    };
    let on_select = |set: fn(&mut MeDto, String)| {
        let draft = draft.clone();
        Callback::from(move |e: Event| {
            let value = e.target_unchecked_into::<HtmlSelectElement>().value();
            draft.edit(move |me| set(me, value));
        })
    };

    html! {
        <>
            if let Some(ref err) = *error {
                <div class="error-banner" data-testid="profile-error">{ err }</div>
            }
            if let Some(ref msg) = *success {
                <div class="success-banner" data-testid="profile-success">{ msg }</div>
            }

            <div class="card" style="margin-bottom: 1.5rem;">
                <h3>{"Avatar & Storage"}</h3>
                <div style="display: flex; align-items: center; gap: 1rem; margin-top: 0.75rem;">
                    if let Some(ref avatar_path) = saved.avatar {
                        <img
                            src={format!("/{avatar_path}")}
                            alt="User avatar"
                            style="width: 72px; height: 72px; border-radius: 50%; object-fit: cover;"
                            data-testid="profile-avatar-img"
                        />
                    } else {
                        <div class="badge">{"No avatar"}</div>
                    }
                    <div>
                        <input
                            type="file"
                            accept="image/png,image/jpeg,image/webp"
                            data-testid="profile-avatar-input"
                            onchange={on_avatar_change}
                        />
                        if saved.avatar.is_some() {
                            <button
                                type="button"
                                class="btn btn-danger btn-sm"
                                data-testid="profile-avatar-delete"
                                onclick={on_avatar_delete}
                            >
                                {"Remove Avatar"}
                            </button>
                        }
                        <p style="margin-top: 0.5rem; color: var(--text-muted); font-size: 0.875rem;">
                            { format!(
                                "Disk space used: {} / {}",
                                format_bytes(saved.used_disk_space),
                                format_bytes(saved.disk_space_allowed.max(0) as u64)
                            ) }
                        </p>
                    </div>
                </div>
            </div>

            <form class="card" data-testid="profile-form" onsubmit={on_submit}>
                <div class="form-row">
                    <div class="form-group">
                        <label for="profile_username">{"Username"}</label>
                        <input
                            id="profile_username"
                            type="text"
                            required=true
                            data-testid="profile-username-input"
                            value={draft.username.clone()}
                            oninput={on_input(|draft, text| draft.username = text)}
                        />
                    </div>
                    <div class="form-group">
                        <label for="profile_email">{"Email"}</label>
                        <input
                            id="profile_email"
                            type="email"
                            required=true
                            data-testid="profile-email-input"
                            value={draft.email.clone()}
                            oninput={on_input(|draft, text| draft.email = text)}
                        />
                    </div>
                </div>

                <div class="form-group">
                    <label for="profile_password">{"New Password (leave blank to keep current)"}</label>
                    <input
                        id="profile_password"
                        type="password"
                        autocomplete="new-password"
                        data-testid="profile-password-input"
                        value={(*password).clone()}
                        oninput={Callback::from(move |e: InputEvent| {
                            password.set(e.target_unchecked_into::<HtmlInputElement>().value());
                        })}
                    />
                </div>

                <div class="form-group">
                    <label for="profile_current_password">
                        {"Current Password (needed to change your password or email)"}
                    </label>
                    <input
                        id="profile_current_password"
                        type="password"
                        autocomplete="current-password"
                        data-testid="profile-current-password-input"
                        value={(*current_password).clone()}
                        oninput={Callback::from(move |e: InputEvent| {
                            current_password.set(e.target_unchecked_into::<HtmlInputElement>().value());
                        })}
                    />
                </div>

                <div class="form-row">
                    <div class="form-group">
                        <label for="profile_timezone">{"Timezone"}</label>
                        <select
                            id="profile_timezone"
                            data-testid="profile-timezone-select"
                            onchange={on_select(|me, value| me.timezone = value)}
                        >
                            { for TIMEZONES.iter().map(|tz| html! {
                                <option value={*tz} selected={draft.timezone == *tz}>{ *tz }</option>
                            }) }
                            { unlisted_option(draft.timezone.as_str(), TIMEZONES.iter().copied(), &draft.timezone) }
                        </select>
                    </div>
                    <div class="form-group">
                        <label for="profile_date_format">{"Date Format"}</label>
                        <select
                            id="profile_date_format"
                            data-testid="profile-date-format-select"
                            onchange={on_select(|me, value| me.date_format = value)}
                        >
                            { for DATE_FORMATS.iter().map(|(fmt, label)| html! {
                                <option value={*fmt} selected={draft.date_format == *fmt}>{ *label }</option>
                            }) }
                            { unlisted_option(draft.date_format.as_str(), DATE_FORMATS.iter().map(|(format, _)| *format), &draft.date_format) }
                        </select>
                    </div>
                    <div class="form-group">
                        <label for="profile_currency">{"Currency"}</label>
                        <select
                            id="profile_currency"
                            data-testid="profile-currency-select"
                            onchange={on_select(|me, value| me.currency = value)}
                        >
                            { for CURRENCIES.iter().map(|cur| html! {
                                <option value={*cur} selected={draft.currency == *cur}>{ *cur }</option>
                            }) }
                            { unlisted_option(draft.currency.as_str(), CURRENCIES.iter().copied(), &draft.currency) }
                        </select>
                    </div>
                </div>

                <button
                    type="submit"
                    class="btn btn-primary"
                    disabled={*saving}
                    data-testid="profile-submit"
                >
                    { if *saving { "Saving..." } else { "Save Profile" } }
                </button>
            </form>
            <ConfirmDialog request={confirm} />
        </>
    }
}
