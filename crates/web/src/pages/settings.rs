use koillection_shared::MeDto;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use crate::api;
use crate::auth::{AuthAction, AuthContext};
use crate::components::button::{Button, ButtonKind};
use crate::components::field::{visibility_options, Checkbox, SaveBar, SavedMark, SelectField};
use crate::components::form::{Form, SaveError};
use crate::components::form_state::{unlisted_option, use_edited, use_load};
use crate::components::layout::AppLayout;
use crate::components::page_head::PageHead;
use crate::components::tabs::{Tab, Tabs};
use crate::i18n::SUPPORTED_LOCALES;
use crate::logic::account_changes::me_changes;
use crate::router::Route;

/// Leads between the two pages about the user's own account.
pub fn view_account_tabs(current: Route) -> Html {
    let tabs = vec![
        Tab {
            to: Route::Profile,
            label: "Profile",
            test_id: "account-tab-profile",
        },
        Tab {
            to: Route::Settings,
            label: "Settings",
            test_id: "account-tab-settings",
        },
    ];
    html! { <Tabs label="Your account" {tabs} {current} /> }
}

#[function_component(SettingsPage)]
pub fn settings_page() -> Html {
    let loader = use_load(api::fetch_me);
    html! {
        <AppLayout title="Settings">
            { view_account_tabs(Route::Settings) }
            <div data-testid="settings-page">
                <PageHead title="Settings" />
                { loader.view(|me| html! { <SettingsForm me={(*me).clone()} /> }) }
            </div>
        </AppLayout>
    }
}

/// A switch for a part of the app.
struct FeatureSwitch {
    id: &'static str,
    label: &'static str,
    test_id: Option<&'static str>,
    is_on: fn(&MeDto) -> bool,
    set: fn(&mut MeDto, bool),
    /// Whether the administrator allows it.
    allowed: fn(&MeDto) -> bool,
}

impl FeatureSwitch {
    const fn new(
        id: &'static str,
        label: &'static str,
        is_on: fn(&MeDto) -> bool,
        set: fn(&mut MeDto, bool),
    ) -> Self {
        Self {
            id,
            label,
            test_id: None,
            is_on,
            set,
            allowed: |_| true,
        }
    }
}

