use koillection_shared::{MeDto, MeUpdateRequest, UserSummary};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;

use crate::api;
use crate::auth::{AuthAction, AuthContext};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::layout::AppLayout;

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
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let me = use_state(|| Option::<MeDto>::None);
    let loading = use_state(|| true);
    let saving = use_state(|| false);
    let error = use_state(|| Option::<String>::None);
    let success = use_state(|| Option::<String>::None);
    let confirm = use_state(|| None::<ConfirmRequest>);

    let username = use_state(String::new);
    let email = use_state(String::new);
    let password = use_state(String::new);
    let current_password = use_state(String::new);
    let timezone = use_state(|| "UTC".to_string());
    let date_format = use_state(|| "Y-m-d".to_string());
    let currency = use_state(|| "EUR".to_string());

    {
        let me = me.clone();
        let loading = loading.clone();
        let error = error.clone();
        let username = username.clone();
        let email = email.clone();
        let timezone = timezone.clone();
        let date_format = date_format.clone();
        let currency = currency.clone();
        use_effect_with((), move |()| {
            spawn_local(async move {
                match api::fetch_me().await {
                    Ok(data) => {
                        username.set(data.username.clone());
                        email.set(data.email.clone());
                        timezone.set(data.timezone.clone());
                        date_format.set(data.date_format.clone());
                        currency.set(data.currency.clone());
                        me.set(Some(data));
                    }
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    let on_submit = {
        let auth = auth.clone();
        let me = me.clone();
        let saving = saving.clone();
        let error = error.clone();
        let success = success.clone();
        let username = username.clone();
        let email = email.clone();
        let password = password.clone();
        let current_password = current_password.clone();
        let timezone = timezone.clone();
        let date_format = date_format.clone();
        let currency = currency.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            saving.set(true);
            error.set(None);
            success.set(None);

            let pw_opt = if password.trim().is_empty() {
                None
            } else {
                Some((*password).clone())
            };

            let payload = MeUpdateRequest {
                username: Some((*username).clone()),
                email: Some((*email).clone()),
                password: pw_opt,
                current_password: Some((*current_password).clone()).filter(|pw| !pw.is_empty()),
                timezone: Some((*timezone).clone()),
                date_format: Some((*date_format).clone()),
                currency: Some((*currency).clone()),
                ..Default::default()
            };

            let auth = auth.clone();
            let me = me.clone();
            let saving = saving.clone();
            let error = error.clone();
            let success = success.clone();
            let password = password.clone();
            let current_password = current_password.clone();
            spawn_local(async move {
                match api::update_me(&payload).await {
                    Ok(updated) => {
                        auth.dispatch(AuthAction::SetUser(me_to_summary(&updated)));
                        me.set(Some(updated));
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
        let me = me.clone();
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
            let me = me.clone();
            let error = error.clone();
            let success = success.clone();
            error.set(None);
            success.set(None);
            spawn_local(async move {
                match api::upload_me_avatar(&file).await {
                    Ok(updated) => {
                        auth.dispatch(AuthAction::SetUser(me_to_summary(&updated)));
                        me.set(Some(updated));
                        success.set(Some("Avatar updated.".to_string()));
                    }
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };

    let on_avatar_delete = {
        let auth = auth.clone();
        let me = me.clone();
        let error = error.clone();
        let success = success.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let auth = auth.clone();
            let me = me.clone();
            let error = error.clone();
            let success = success.clone();
            confirm.set(Some(ConfirmRequest::new(
                "Remove your avatar?",
                "The uploaded picture is deleted.",
                "Remove Avatar",
                move || {
                    let auth = auth.clone();
                    let me = me.clone();
                    let error = error.clone();
                    let success = success.clone();
                    async move {
                        error.set(None);
                        success.set(None);
                        let updated = api::delete_me_avatar().await?;
                        auth.dispatch(AuthAction::SetUser(me_to_summary(&updated)));
                        me.set(Some(updated));
                        success.set(Some("Avatar removed.".to_string()));
                        Ok(())
                    }
                },
            )));
        })
    };

    html! {
        <AppLayout title="Profile">
            <div class="page-container" data-testid="profile-page">
                <div class="page-header">
                    <h1>{"Profile"}</h1>
                </div>

                if *loading {
                    <p>{"Loading profile..."}</p>
                } else {
                    if let Some(ref err) = *error {
                        <div class="error-banner" data-testid="profile-error">{ err }</div>
                    }
                    if let Some(ref msg) = *success {
                        <div class="success-banner" data-testid="profile-success">{ msg }</div>
                    }

                    if let Some(ref user) = *me {
                        <div class="card" style="margin-bottom: 1.5rem;">
                            <h3>{"Avatar & Storage"}</h3>
                            <div style="display: flex; align-items: center; gap: 1rem; margin-top: 0.75rem;">
                                if let Some(ref avatar_path) = user.avatar {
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
                                    if user.avatar.is_some() {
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
                                            format_bytes(user.used_disk_space),
                                            format_bytes(user.disk_space_allowed.max(0) as u64)
                                        ) }
                                    </p>
                                </div>
                            </div>
                        </div>
                    }

                    <form class="card" data-testid="profile-form" onsubmit={on_submit}>
                        <div class="form-row">
                            <div class="form-group">
                                <label for="profile_username">{"Username"}</label>
                                <input
                                    id="profile_username"
                                    type="text"
                                    required=true
                                    data-testid="profile-username-input"
                                    value={(*username).clone()}
                                    oninput={Callback::from(move |e: InputEvent| {
                                        username.set(e.target_unchecked_into::<HtmlInputElement>().value());
                                    })}
                                />
                            </div>
                            <div class="form-group">
                                <label for="profile_email">{"Email"}</label>
                                <input
                                    id="profile_email"
                                    type="email"
                                    required=true
                                    data-testid="profile-email-input"
                                    value={(*email).clone()}
                                    oninput={Callback::from(move |e: InputEvent| {
                                        email.set(e.target_unchecked_into::<HtmlInputElement>().value());
                                    })}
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
                                    onchange={{
                                        let timezone = timezone.clone();
                                        Callback::from(move |e: Event| {
                                            timezone.set(e.target_unchecked_into::<HtmlSelectElement>().value());
                                        })
                                    }}
                                >
                                    { for TIMEZONES.iter().map(|tz| html! {
                                        <option value={*tz} selected={*timezone == *tz}>{ *tz }</option>
                                    }) }
                                </select>
                            </div>
                            <div class="form-group">
                                <label for="profile_date_format">{"Date Format"}</label>
                                <select
                                    id="profile_date_format"
                                    data-testid="profile-date-format-select"
                                    onchange={{
                                        let date_format = date_format.clone();
                                        Callback::from(move |e: Event| {
                                            date_format.set(e.target_unchecked_into::<HtmlSelectElement>().value());
                                        })
                                    }}
                                >
                                    { for DATE_FORMATS.iter().map(|(fmt, label)| html! {
                                        <option value={*fmt} selected={*date_format == *fmt}>{ *label }</option>
                                    }) }
                                </select>
                            </div>
                            <div class="form-group">
                                <label for="profile_currency">{"Currency"}</label>
                                <select
                                    id="profile_currency"
                                    data-testid="profile-currency-select"
                                    onchange={{
                                        let currency = currency.clone();
                                        Callback::from(move |e: Event| {
                                            currency.set(e.target_unchecked_into::<HtmlSelectElement>().value());
                                        })
                                    }}
                                >
                                    { for CURRENCIES.iter().map(|cur| html! {
                                        <option value={*cur} selected={*currency == *cur}>{ *cur }</option>
                                    }) }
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
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}
