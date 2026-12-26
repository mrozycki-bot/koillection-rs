use koillection_shared::{DisplayConfigurationSpaDto, ReservedLabel, WishlistDto};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{ButtonKind, LinkButton};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::marks::{view_visibility, view_visibility_icon};
use crate::components::page_task::spawn_page_task;
use crate::components::paged_list::use_paged_list;
use crate::components::states::{Empty, Message, MessageKind, Outline, Skeleton};
use crate::logic::display_settings::{sorted_section_patch, SortedSectionSettings};
use crate::router::Route;

#[function_component(WishlistsPage)]
pub fn wishlists_page() -> Html {
    let wishlists = use_paged_list::<WishlistDto>();
    let display_config = use_state(|| None::<DisplayConfigurationSpaDto>);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let show_config = use_state(|| false);
    let reload_trigger = use_state(|| 0u32);

    let cfg_mode = use_state(|| "grid".to_string());
    let cfg_sort = use_state(String::new);
    let cfg_dir = use_state(|| "ASC".to_string());
    let cfg_label = use_state(String::new);

    {
        let wishlists = wishlists.clone();
        let display_config = display_config.clone();
        let loading = loading.clone();
        let error = error.clone();
        let cfg_mode = cfg_mode.clone();
        let cfg_sort = cfg_sort.clone();
        let cfg_dir = cfg_dir.clone();
        let cfg_label = cfg_label.clone();

        use_effect_with(*reload_trigger, move |_| {
            loading.set(true);
            spawn_page_task(async move {
                let root_dc = match api::fetch_root_display_configs().await {
                    Ok(res) => res.wishlists,
                    Err(_) => None,
                };

                let sort_prop = root_dc.as_ref().and_then(|c| c.sorting_property.clone());
                let sort_dir = root_dc.as_ref().map(|c| c.sorting_direction.clone());

                if let Some(ref dc) = root_dc {
                    cfg_mode.set(dc.display_mode.clone());
                    cfg_sort.set(dc.sorting_property.clone().unwrap_or_default());
                    cfg_dir.set(dc.sorting_direction.clone());
                    cfg_label.set(dc.label.clone().unwrap_or_default());
                }
                display_config.set(root_dc);

                error.set(None);
                loading.set(false);
                wishlists
                    .load(move |page| {
                        api::fetch_root_wishlists(sort_prop.as_deref(), sort_dir.as_deref(), page)
                    })
                    .await;
            })
        });
    }

    let on_toggle_config = {
        let show_config = show_config.clone();
        Callback::from(move |_| show_config.set(!*show_config))
    };

    let on_save_config = {
        let display_config = display_config.clone();
        let cfg_mode = cfg_mode.clone();
        let cfg_sort = cfg_sort.clone();
        let cfg_dir = cfg_dir.clone();
        let cfg_label = cfg_label.clone();
        let show_config = show_config.clone();
        let reload_trigger = reload_trigger.clone();
        let error = error.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let Some(ref dc) = *display_config else {
                return;
            };
            let dc_id = dc.id.clone();
            let patch = sorted_section_patch(
                dc.sorting_property.as_deref(),
                &SortedSectionSettings {
                    display_mode: &cfg_mode,
                    sorting_property: &cfg_sort,
                    sorting_direction: &cfg_dir,
                    label: &cfg_label,
                },
            );
            let show_config = show_config.clone();
            let reload_trigger = reload_trigger.clone();
            let error = error.clone();
            spawn_local(async move {
                match api::update_display_config(&dc_id, &patch).await {
                    Ok(_) => {
                        show_config.set(false);
                        reload_trigger.set(*reload_trigger + 1);
                    }
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };

    let heading = display_config
        .as_ref()
        .and_then(|c| c.label.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Wishlists".to_string());

    let mode = display_config
        .as_ref()
        .map(|c| c.display_mode.as_str())
        .unwrap_or("grid");

    html! {
        <AppLayout title={heading.clone()}>
            <div data-testid="wishlists-page">
                <div class="page-header">
                    <h1>{ &heading }</h1>
                    <div class="page-actions">
                        <button
                            type="button"
                            class="btn btn-secondary"
                            data-testid="wishlists-display-config-btn"
                            onclick={on_toggle_config}
                        >
                            {"Display Settings"}
                        </button>
                        <Link<Route> to={Route::WishlistAdd} classes="btn btn-primary">
                            <span data-testid="add-wishlist-btn">{"Add Wishlist"}</span>
                        </Link<Route>>
                    </div>
                </div>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error} test_id="wishlists-error">{ err }</Message>
                }

                if *show_config && display_config.is_some() {
                    <form class="config-panel" onsubmit={on_save_config} data-testid="wishlists-display-config-form">
                        <div class="form-row">
                            <div class="form-group">
                                <label>{"Section Heading"}</label>
                                <input
                                    type="text"
                                    value={(*cfg_label).clone()}
                                    oninput={{
                                        let cfg_label = cfg_label.clone();
                                        Callback::from(move |e: InputEvent| {
                                            let input: HtmlInputElement = e.target_unchecked_into();
                                            cfg_label.set(input.value());
                                        })
                                    }}
                                />
                            </div>
                            <div class="form-group">
                                <label>{"Display Mode"}</label>
                                <select
                                    value={(*cfg_mode).clone()}
                                    onchange={{
                                        let cfg_mode = cfg_mode.clone();
                                        Callback::from(move |e: Event| {
                                            let sel: HtmlSelectElement = e.target_unchecked_into();
                                            cfg_mode.set(sel.value());
                                        })
                                    }}
                                >
                                    <option value="grid" selected={*cfg_mode == "grid"}>{"Grid"}</option>
                                    <option value="list" selected={*cfg_mode == "list"}>{"List"}</option>
                                </select>
                            </div>
                            <div class="form-group">
                                <label>{"Sort By"}</label>
                                <select
                                    value={(*cfg_sort).clone()}
                                    onchange={{
                                        let cfg_sort = cfg_sort.clone();
                                        Callback::from(move |e: Event| {
                                            let sel: HtmlSelectElement = e.target_unchecked_into();
                                            cfg_sort.set(sel.value());
                                        })
                                    }}
                                >
                                    <option value="" selected={cfg_sort.is_empty()}>{"Name"}</option>
                                    <option value={ReservedLabel::NUMBER_OF_ITEMS} selected={*cfg_sort == ReservedLabel::NUMBER_OF_ITEMS}>{"Number of wishes"}</option>
                                    <option value={ReservedLabel::NUMBER_OF_CHILDREN} selected={*cfg_sort == ReservedLabel::NUMBER_OF_CHILDREN}>{"Number of children"}</option>
                                </select>
                            </div>
                            <div class="form-group">
                                <label>{"Direction"}</label>
                                <select
                                    value={(*cfg_dir).clone()}
                                    onchange={{
                                        let cfg_dir = cfg_dir.clone();
                                        Callback::from(move |e: Event| {
                                            let sel: HtmlSelectElement = e.target_unchecked_into();
                                            cfg_dir.set(sel.value());
                                        })
                                    }}
                                >
                                    <option value="ASC" selected={*cfg_dir == "ASC"}>{"Ascending"}</option>
                                    <option value="DESC" selected={*cfg_dir == "DESC"}>{"Descending"}</option>
                                </select>
                            </div>
                        </div>
                        <button type="submit" class="btn btn-primary">{"Save Display Settings"}</button>
                    </form>
                }

                if *loading {
                    <Skeleton outline={Outline::Grid} label="Loading wishlists..." />
                } else {
                    { wishlists.view(
                        "wishlists",
                        html! {
                            <Empty
                                title="No wishlists yet."
                                text="A wishlist holds things you would like to have."
                                test_id="wishlists-empty"
                            >
                                <LinkButton
                                    to={Route::WishlistAdd}
                                    kind={ButtonKind::Main}
                                    icon={Icon::Plus}
                                >
                                    {"Add wishlist"}
                                </LinkButton>
                            </Empty>
                        },
                        |wishlists| if mode == "list" { html! {
                            <table class="data-table" data-testid="wishlists-list">
                                <thead>
                                    <tr>
                                        <th>{"Name"}</th>
                                        <th>{"Visibility"}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    { for wishlists.iter().map(|wl| {
                                        let id = wl.id.clone();
                                        html! {
                                            <tr key={id.clone()} data-testid="wishlist-row">
                                                <td>
                                                    <Link<Route> to={Route::WishlistDetail { id }}>{ &wl.name }</Link<Route>>
                                                </td>
                                                <td>{ view_visibility(&wl.final_visibility) }</td>
                                            </tr>
                                        }
                                    }) }
                                </tbody>
                            </table>
                                } } else { html! {
                                    <div class="card-grid" data-testid="wishlists-grid">
                                        { for wishlists.iter().map(|wl| {
                                            let id = wl.id.clone();
                                            let bg = format!("background-color: #{};", wl.color);
                                            html! {
                                                <Link<Route> to={Route::WishlistDetail { id }} classes="entity-card">
                                                    <div data-testid="wishlist-card">
                                                        if let Some(ref img) = wl.image {
                                                            <img loading="lazy" class="card-thumb" src={format!("/{img}")} alt={wl.name.clone()} />
                                                        } else {
                                                            <div class="card-color-banner" style={bg}>
                                                                { wl.name.chars().next().unwrap_or('W').to_uppercase().to_string() }
                                                            </div>
                                                        }
                                                        <div class="card-body">
                                                            <div class="card-title">{ &wl.name }</div>
                                                            { view_visibility_icon(&wl.final_visibility) }
                                                        </div>
                                                    </div>
                                                </Link<Route>>
                                            }
                                        }) }
                                    </div>
                                } },
                    ) }
                }
            </div>
        </AppLayout>
    }
}