const FEATURES: [FeatureSwitch; 10] = [
    FeatureSwitch {
        test_id: Some("settings-wishlists-enabled"),
        ..FeatureSwitch::new(
            "settings_wishlistsFeatureEnabled",
            "Wishlists",
            |me| me.wishlists_feature_enabled,
            |me, on| me.wishlists_feature_enabled = on,
        )
    },
    FeatureSwitch::new(
        "settings_tagsFeatureEnabled",
        "Tags",
        |me| me.tags_feature_enabled,
        |me, on| me.tags_feature_enabled = on,
    ),
    FeatureSwitch::new(
        "settings_signsFeatureEnabled",
        "Signatures",
        |me| me.signs_feature_enabled,
        |me, on| me.signs_feature_enabled = on,
    ),
    FeatureSwitch::new(
        "settings_albumsFeatureEnabled",
        "Albums",
        |me| me.albums_feature_enabled,
        |me, on| me.albums_feature_enabled = on,
    ),
    FeatureSwitch::new(
        "settings_loansFeatureEnabled",
        "Loans",
        |me| me.loans_feature_enabled,
        |me, on| me.loans_feature_enabled = on,
    ),
    FeatureSwitch::new(
        "settings_templatesFeatureEnabled",
        "Templates",
        |me| me.templates_feature_enabled,
        |me, on| me.templates_feature_enabled = on,
    ),
    FeatureSwitch::new(
        "settings_historyFeatureEnabled",
        "History",
        |me| me.history_feature_enabled,
        |me, on| me.history_feature_enabled = on,
    ),
    FeatureSwitch::new(
        "settings_statisticsFeatureEnabled",
        "Statistics",
        |me| me.statistics_feature_enabled,
        |me, on| me.statistics_feature_enabled = on,
    ),
    FeatureSwitch {
        test_id: Some("settings-scraping-enabled"),
        allowed: |me| me.instance_scraping_enabled,
        ..FeatureSwitch::new(
            "settings_scrapingFeatureEnabled",
            "Scraping",
            |me| me.scraping_feature_enabled,
            |me, on| me.scraping_feature_enabled = on,
        )
    },
    FeatureSwitch {
        test_id: Some("settings-import-enabled"),
        allowed: |me| me.instance_import_enabled,
        ..FeatureSwitch::new(
            "settings_importFeatureEnabled",
            "Import",
            |me| me.import_feature_enabled,
            |me, on| me.import_feature_enabled = on,
        )
    },
];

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
    let has_saved = use_state(|| false);
    let error = use_state(|| Option::<String>::None);

    let on_submit = {
        let saved = saved.clone();
        let draft = draft.clone();
        let saving = saving.clone();
        let has_saved = has_saved.clone();
        let error = error.clone();
        Callback::from(move |()| {
            saving.set(true);
            has_saved.set(false);
            error.set(None);

            let now = (*draft).clone();
            let payload = me_changes(&saved, &now);
            let auth = auth.clone();
            let saved = saved.clone();
            let saving = saving.clone();
            let has_saved = has_saved.clone();
            let error = error.clone();
            spawn_local(async move {
                match api::update_me(&payload).await {
                    Ok(updated) => {
                        auth.dispatch(AuthAction::SetUser((&updated).into()));
                        auth.dispatch(AuthAction::SetPreferences((&updated).into()));
                        saved.set(now);
                        has_saved.set(true);
                    }
                    Err(err) => error.set(Some(err)),
                }
                saving.set(false);
            });
        })
    };

    let on_text = |set: fn(&mut MeDto, String)| {
        let draft = draft.clone();
        Callback::from(move |value| draft.edit(move |me| set(me, value)))
    };
    let on_toggle = |set: fn(&mut MeDto, bool)| {
        let draft = draft.clone();
        Callback::from(move |on| draft.edit(move |me| set(me, on)))
    };
    let view_options = |options: &[(&'static str, &'static str)], current: &str| {
        options
            .iter()
            .map(|&(value, label)| {
                html! { <option {value} selected={value == current}>{ label }</option> }
            })
            .collect::<Html>()
    };

    html! {
        <>
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="settings-error" />
            }
            <Form onsubmit={on_submit} test_id="settings-form">
                <div class="g2">
                    <SelectField
                        id="settings_visibility"
                        label="Who can see your collections"
                        help={format!("The address is /user/{}. Each entry can also have its own visibility.", saved.username)}
                        value={draft.visibility.clone()}
                        onchange={on_text(|me, value| me.visibility = value)}
                        test_id="settings-visibility"
                    >
                        { visibility_options(&draft.visibility) }
                    </SelectField>
                    <SelectField
                        id="settings_theme"
                        label="Theme"
                        value={draft.theme.clone()}
                        onchange={on_text(|me, value| me.theme = value)}
                        test_id="settings-theme"
                    >
                        { view_options(
                            &[("browser", "Same as the device"), ("light", "Light"), ("dark", "Dark")],
                            &draft.theme,
                        ) }
                    </SelectField>
                    <SelectField
                        id="settings_locale"
                        label="Language"
                        value={draft.locale.clone()}
                        onchange={on_text(|me, value| me.locale = value)}
                        test_id="settings-locale"
                    >
                        { view_options(&SUPPORTED_LOCALES, &draft.locale) }
                        { unlisted_option(
                            draft.locale.as_str(),
                            SUPPORTED_LOCALES.iter().map(|(code, _)| *code),
                            &draft.locale,
                        ) }
                    </SelectField>
                    <SelectField
                        id="settings_first_day"
                        label="Weeks start on"
                        value={draft.first_day_of_week.to_string()}
                        onchange={on_text(|me, value| {
                            if let Ok(day) = value.parse() {
                                me.first_day_of_week = day;
                            }
                        })}
                        test_id="settings-first-day"
                    >
                        { view_options(
                            &[("1", "Monday"), ("0", "Sunday"), ("6", "Saturday")],
                            &draft.first_day_of_week.to_string(),
                        ) }
                        { unlisted_option(
                            &draft.first_day_of_week,
                            [0, 1, 6].iter(),
                            &format!("Day {}", draft.first_day_of_week),
                        ) }
                    </SelectField>
                </div>

                <section>
                    <h2>{"Search and lists"}</h2>
                    <SelectField
                        id="settings_search_display_mode"
                        label="Show search results as"
                        value={draft.search_results_display_mode.clone()}
                        onchange={on_text(|me, value| me.search_results_display_mode = value)}
                        test_id="settings-search-display-mode"
                    >
                        { view_options(
                            &[("grid", "Grid"), ("list", "List")],
                            &draft.search_results_display_mode,
                        ) }
                    </SelectField>
                    <Checkbox
                        label="Search in the fields of items by default"
                        help="A search then looks not only at names, but also at values such as an artist or a year."
                        checked={draft.search_in_data_by_default_enabled}
                        onchange={on_toggle(|me, on| me.search_in_data_by_default_enabled = on)}
                    />
                    <Checkbox
                        label="Show the names of items in grids"
                        help="If this is off, items in a grid show only their picture. Items without a picture always show their name, and so do collections."
                        checked={draft.display_items_name_in_grid_view}
                        onchange={on_toggle(|me, on| me.display_items_name_in_grid_view = on)}
                        test_id="settings-item-names"
                    />
                </section>

                <section>
                    <h2>{"Features"}</h2>
                    <p class="intro">{"Switch off what you do not use. It disappears from the menus; nothing is deleted."}</p>
                    <div class="g2 checks">
                        { for FEATURES.iter().map(|feature| {
                            let allowed = (feature.allowed)(&draft);
                            html! {
                                <Checkbox
                                    id={feature.id}
                                    label={feature.label}
                                    help={(!allowed).then_some("Switched off by the administrator")}
                                    disabled={!allowed}
                                    checked={allowed && (feature.is_on)(&draft)}
                                    onchange={on_toggle(feature.set)}
                                    test_id={feature.test_id}
                                />
                            }
                        }) }
                    </div>
                </section>

                <SaveBar>
                    <Button
                        kind={ButtonKind::Main}
                        submit=true
                        busy={*saving}
                        test_id="settings-submit"
                    >
                        { if *saving { "Saving..." } else { "Save settings" } }
                    </Button>
                    <SavedMark
                        shown={*has_saved && *saved == *draft}
                        test_id="settings-success"
                    />
                </SaveBar>
            </Form>
        </>
    }
}
