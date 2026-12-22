use koillection_shared::{MeDto, MeUpdateRequest, UserSummary};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;

use crate::api;
use crate::auth::{AuthAction, AuthContext};
use crate::components::layout::AppLayout;
use crate::i18n::SUPPORTED_LOCALES;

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
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let loading = use_state(|| true);
    let saving = use_state(|| false);
    let error = use_state(|| Option::<String>::None);
    let success = use_state(|| Option::<String>::None);

    let visibility = use_state(|| "private".to_string());
    let theme = use_state(|| "browser".to_string());
    let locale = use_state(|| "en".to_string());
    let first_day_of_week = use_state(|| 1i16);
    let search_in_data = use_state(|| false);
    let display_items_name_in_grid = use_state(|| false);
    let search_results_display_mode = use_state(|| "grid".to_string());

    let wishlists_enabled = use_state(|| true);
    let tags_enabled = use_state(|| true);
    let signs_enabled = use_state(|| true);
    let albums_enabled = use_state(|| true);
    let loans_enabled = use_state(|| true);
    let templates_enabled = use_state(|| true);
    let history_enabled = use_state(|| true);
    let statistics_enabled = use_state(|| true);
    let scraping_enabled = use_state(|| true);
    let import_enabled = use_state(|| true);

    let instance_scraping_enabled = use_state(|| true);
    let instance_import_enabled = use_state(|| true);

    {
        let loading = loading.clone();
        let error = error.clone();
        let visibility = visibility.clone();
        let theme = theme.clone();
        let locale = locale.clone();
        let first_day_of_week = first_day_of_week.clone();
        let search_in_data = search_in_data.clone();
        let display_items_name_in_grid = display_items_name_in_grid.clone();
        let search_results_display_mode = search_results_display_mode.clone();
        let wishlists_enabled = wishlists_enabled.clone();
        let tags_enabled = tags_enabled.clone();
        let signs_enabled = signs_enabled.clone();
        let albums_enabled = albums_enabled.clone();
        let loans_enabled = loans_enabled.clone();
        let templates_enabled = templates_enabled.clone();
        let history_enabled = history_enabled.clone();
        let statistics_enabled = statistics_enabled.clone();
        let scraping_enabled = scraping_enabled.clone();
        let import_enabled = import_enabled.clone();
        let instance_scraping_enabled = instance_scraping_enabled.clone();
        let instance_import_enabled = instance_import_enabled.clone();

        use_effect_with((), move |()| {
            spawn_local(async move {
                match api::fetch_me().await {
                    Ok(me) => {
                        visibility.set(me.visibility);
                        theme.set(me.theme);
                        locale.set(me.locale);
                        first_day_of_week.set(me.first_day_of_week);
                        search_in_data.set(me.search_in_data_by_default_enabled);
                        display_items_name_in_grid.set(me.display_items_name_in_grid_view);
                        search_results_display_mode.set(me.search_results_display_mode);
                        wishlists_enabled.set(me.wishlists_feature_enabled);
                        tags_enabled.set(me.tags_feature_enabled);
                        signs_enabled.set(me.signs_feature_enabled);
                        albums_enabled.set(me.albums_feature_enabled);
                        loans_enabled.set(me.loans_feature_enabled);
                        templates_enabled.set(me.templates_feature_enabled);
                        history_enabled.set(me.history_feature_enabled);
                        statistics_enabled.set(me.statistics_feature_enabled);
                        scraping_enabled.set(me.scraping_feature_enabled);
                        import_enabled.set(me.import_feature_enabled);
                        instance_scraping_enabled.set(me.instance_scraping_enabled);
                        instance_import_enabled.set(me.instance_import_enabled);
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
        let saving = saving.clone();
        let error = error.clone();
        let success = success.clone();
        let visibility = visibility.clone();
        let theme = theme.clone();
        let locale = locale.clone();
        let first_day_of_week = first_day_of_week.clone();
        let search_in_data = search_in_data.clone();
        let display_items_name_in_grid = display_items_name_in_grid.clone();
        let search_results_display_mode = search_results_display_mode.clone();
        let wishlists_enabled = wishlists_enabled.clone();
        let tags_enabled = tags_enabled.clone();
        let signs_enabled = signs_enabled.clone();
        let albums_enabled = albums_enabled.clone();
        let loans_enabled = loans_enabled.clone();
        let templates_enabled = templates_enabled.clone();
        let history_enabled = history_enabled.clone();
        let statistics_enabled = statistics_enabled.clone();
        let scraping_enabled = scraping_enabled.clone();
        let import_enabled = import_enabled.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            saving.set(true);
            error.set(None);
            success.set(None);

            let payload = MeUpdateRequest {
                visibility: Some((*visibility).clone()),
                theme: Some((*theme).clone()),
                locale: Some((*locale).clone()),
                first_day_of_week: Some(*first_day_of_week),
                search_in_data_by_default_enabled: Some(*search_in_data),
                display_items_name_in_grid_view: Some(*display_items_name_in_grid),
                search_results_display_mode: Some((*search_results_display_mode).clone()),
                wishlists_feature_enabled: Some(*wishlists_enabled),
                tags_feature_enabled: Some(*tags_enabled),
                signs_feature_enabled: Some(*signs_enabled),
                albums_feature_enabled: Some(*albums_enabled),
                loans_feature_enabled: Some(*loans_enabled),
                templates_feature_enabled: Some(*templates_enabled),
                history_feature_enabled: Some(*history_enabled),
                statistics_feature_enabled: Some(*statistics_enabled),
                scraping_feature_enabled: Some(*scraping_enabled),
                import_feature_enabled: Some(*import_enabled),
                ..Default::default()
            };

            let auth = auth.clone();
            let saving = saving.clone();
            let error = error.clone();
            let success = success.clone();
            spawn_local(async move {
                match api::update_me(&payload).await {
                    Ok(updated) => {
                        auth.dispatch(AuthAction::SetUser(me_to_summary(&updated)));
                        success.set(Some("Settings saved successfully.".to_string()));
                    }
                    Err(err) => error.set(Some(err)),
                }
                saving.set(false);
            });
        })
    };

    html! {
        <AppLayout title="Settings">
            <div class="page-container" data-testid="settings-page">
                <div class="page-header">
                    <h1>{"Settings"}</h1>
                </div>

                if *loading {
                    <p>{"Loading settings..."}</p>
                } else {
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
                                    onchange={{
                                        let visibility = visibility.clone();
                                        Callback::from(move |e: Event| {
                                            visibility.set(e.target_unchecked_into::<HtmlSelectElement>().value());
                                        })
                                    }}
                                >
                                    <option value="public" selected={*visibility == "public"}>{"Public"}</option>
                                    <option value="internal" selected={*visibility == "internal"}>{"Internal (Logged-in users)"}</option>
                                    <option value="private" selected={*visibility == "private"}>{"Private"}</option>
                                </select>
                            </div>

                            <div class="form-group">
                                <label for="settings_theme">{"Theme"}</label>
                                <select
                                    id="settings_theme"
                                    data-testid="settings-theme"
                                    onchange={{
                                        let theme = theme.clone();
                                        Callback::from(move |e: Event| {
                                            theme.set(e.target_unchecked_into::<HtmlSelectElement>().value());
                                        })
                                    }}
                                >
                                    <option value="browser" selected={*theme == "browser"}>{"Browser default"}</option>
                                    <option value="light" selected={*theme == "light"}>{"Light"}</option>
                                    <option value="dark" selected={*theme == "dark"}>{"Dark"}</option>
                                </select>
                            </div>

                            <div class="form-group">
                                <label for="settings_locale">{"Language"}</label>
                                <select
                                    id="settings_locale"
                                    data-testid="settings-locale"
                                    onchange={{
                                        let locale = locale.clone();
                                        Callback::from(move |e: Event| {
                                            locale.set(e.target_unchecked_into::<HtmlSelectElement>().value());
                                        })
                                    }}
                                >
                                    { for SUPPORTED_LOCALES.iter().map(|(code, label)| html! {
                                        <option value={*code} selected={*locale == *code}>{ *label }</option>
                                    }) }
                                </select>
                            </div>
                        </div>

                        <div class="form-row">
                            <div class="form-group">
                                <label for="settings_first_day">{"First Day of Week"}</label>
                                <select
                                    id="settings_first_day"
                                    data-testid="settings-first-day"
                                    onchange={{
                                        let first_day_of_week = first_day_of_week.clone();
                                        Callback::from(move |e: Event| {
                                            let v = e.target_unchecked_into::<HtmlSelectElement>().value();
                                            if let Ok(d) = v.parse::<i16>() {
                                                first_day_of_week.set(d);
                                            }
                                        })
                                    }}
                                >
                                    <option value="0" selected={*first_day_of_week == 0}>{"Sunday"}</option>
                                    <option value="1" selected={*first_day_of_week == 1}>{"Monday"}</option>
                                    <option value="6" selected={*first_day_of_week == 6}>{"Saturday"}</option>
                                </select>
                            </div>

                            <div class="form-group">
                                <label for="settings_search_display_mode">{"Search Results Display Mode"}</label>
                                <select
                                    id="settings_search_display_mode"
                                    data-testid="settings-search-display-mode"
                                    onchange={{
                                        let search_results_display_mode = search_results_display_mode.clone();
                                        Callback::from(move |e: Event| {
                                            search_results_display_mode.set(e.target_unchecked_into::<HtmlSelectElement>().value());
                                        })
                                    }}
                                >
                                    <option value="grid" selected={*search_results_display_mode == "grid"}>{"Grid"}</option>
                                    <option value="list" selected={*search_results_display_mode == "list"}>{"List"}</option>
                                </select>
                            </div>
                        </div>

                        <div class="form-group">
                            <label>
                                <input
                                    type="checkbox"
                                    checked={*search_in_data}
                                    onchange={Callback::from(move |e: Event| {
                                        search_in_data.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                    })}
                                />
                                {"Search in item data by default"}
                            </label>
                        </div>

                        <div class="form-group">
                            <label>
                                <input
                                    type="checkbox"
                                    checked={*display_items_name_in_grid}
                                    onchange={Callback::from(move |e: Event| {
                                        display_items_name_in_grid.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                    })}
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
                                        checked={*wishlists_enabled}
                                        onchange={Callback::from(move |e: Event| {
                                            wishlists_enabled.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                        })}
                                    />
                                    {"Wishlists"}
                                </label>
                            </div>
                            <div class="form-group">
                                <label>
                                    <input
                                        id="settings_tagsFeatureEnabled"
                                        type="checkbox"
                                        checked={*tags_enabled}
                                        onchange={Callback::from(move |e: Event| {
                                            tags_enabled.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                        })}
                                    />
                                    {"Tags"}
                                </label>
                            </div>
                            <div class="form-group">
                                <label>
                                    <input
                                        id="settings_signsFeatureEnabled"
                                        type="checkbox"
                                        checked={*signs_enabled}
                                        onchange={Callback::from(move |e: Event| {
                                            signs_enabled.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                        })}
                                    />
                                    {"Signatures"}
                                </label>
                            </div>
                            <div class="form-group">
                                <label>
                                    <input
                                        id="settings_albumsFeatureEnabled"
                                        type="checkbox"
                                        checked={*albums_enabled}
                                        onchange={Callback::from(move |e: Event| {
                                            albums_enabled.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                        })}
                                    />
                                    {"Albums"}
                                </label>
                            </div>
                            <div class="form-group">
                                <label>
                                    <input
                                        id="settings_loansFeatureEnabled"
                                        type="checkbox"
                                        checked={*loans_enabled}
                                        onchange={Callback::from(move |e: Event| {
                                            loans_enabled.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                        })}
                                    />
                                    {"Loans"}
                                </label>
                            </div>
                            <div class="form-group">
                                <label>
                                    <input
                                        id="settings_templatesFeatureEnabled"
                                        type="checkbox"
                                        checked={*templates_enabled}
                                        onchange={Callback::from(move |e: Event| {
                                            templates_enabled.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                        })}
                                    />
                                    {"Templates"}
                                </label>
                            </div>
                            <div class="form-group">
                                <label>
                                    <input
                                        id="settings_historyFeatureEnabled"
                                        type="checkbox"
                                        checked={*history_enabled}
                                        onchange={Callback::from(move |e: Event| {
                                            history_enabled.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                        })}
                                    />
                                    {"History"}
                                </label>
                            </div>
                            <div class="form-group">
                                <label>
                                    <input
                                        id="settings_statisticsFeatureEnabled"
                                        type="checkbox"
                                        checked={*statistics_enabled}
                                        onchange={Callback::from(move |e: Event| {
                                            statistics_enabled.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                        })}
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
                                        disabled={!*instance_scraping_enabled}
                                        checked={*scraping_enabled && *instance_scraping_enabled}
                                        onchange={Callback::from(move |e: Event| {
                                            scraping_enabled.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                        })}
                                    />
                                    {"Scraping"}
                                    if !*instance_scraping_enabled {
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
                                        disabled={!*instance_import_enabled}
                                        checked={*import_enabled && *instance_import_enabled}
                                        onchange={Callback::from(move |e: Event| {
                                            import_enabled.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                        })}
                                    />
                                    {"Imports"}
                                    if !*instance_import_enabled {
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
                }
            </div>
        </AppLayout>
    }
}
