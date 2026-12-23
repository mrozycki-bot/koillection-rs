use koillection_shared::{MeDto, UserSummary};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;

use crate::api;
use crate::auth::{AuthAction, AuthContext};
use crate::components::form_state::{unlisted_option, use_edited, use_load};
use crate::components::layout::AppLayout;
use crate::i18n::SUPPORTED_LOCALES;
use crate::logic::account_changes::me_changes;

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

#[function_component(SettingsPage)]
pub fn settings_page() -> Html {
    let loader = use_load(api::fetch_me);

    html! {
        <AppLayout title="Settings">
            <div class="page-container" data-testid="settings-page">
                <div class="page-header">
                    <h1>{"Settings"}</h1>
                </div>
                { loader.view(|me| html! { <SettingsForm me={(*me).clone()} /> }) }
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct SettingsFormProps {
    me: MeDto,
}

#[function_component(SettingsForm)]
fn settings_form(props: &SettingsFormProps) -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    // The values of the form when it was opened or last saved
    let saved = use_state(|| props.me.clone());
    let draft = use_edited(|| props.me.clone());
    let saving = use_state(|| false);
    let error = use_state(|| Option::<String>::None);
    let success = use_state(|| Option::<String>::None);

    let on_submit = {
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

            let now = (*draft).clone();
            let payload = me_changes(&saved, &now);
            let auth = auth.clone();
            let saved = saved.clone();
            let saving = saving.clone();
            let error = error.clone();
            let success = success.clone();
            spawn_local(async move {
                match api::update_me(&payload).await {
                    Ok(updated) => {
                        auth.dispatch(AuthAction::SetUser(me_to_summary(&updated)));
                        saved.set(now);
                        success.set(Some("Settings saved successfully.".to_string()));
                    }
                    Err(err) => error.set(Some(err)),
                }
                saving.set(false);
            });
        })
    };

    let on_select = |set: fn(&mut MeDto, String)| {
        let draft = draft.clone();
        Callback::from(move |e: Event| {
            let value = e.target_unchecked_into::<HtmlSelectElement>().value();
            draft.edit(move |me| set(me, value));
        })
    };
    let on_toggle = |set: fn(&mut MeDto, bool)| {
        let draft = draft.clone();
        Callback::from(move |e: Event| {
            let checked = e.target_unchecked_into::<HtmlInputElement>().checked();
            draft.edit(move |draft| set(draft, checked));
        })
    };

    html! {
        <>
            if let Some(ref err) = *error {
                <div class="error-banner" data-testid="settings-error">{ err }</div>
            }
            if let Some(ref msg) = *success {
                <div class="success-banner" data-testid="settings-success">{ msg }</div>
            }

            <form class="card" data-testid="settings-form" onsubmit={on_submit}>
                <h3>{"General Preferences"}</h3>
                <div class="form-row" style="margin-top: 0.75rem;">
                    <div class="form-group">
                        <label for="settings_visibility">{"Profile Visibility"}</label>
                        <select
                            id="settings_visibility"
                            data-testid="settings-visibility"
                            onchange={on_select(|me, value| me.visibility = value)}
                        >
                            <option value="public" selected={draft.visibility == "public"}>{"Public"}</option>
                            <option value="internal" selected={draft.visibility == "internal"}>{"Internal (Logged-in users)"}</option>
                            <option value="private" selected={draft.visibility == "private"}>{"Private"}</option>
                        </select>
                    </div>

                    <div class="form-group">
                        <label for="settings_theme">{"Theme"}</label>
                        <select
                            id="settings_theme"
                            data-testid="settings-theme"
                            onchange={on_select(|me, value| me.theme = value)}
                        >
                            <option value="browser" selected={draft.theme == "browser"}>{"Browser default"}</option>
                            <option value="light" selected={draft.theme == "light"}>{"Light"}</option>
                            <option value="dark" selected={draft.theme == "dark"}>{"Dark"}</option>
                        </select>
                    </div>

                    <div class="form-group">
                        <label for="settings_locale">{"Language"}</label>
                        <select
                            id="settings_locale"
                            data-testid="settings-locale"
                            onchange={on_select(|me, value| me.locale = value)}
                        >
                            { for SUPPORTED_LOCALES.iter().map(|(code, label)| html! {
                                <option value={*code} selected={draft.locale == *code}>{ *label }</option>
                            }) }
                            { unlisted_option(
                                draft.locale.as_str(),
                                SUPPORTED_LOCALES.iter().map(|(code, _)| *code),
                                &draft.locale,
                            ) }
                        </select>
                    </div>
                </div>

                <div class="form-row">
                    <div class="form-group">
                        <label for="settings_first_day">{"First Day of Week"}</label>
                        <select
                            id="settings_first_day"
                            data-testid="settings-first-day"
                            onchange={on_select(|me, value| {
                                if let Ok(day) = value.parse() {
                                    me.first_day_of_week = day;
                                }
                            })}
                        >
                            <option value="0" selected={draft.first_day_of_week == 0}>{"Sunday"}</option>
                            <option value="1" selected={draft.first_day_of_week == 1}>{"Monday"}</option>
                            <option value="6" selected={draft.first_day_of_week == 6}>{"Saturday"}</option>
                            { unlisted_option(
                                &draft.first_day_of_week,
                                [0, 1, 6].iter(),
                                &format!("Day {}", draft.first_day_of_week),
                            ) }
                        </select>
                    </div>

                    <div class="form-group">
                        <label for="settings_search_display_mode">{"Search Results Display Mode"}</label>
                        <select
                            id="settings_search_display_mode"
                            data-testid="settings-search-display-mode"
                            onchange={on_select(|me, value| me.search_results_display_mode = value)}
                        >
                            <option value="grid" selected={draft.search_results_display_mode == "grid"}>{"Grid"}</option>
                            <option value="list" selected={draft.search_results_display_mode == "list"}>{"List"}</option>
                        </select>
                    </div>
                </div>

                <div class="form-group">
                    <label>
                        <input
                            type="checkbox"
                            checked={draft.search_in_data_by_default_enabled}
                            onchange={on_toggle(|me, on| me.search_in_data_by_default_enabled = on)}
                        />
                        {"Search in item data by default"}
                    </label>
                </div>

                <div class="form-group">
                    <label>
                        <input
                            type="checkbox"
                            checked={draft.display_items_name_in_grid_view}
                            onchange={on_toggle(|me, on| me.display_items_name_in_grid_view = on)}
                        />
                        {"Display item names in grid view"}
                    </label>
                </div>

                <h3 style="margin-top: 1.25rem; margin-bottom: 0.75rem;">{"Features"}</h3>
                <div class="form-row">
                    <div class="form-group">
                        <label>
                            <input
                                id="settings_wishlistsFeatureEnabled"
                                type="checkbox"
                                data-testid="settings-wishlists-enabled"
                                checked={draft.wishlists_feature_enabled}
                                onchange={on_toggle(|me, on| me.wishlists_feature_enabled = on)}
                            />
                            {"Wishlists"}
                        </label>
                    </div>
                    <div class="form-group">
                        <label>
                            <input
                                id="settings_tagsFeatureEnabled"
                                type="checkbox"
                                checked={draft.tags_feature_enabled}
                                onchange={on_toggle(|me, on| me.tags_feature_enabled = on)}
                            />
                            {"Tags"}
                        </label>
                    </div>
                    <div class="form-group">
                        <label>
                            <input
                                id="settings_signsFeatureEnabled"
                                type="checkbox"
                                checked={draft.signs_feature_enabled}
                                onchange={on_toggle(|me, on| me.signs_feature_enabled = on)}
                            />
                            {"Signatures"}
                        </label>
                    </div>
                    <div class="form-group">
                        <label>
                            <input
                                id="settings_albumsFeatureEnabled"
                                type="checkbox"
                                checked={draft.albums_feature_enabled}
                                onchange={on_toggle(|me, on| me.albums_feature_enabled = on)}
                            />
                            {"Albums"}
                        </label>
                    </div>
                    <div class="form-group">
                        <label>
                            <input
                                id="settings_loansFeatureEnabled"
                                type="checkbox"
                                checked={draft.loans_feature_enabled}
                                onchange={on_toggle(|me, on| me.loans_feature_enabled = on)}
                            />
                            {"Loans"}
                        </label>
                    </div>
                    <div class="form-group">
                        <label>
                            <input
                                id="settings_templatesFeatureEnabled"
                                type="checkbox"
                                checked={draft.templates_feature_enabled}
                                onchange={on_toggle(|me, on| me.templates_feature_enabled = on)}
                            />
                            {"Templates"}
                        </label>
                    </div>
                    <div class="form-group">
                        <label>
                            <input
                                id="settings_historyFeatureEnabled"
                                type="checkbox"
                                checked={draft.history_feature_enabled}
                                onchange={on_toggle(|me, on| me.history_feature_enabled = on)}
                            />
                            {"History"}
                        </label>
                    </div>
                    <div class="form-group">
                        <label>
                            <input
                                id="settings_statisticsFeatureEnabled"
                                type="checkbox"
                                checked={draft.statistics_feature_enabled}
                                onchange={on_toggle(|me, on| me.statistics_feature_enabled = on)}
                            />
                            {"Statistics"}
                        </label>
                    </div>
                    <div class="form-group">
                        <label>
                            <input
                                id="settings_scrapingFeatureEnabled"
                                type="checkbox"
                                data-testid="settings-scraping-enabled"
                                disabled={!draft.instance_scraping_enabled}
                                checked={draft.scraping_feature_enabled && draft.instance_scraping_enabled}
                                onchange={on_toggle(|me, on| me.scraping_feature_enabled = on)}
                            />
                            {"Scraping"}
                            if !draft.instance_scraping_enabled {
                                <span class="badge" style="margin-left: 0.5rem;">{"Disabled by instance"}</span>
                            }
                        </label>
                    </div>
                    <div class="form-group">
                        <label>
                            <input
                                id="settings_importFeatureEnabled"
                                type="checkbox"
                                data-testid="settings-import-enabled"
                                disabled={!draft.instance_import_enabled}
                                checked={draft.import_feature_enabled && draft.instance_import_enabled}
                                onchange={on_toggle(|me, on| me.import_feature_enabled = on)}
                            />
                            {"Imports"}
                            if !draft.instance_import_enabled {
                                <span class="badge" style="margin-left: 0.5rem;">{"Disabled by instance"}</span>
                            }
                        </label>
                    </div>
                </div>

                <button
                    type="submit"
                    class="btn btn-primary"
                    disabled={*saving}
                    data-testid="settings-submit"
                >
                    { if *saving { "Saving..." } else { "Save Settings" } }
                </button>
            </form>
        </>
    }
}
