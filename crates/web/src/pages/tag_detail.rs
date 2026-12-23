use koillection_shared::{
    extract_id_from_iri, DisplayConfigurationSpaDto, ItemDto, ReservedLabel, TagCategoryDto, TagDto,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::layout::AppLayout;
use crate::components::page_task::spawn_page_task;
use crate::components::paged_list::use_paged_list;
use crate::logic::display_settings::{sorted_section_patch, SortedSectionSettings};
use crate::pages::tag_categories::css_hex_color;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct TagDetailProps {
    pub id: String,
}

#[function_component(TagDetailPage)]
pub fn tag_detail_page(props: &TagDetailProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let tag = use_state(|| None::<TagDto>);
    let category = use_state(|| None::<TagCategoryDto>);
    let items = use_paged_list::<ItemDto>();
    let display_config = use_state(|| None::<DisplayConfigurationSpaDto>);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let show_config = use_state(|| false);
    let reload_trigger = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);

    let items_mode = use_state(|| "grid".to_string());
    let items_sort = use_state(String::new);
    let items_dir = use_state(|| "ASC".to_string());
    let items_label = use_state(String::new);

    {
        let id = props.id.clone();
        let tag = tag.clone();
        let category = category.clone();
        let items = items.clone();
        let display_config = display_config.clone();
        let loading = loading.clone();
        let error = error.clone();
        let items_mode = items_mode.clone();
        let items_sort = items_sort.clone();
        let items_dir = items_dir.clone();
        let items_label = items_label.clone();

        use_effect_with((id, *reload_trigger), move |(tag_id, _)| {
            let tag_id = tag_id.clone();
            loading.set(true);
            spawn_page_task(async move {
                match api::fetch_tag(&tag_id).await {
                    Ok(found) => {
                        if let Some(ref cat_iri) = found.category {
                            let cid = extract_id_from_iri(cat_iri);
                            if let Ok(cat) = api::fetch_tag_category(cid).await {
                                category.set(Some(cat));
                            }
                        } else {
                            category.set(None);
                        }

                        let (sort_prop, sort_dir) =
                            if let Ok(dc) = api::fetch_tag_display_config(&tag_id).await {
                                items_mode.set(dc.display_mode.clone());
                                items_sort.set(dc.sorting_property.clone().unwrap_or_default());
                                items_dir.set(dc.sorting_direction.clone());
                                items_label.set(dc.label.clone().unwrap_or_default());
                                let sp = dc.sorting_property.clone();
                                let sd = dc.sorting_direction.clone();
                                display_config.set(Some(dc));
                                (sp, Some(sd))
                            } else {
                                (None, None)
                            };

                        tag.set(Some(found));
                        error.set(None);

                        items
                            .load(move |page| {
                                api::fetch_tag_items(
                                    &tag_id,
                                    sort_prop.as_deref(),
                                    sort_dir.as_deref(),
                                    page,
                                )
                            })
                            .await;
                    }
                    Err(err) => {
                        error.set(Some(err));
                        tag.set(None);
                    }
                }
                loading.set(false);
            })
        });
    }

    let on_delete = {
        let id = props.id.clone();
        let tag = tag.clone();
        let navigator = navigator.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let Some(ref found) = *tag else {
                return;
            };
            let request = ConfirmRequest::delete(
                "tag",
                &found.label,
                "The tag is removed from all items. The items are kept.",
                {
                    let id = id.clone();
                    let navigator = navigator.clone();
                    move || {
                        let id = id.clone();
                        let navigator = navigator.clone();
                        async move {
                            api::delete_tag(&id).await?;
                            navigator.push(&Route::Tags);
                            Ok(())
                        }
                    }
                },
            );
            confirm.set(Some(request));
        })
    };

    let on_save_config = {
        let display_config = display_config.clone();
        let items_mode = items_mode.clone();
        let items_sort = items_sort.clone();
        let items_dir = items_dir.clone();
        let items_label = items_label.clone();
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
                    display_mode: &items_mode,
                    sorting_property: &items_sort,
                    sorting_direction: &items_dir,
                    label: &items_label,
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

    let page_title = tag
        .as_ref()
        .map(|t| t.label.clone())
        .unwrap_or_else(|| "Tag".to_string());

    let mode = display_config
        .as_ref()
        .map(|dc| dc.display_mode.as_str())
        .unwrap_or("grid");
    let section_heading = display_config
        .as_ref()
        .and_then(|dc| dc.label.as_deref())
        .filter(|s| !s.is_empty())
        .unwrap_or("Items");

    html! {
        <AppLayout title={page_title}>
            <div data-testid="tag-detail">
                <nav class="breadcrumbs">
                    <Link<Route> to={Route::Tags}>{"Tags"}</Link<Route>>
                    if let Some(ref t) = *tag {
                        <span>{"/"}</span>
                        <span>{ &t.label }</span>
                    }
                </nav>

                if let Some(ref err) = *error {
                    <div class="alert-error">{ err }</div>
                }

                if *loading {
                    <div class="empty-state">{"Loading tag..."}</div>
                } else if let Some(ref t) = *tag {
                    <>
                        <div class="page-header">
                            <div>
                                <h2 data-testid="tag-label">{ &t.label }</h2>
                                <div style="display:flex;align-items:center;gap:0.5rem;margin-top:0.25rem;">
                                    <span class={format!("badge badge-{}", t.visibility)}>
                                        { &t.visibility }
                                    </span>
                                    if let Some(ref cat) = *category {
                                        <span
                                            class="badge"
                                            style={format!(
                                                "background:{};color:#fff;",
                                                css_hex_color(&cat.color)
                                            )}
                                            data-testid="tag-category-badge"
                                        >
                                            { &cat.label }
                                        </span>
                                    }
                                </div>
                            </div>
                            <div class="page-actions">
                                <button
                                    type="button"
                                    class="btn btn-secondary"
                                    data-testid="tag-display-config-btn"
                                    onclick={{
                                        let show_config = show_config.clone();
                                        Callback::from(move |_| show_config.set(!*show_config))
                                    }}
                                >
                                    {"Display Settings"}
                                </button>
                                <Link<Route>
                                    to={Route::TagEdit { id: t.id.clone() }}
                                    classes="btn btn-secondary"
                                >
                                    <span data-testid="edit-tag-btn">{"Edit"}</span>
                                </Link<Route>>
                                <button
                                    type="button"
                                    class="btn btn-danger"
                                    data-testid="delete-tag-btn"
                                    onclick={on_delete}
                                >
                                    {"Delete"}
                                </button>
                            </div>
                        </div>

                        if let Some(ref img) = t.image {
                            <div class="card" style="margin-bottom:1rem;">
                                <img
                                    src={format!("/{img}")}
                                    alt={t.label.clone()}
                                    style="max-width:200px;border-radius:6px;"
                                />
                            </div>
                        }

                        if let Some(ref desc) = t.description {
                            if !desc.trim().is_empty() {
                                <div class="card" style="margin-bottom:1rem;" data-testid="tag-description">
                                    <p>{ desc }</p>
                                </div>
                            }
                        }

                        if *show_config {
                            <div class="card" style="margin-bottom:1rem;" data-testid="tag-display-config-panel">
                                <h3>{"Display Settings"}</h3>
                                <form onsubmit={on_save_config}>
                                    <div class="form-row">
                                        <div class="form-group">
                                            <label>{"Display Mode"}</label>
                                            <select
                                                value={(*items_mode).clone()}
                                                onchange={{
                                                    let items_mode = items_mode.clone();
                                                    Callback::from(move |e: Event| {
                                                        let sel: HtmlSelectElement = e.target_unchecked_into();
                                                        items_mode.set(sel.value());
                                                    })
                                                }}
                                            >
                                                <option value="grid" selected={*items_mode == "grid"}>{"Grid"}</option>
                                                <option value="list" selected={*items_mode == "list"}>{"List"}</option>
                                            </select>
                                        </div>
                                        <div class="form-group">
                                            <label>{"Sort By"}</label>
                                            <select
                                                value={(*items_sort).clone()}
                                                onchange={{
                                                    let items_sort = items_sort.clone();
                                                    Callback::from(move |e: Event| {
                                                        let sel: HtmlSelectElement = e.target_unchecked_into();
                                                        items_sort.set(sel.value());
                                                    })
                                                }}
                                            >
                                                <option value="" selected={items_sort.is_empty()}>{"Name"}</option>
                                                <option value={ReservedLabel::QUANTITY} selected={*items_sort == ReservedLabel::QUANTITY}>{"Quantity"}</option>
                                                <option value="createdAt" selected={*items_sort == "createdAt"}>{"Created date"}</option>
                                            </select>
                                        </div>
                                        <div class="form-group">
                                            <label>{"Direction"}</label>
                                            <select
                                                value={(*items_dir).clone()}
                                                onchange={{
                                                    let items_dir = items_dir.clone();
                                                    Callback::from(move |e: Event| {
                                                        let sel: HtmlSelectElement = e.target_unchecked_into();
                                                        items_dir.set(sel.value());
                                                    })
                                                }}
                                            >
                                                <option value="ASC" selected={*items_dir == "ASC"}>{"Ascending"}</option>
                                                <option value="DESC" selected={*items_dir == "DESC"}>{"Descending"}</option>
                                            </select>
                                        </div>
                                        <div class="form-group">
                                            <label>{"Section Heading"}</label>
                                            <input
                                                type="text"
                                                value={(*items_label).clone()}
                                                oninput={{
                                                    let items_label = items_label.clone();
                                                    Callback::from(move |e: InputEvent| {
                                                        let input: HtmlInputElement = e.target_unchecked_into();
                                                        items_label.set(input.value());
                                                    })
                                                }}
                                            />
                                        </div>
                                    </div>
                                    <button type="submit" class="btn btn-primary btn-sm">{"Save Display Settings"}</button>
                                </form>
                            </div>
                        }

                        <h3 style="margin:1rem 0 0.75rem;">{ section_heading }</h3>
                        { items.view(
                            "items",
                            html! {
                                <div class="empty-state" data-testid="tag-items-empty">
                                    {"No items have this tag yet."}
                                </div>
                            },
                            |items| if mode == "list" { html! {
                                <table class="entity-table" data-testid="tag-items-list">
                                    <thead>
                                        <tr>
                                            <th>{"Name"}</th>
                                            <th>{"Quantity"}</th>
                                            <th>{"Visibility"}</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        { for items.iter().map(|it| {
                                            let iid = it.id.clone();
                                            html! {
                                                <tr>
                                                    <td>
                                                        <Link<Route> to={Route::ItemDetail { id: iid }}>
                                                            { &it.name }
                                                        </Link<Route>>
                                                    </td>
                                                    <td>{ it.quantity }</td>
                                                    <td>
                                                        <span class={format!("badge badge-{}", it.final_visibility)}>
                                                            { &it.final_visibility }
                                                        </span>
                                                    </td>
                                                </tr>
                                            }
                                        }) }
                                    </tbody>
                                </table>
                                } } else { html! {
                                    <div class="entity-grid" data-testid="tag-items-grid">
                                        { for items.iter().map(|it| {
                                            let iid = it.id.clone();
                                            let thumb = it.image_small_thumbnail.as_deref().or(it.image.as_deref());
                                            html! {
                                                <Link<Route> to={Route::ItemDetail { id: iid }} classes="entity-card">
                                                    <div class="entity-card-cover">
                                                        if let Some(img) = thumb {
                                                            <img loading="lazy" src={format!("/{img}")} alt={it.name.clone()} />
                                                        } else {
                                                            <span class="entity-card-placeholder">{"Item"}</span>
                                                        }
                                                    </div>
                                                    <div class="entity-card-body">
                                                        <div class="entity-card-title">{ &it.name }</div>
                                                    </div>
                                                </Link<Route>>
                                            }
                                        }) }
                                    </div>
                                } },
                        ) }
                    </>
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}
