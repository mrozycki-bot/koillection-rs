use koillection_shared::{AlbumDto, DisplayConfigurationSpaDto, ReservedLabel};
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

#[function_component(AlbumsPage)]
pub fn albums_page() -> Html {
    let albums = use_paged_list::<AlbumDto>();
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
        let albums = albums.clone();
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
                    Ok(res) => res.albums,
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
                albums
                    .load(move |page| {
                        api::fetch_root_albums(sort_prop.as_deref(), sort_dir.as_deref(), page)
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
        .unwrap_or_else(|| "Albums".to_string());

    let mode = display_config
        .as_ref()
        .map(|c| c.display_mode.as_str())
        .unwrap_or("grid");

    html! {
        <AppLayout title={heading.clone()}>
            <div data-testid="albums-page">
                <div class="page-header">
                    <h1>{ &heading }</h1>
                    <div class="page-actions">
                        <button
                            type="button"
                            class="btn btn-secondary"
                            data-testid="albums-display-config-btn"
                            onclick={on_toggle_config}
                        >
                            {"Display Settings"}
                        </button>
                        <Link<Route> to={Route::AlbumAdd} classes="btn btn-primary">
                            <span data-testid="add-album-btn">{"Add Album"}</span>
                        </Link<Route>>
                    </div>
                </div>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error} test_id="albums-error">{ err }</Message>
                }

                if *show_config && display_config.is_some() {
                    <form class="config-panel" onsubmit={on_save_config} data-testid="albums-display-config-form">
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
                                    <option value="" selected={cfg_sort.is_empty()}>{"Title"}</option>
                                    <option value={ReservedLabel::NUMBER_OF_ITEMS} selected={*cfg_sort == ReservedLabel::NUMBER_OF_ITEMS}>{"Number of photos"}</option>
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
                    <Skeleton outline={Outline::Grid} label="Loading albums..." />
                } else {
                    { albums.view(
                        "albums",
                        html! {
                            <Empty
                                title="No albums yet."
                                text="An album holds photos, and other albums."
                                test_id="albums-empty"
                            >
                                <LinkButton
                                    to={Route::AlbumAdd}
                                    kind={ButtonKind::Main}
                                    icon={Icon::Plus}
                                >
                                    {"Add album"}
                                </LinkButton>
                            </Empty>
                        },
                        |albums| if mode == "list" { html! {
                            <table class="data-table" data-testid="albums-list">
                                <thead>
                                    <tr>
                                        <th>{"Title"}</th>
                                        <th>{"Visibility"}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    { for albums.iter().map(|album| {
                                        let id = album.id.clone();
                                        html! {
                                            <tr key={id.clone()} data-testid="album-row">
                                                <td>
                                                    <Link<Route> to={Route::AlbumDetail { id }}>{ &album.title }</Link<Route>>
                                                </td>
                                                <td>{ view_visibility(&album.final_visibility) }</td>
                                            </tr>
                                        }
                                    }) }
                                </tbody>
                            </table>
                                } } else { html! {
                                    <div class="card-grid" data-testid="albums-grid">
                                        { for albums.iter().map(|album| {
                                            let id = album.id.clone();
                                            let bg = format!("background-color: #{};", album.color);
                                            html! {
                                                <Link<Route> to={Route::AlbumDetail { id }} classes="entity-card">
                                                    <div data-testid="album-card">
                                                        if let Some(ref img) = album.image {
                                                            <img loading="lazy" class="card-thumb" src={format!("/{img}")} alt={album.title.clone()} />
                                                        } else {
                                                            <div class="card-color-banner" style={bg}>
                                                                { album.title.chars().next().unwrap_or('A').to_uppercase().to_string() }
                                                            </div>
                                                        }
                                                        <div class="card-body">
                                                            <div class="card-title">{ &album.title }</div>
                                                            { view_visibility_icon(&album.final_visibility) }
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
