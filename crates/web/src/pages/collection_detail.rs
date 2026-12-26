use koillection_shared::{
    BreadcrumbItem, CollectionDto, CollectionTotalsDto, CollectionUpdateRequest, DatumDto, Feature,
    ItemDto, ReservedLabel,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::collection_totals::{view_counters, PriceTotals};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::datum_display::DatumDisplayList;
use crate::components::entry_table::{EntryRow, EntryTable};
use crate::components::features::IfFeature;
use crate::components::form_state::{list_or_warning, view_warnings};
use crate::components::layout::AppLayout;
use crate::components::list_options::{ListOptionsFields, OptionsOf};
use crate::components::name_filter::{use_name_filter, view_no_match};
use crate::components::page_task::spawn_page_task;
use crate::components::paged_list::use_paged_list;
use crate::formats::use_formats;
use crate::logic::display_settings::{
    section_patch, sorted_section_patch, ListOptions, SortedSectionSettings,
};
use crate::pages::collection_form::NewCollectionQuery;
use crate::pages::collections::{
    delete_collection_request, render_collections_grid, render_collections_list,
};
use crate::pages::item_detail::delete_item_request;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct CollectionDetailProps {
    pub id: String,
}

#[function_component(CollectionDetailPage)]
pub fn collection_detail_page(props: &CollectionDetailProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let collection = use_state(|| None::<CollectionDto>);
    let children = use_paged_list::<CollectionDto>();
    let items = use_paged_list::<ItemDto>();
    let data = use_state(Vec::<DatumDto>::new);
    let warnings = use_state(Vec::<String>::new);
    let breadcrumbs = use_state(Vec::<BreadcrumbItem>::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let show_config = use_state(|| false);
    let reload_trigger = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);
    let totals = use_state(|| None::<CollectionTotalsDto>);
    let formats = use_formats();
    let filter = use_name_filter();
    // The filter of the shown lists, and whether the lists without a filter have several entries
    let shown_filter = use_state(String::new);
    let filterable = use_state(|| false);
    // The value of `reload_trigger` that the collection was loaded for
    let loaded = use_state(|| None::<u32>);

    // Inline DisplayConfiguration form state
    let children_mode = use_state(|| "grid".to_string());
    let children_label = use_state(String::new);
    let items_mode = use_state(|| "grid".to_string());
    let items_sort = use_state(String::new);
    let items_dir = use_state(|| "ASC".to_string());
    let items_label = use_state(String::new);
    let children_options = use_state(ListOptions::default);
    let items_options = use_state(ListOptions::default);

    {
        let id = props.id.clone();
        let collection = collection.clone();
        let totals = totals.clone();
        let loaded = loaded.clone();
        let data = data.clone();
        let warnings = warnings.clone();
        let breadcrumbs = breadcrumbs.clone();
        let loading = loading.clone();
        let error = error.clone();
        let children_mode = children_mode.clone();
        let children_label = children_label.clone();
        let items_mode = items_mode.clone();
        let items_sort = items_sort.clone();
        let items_dir = items_dir.clone();
        let items_label = items_label.clone();
        let children_options = children_options.clone();
        let items_options = items_options.clone();

        use_effect_with((id, *reload_trigger), move |(col_id, reload)| {
            let col_id = col_id.clone();
            let reload = *reload;
            loading.set(true);
            spawn_page_task(async move {
                match api::fetch_collection(&col_id).await {
                    Ok(col) => {
                        children_mode.set(col.children_display_configuration.display_mode.clone());
                        children_label.set(
                            col.children_display_configuration
                                .label
                                .clone()
                                .unwrap_or_default(),
                        );
                        items_mode.set(col.items_display_configuration.display_mode.clone());
                        items_sort.set(
                            col.items_display_configuration
                                .sorting_property
                                .clone()
                                .unwrap_or_default(),
                        );
                        items_dir.set(col.items_display_configuration.sorting_direction.clone());
                        items_label.set(
                            col.items_display_configuration
                                .label
                                .clone()
                                .unwrap_or_default(),
                        );

                        children_options.set((&col.children_display_configuration).into());
                        items_options.set((&col.items_display_configuration).into());

                        collection.set(Some(col));
                        error.set(None);

                        if let Ok(crumbs) = api::fetch_collection_breadcrumbs(&col_id).await {
                            breadcrumbs.set(crumbs);
                        }
                        let mut failed = Vec::new();
                        let fields = api::fetch_collection_data(&col_id).await;
                        data.set(list_or_warning(fields, "custom fields", &mut failed));
                        match api::fetch_collection_totals(&col_id).await {
                            Ok(found) => totals.set(Some(found)),
                            Err(err) => {
                                totals.set(None);
                                failed.push(format!("The totals could not be loaded: {err}"));
                            }
                        }
                        warnings.set(failed);
                        // Starts the loading of the lists
                        loaded.set(Some(reload));
                    }
                    Err(err) => {
                        error.set(Some(err));
                        collection.set(None);
                        loading.set(false);
                    }
                }
            })
        });
    }

    {
        let id = props.id.clone();
        let collection = collection.clone();
        let children = children.clone();
        let items = items.clone();
        let loading = loading.clone();
        let shown_filter = shown_filter.clone();
        let filterable = filterable.clone();
        let is_loaded = *loaded == Some(*reload_trigger);

        use_effect_with(
            (is_loaded, *reload_trigger, filter.applied().to_string()),
            move |(is_loaded, _, filter)| {
                let filter = filter.clone();
                let col = (*collection).clone().filter(|_| *is_loaded);
                let task = col.map(|col| {
                    spawn_page_task(async move {
                        let config = col.children_display_configuration;
                        let (parent, title) = (id.clone(), filter.clone());
                        children
                            .replace(move |page| {
                                api::fetch_collection_children(
                                    &parent,
                                    &title,
                                    config.sorting_property.as_deref(),
                                    Some(&config.sorting_direction),
                                    page,
                                )
                            })
                            .await;
                        let config = col.items_display_configuration;
                        let name = filter.clone();
                        items
                            .replace(move |page| {
                                api::fetch_collection_items(
                                    &id,
                                    &name,
                                    config.sorting_property.as_deref(),
                                    Some(&config.sorting_direction),
                                    page,
                                )
                            })
                            .await;
                        if filter.is_empty() {
                            let total = children.list().total().unwrap_or(0)
                                + items.list().total().unwrap_or(0);
                            filterable.set(total > 1);
                        }
                        shown_filter.set(filter);
                        loading.set(false);
                    })
                });
                move || {
                    if let Some(cancel) = task {
                        cancel();
                    }
                }
            },
        );
    }

    let on_delete = {
        let id = props.id.clone();
        let collection = collection.clone();
        let navigator = navigator.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let Some(ref found) = *collection else {
                return;
            };
            let navigator = navigator.clone();
            let on_deleted = Callback::from(move |()| navigator.push(&Route::Collections));
            confirm.set(Some(delete_collection_request(
                &id,
                &found.title,
                on_deleted,
            )));
        })
    };

    let on_save_config = {
        let id = props.id.clone();
        let collection = collection.clone();
        let children_mode = children_mode.clone();
        let children_label = children_label.clone();
        let items_mode = items_mode.clone();
        let items_sort = items_sort.clone();
        let items_dir = items_dir.clone();
        let items_label = items_label.clone();
        let children_options = children_options.clone();
        let items_options = items_options.clone();
        let show_config = show_config.clone();
        let reload_trigger = reload_trigger.clone();
        let error = error.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let Some(ref saved) = *collection else {
                return;
            };
            let id = id.clone();
            let req = CollectionUpdateRequest {
                children_display_configuration: Some(children_options.add_changes(
                    &(&saved.children_display_configuration).into(),
                    section_patch(&children_mode, &children_label),
                )),
                items_display_configuration: Some(
                    items_options.add_changes(
                        &(&saved.items_display_configuration).into(),
                        sorted_section_patch(
                            saved
                                .items_display_configuration
                                .sorting_property
                                .as_deref(),
                            &SortedSectionSettings {
                                display_mode: &items_mode,
                                sorting_property: &items_sort,
                                sorting_direction: &items_dir,
                                label: &items_label,
                            },
                        ),
                    ),
                ),
                ..Default::default()
            };
            let show_config = show_config.clone();
            let reload_trigger = reload_trigger.clone();
            let error = error.clone();
            spawn_local(async move {
                match api::update_collection(&id, &req).await {
                    Ok(_) => {
                        show_config.set(false);
                        reload_trigger.set(*reload_trigger + 1);
                    }
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };

    let on_delete_row = |request: fn(&str, &str, Callback<()>) -> ConfirmRequest| {
        let confirm = confirm.clone();
        let reload_trigger = reload_trigger.clone();
        Callback::from(move |row: EntryRow| {
            let reload_trigger = reload_trigger.clone();
            let on_deleted = Callback::from(move |()| reload_trigger.set(*reload_trigger + 1));
            confirm.set(Some(request(&row.id, &row.name, on_deleted)));
        })
    };
    let on_delete_child = on_delete_row(delete_collection_request);
    let on_delete_item = on_delete_row(delete_item_request);

    let page_title = collection
        .as_ref()
        .map(|c| c.title.clone())
        .unwrap_or_else(|| "Collection".to_string());

    let col_id = props.id.clone();

    html! {
        <AppLayout title={page_title}>
            <div data-testid="collection-detail">
                <nav class="breadcrumbs" data-testid="collection-breadcrumbs">
                    <Link<Route> to={Route::Collections}>{"Collections"}</Link<Route>>
                    { for breadcrumbs.iter().map(|b| {
                        let bid = b.id.clone();
                        html! {
                            <>
                                <span>{"/"}</span>
                                <Link<Route> to={Route::CollectionDetail { id: bid }}>
                                    { &b.title }
                                </Link<Route>>
                            </>
                        }
                    }) }
                </nav>

                if let Some(ref err) = *error {
                    <div class="alert-error">{ err }</div>
                }

                if *loading {
                    <div class="empty-state">{"Loading collection..."}</div>
                } else if let Some(ref col) = *collection {
                    <>
                        <div class="page-header">
                            <div>
                                <h1 data-testid="collection-title">{ &col.title }</h1>
                                <span class={format!("badge badge-{}", col.final_visibility)}>
                                    { &col.final_visibility }
                                </span>
                                if let Some(totals) = &*totals {
                                    { view_counters(&totals.counters, &formats) }
                                }
                            </div>
                            <div class="page-actions">
                                <button
                                    type="button"
                                    class="btn btn-secondary"
                                    data-testid="collection-display-config-btn"
                                    onclick={{
                                        let show_config = show_config.clone();
                                        Callback::from(move |_| show_config.set(!*show_config))
                                    }}
                                >
                                    {"Display Settings"}
                                </button>
                                <Link<Route, NewCollectionQuery>
                                    to={Route::CollectionAdd}
                                    query={Some(NewCollectionQuery { parent: Some(col_id.clone()) })}
                                    classes="btn btn-secondary"
                                >
                                    <span data-testid="add-subcollection-btn">{"Add Subcollection"}</span>
                                </Link<Route, NewCollectionQuery>>
                                <IfFeature feature={Feature::Import}>
                                    <Link<Route>
                                        to={Route::CollectionImport { id: col_id.clone() }}
                                        classes="btn btn-secondary"
                                    >
                                        <span data-testid="collection-import-btn">{"Import CSV"}</span>
                                    </Link<Route>>
                                </IfFeature>
                                <Link<Route>
                                    to={Route::ItemAdd { id: col_id.clone() }}
                                    classes="btn btn-primary"
                                >
                                    <span data-testid="add-item-btn">{"Add Item"}</span>
                                </Link<Route>>
                                <IfFeature feature={Feature::Tags}>
                                    <Link<Route>
                                        to={Route::CollectionBatchTagging { id: col_id.clone() }}
                                        classes="btn btn-secondary"
                                    >
                                        <span data-testid="batch-tagging-btn">{"Batch Tagging"}</span>
                                    </Link<Route>>
                                </IfFeature>
                                <Link<Route>
                                    to={Route::CollectionEdit { id: col_id.clone() }}
                                    classes="btn btn-secondary"
                                >
                                    <span data-testid="edit-collection-btn">{"Edit"}</span>
                                </Link<Route>>
                                <button
                                    type="button"
                                    class="btn btn-danger"
                                    data-testid="delete-collection-btn"
                                    onclick={on_delete}
                                >
                                    {"Delete"}
                                </button>
                            </div>
                        </div>

                        if *show_config {
                            <form class="config-panel" onsubmit={on_save_config} data-testid="collection-display-config-form">
                                <div class="form-row">
                                    <div class="form-group">
                                        <label>{"Children Mode"}</label>
                                        <select
                                            value={(*children_mode).clone()}
                                            onchange={{
                                                let children_mode = children_mode.clone();
                                                Callback::from(move |e: Event| {
                                                    let sel: HtmlSelectElement = e.target_unchecked_into();
                                                    children_mode.set(sel.value());
                                                })
                                            }}
                                        >
                                            <option value="grid" selected={*children_mode == "grid"}>{"Grid"}</option>
                                            <option value="list" selected={*children_mode == "list"}>{"List"}</option>
                                        </select>
                                    </div>
                                    <div class="form-group">
                                        <label>{"Children Heading"}</label>
                                        <input
                                            type="text"
                                            value={(*children_label).clone()}
                                            oninput={{
                                                let children_label = children_label.clone();
                                                Callback::from(move |e: InputEvent| {
                                                    let input: HtmlInputElement = e.target_unchecked_into();
                                                    children_label.set(input.value());
                                                })
                                            }}
                                        />
                                    </div>
                                    <div class="form-group">
                                        <label>{"Items Mode"}</label>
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
                                        <label>{"Items Heading"}</label>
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
                                    <div class="form-group">
                                        <label>{"Sort Items By"}</label>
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
                                        <label>{"Sort Direction"}</label>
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
                                </div>
                                <ListOptionsFields
                                    title="Subcollections List"
                                    list={OptionsOf::Subcollections(col_id.clone())}
                                    options={children_options}
                                />
                                <ListOptionsFields
                                    title="Items List"
                                    list={OptionsOf::Items(col_id.clone())}
                                    options={items_options}
                                />
                                <button type="submit" class="btn btn-primary btn-sm">{"Save Display Settings"}</button>
                            </form>
                        }

                        { view_warnings(&warnings) }
                        <DatumDisplayList data={(*data).clone()} />
                        if let Some(totals) = &*totals {
                            <PriceTotals prices={totals.prices.clone()} />
                        }
                        if *filterable {
                            { filter.view() }
                        }

                        if !children.list().is_known_empty() {
                            <div class="section-header">
                                <h2>
                                    { col.children_display_configuration.label.as_deref().filter(|s| !s.is_empty()).unwrap_or("Subcollections") }
                                </h2>
                            </div>
                            { children.view("subcollections", Html::default(), |children| {
                                if col.children_display_configuration.display_mode == "list" {
                                    render_collections_list(
                                        children,
                                        (&col.children_display_configuration).into(),
                                        |id| Route::CollectionDetail { id },
                                        Some(on_delete_child),
                                    )
                                } else {
                                    render_collections_grid(
                                        children,
                                        col.children_display_configuration.show_number_of_items,
                                        &formats,
                                    )
                                }
                            }) }
                        }

                        // A filter hides the lists in which it finds nothing
                        if shown_filter.is_empty() || !items.list().is_known_empty() {
                            <div class="section-header">
                                <h2>
                                    { col.items_display_configuration.label.as_deref().filter(|s| !s.is_empty()).unwrap_or("Items") }
                                </h2>
                            </div>
                            { items.view(
                                "items",
                                html! {
                                    <div class="empty-state" data-testid="collection-items-empty">
                                        {"No items in this collection yet."}
                                    </div>
                                },
                                |items| {
                                    if col.items_display_configuration.display_mode == "list" {
                                        render_items_list(
                                            items,
                                            (&col.items_display_configuration).into(),
                                            |id| Route::ItemDetail { id },
                                            Some(on_delete_item),
                                        )
                                    } else {
                                        render_items_grid(
                                            items,
                                            col.items_display_configuration.show_item_quantities,
                                        )
                                    }
                                },
                            ) }
                        } else if children.list().is_known_empty() {
                            { view_no_match() }
                        }
                    </>
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

pub fn render_items_grid(items: &[ItemDto], show_quantities: bool) -> Html {
    html! {
        <div class="entity-grid" data-testid="items-grid">
            { for items.iter().map(|item| {
                let id = item.id.clone();
                let thumb = item.image_small_thumbnail.as_deref().or(item.image.as_deref());
                let initial = item.name.chars().next().unwrap_or('?').to_uppercase().to_string();
                let badge_class = format!("badge badge-{}", item.final_visibility);
                html! {
                    <Link<Route>
                        to={Route::ItemDetail { id: id.clone() }}
                        classes="entity-card"
                    >
                        <div class="entity-card-cover" style="background-color: var(--soft);">
                            if let Some(img) = thumb {
                                <img loading="lazy" src={format!("/{img}")} alt={item.name.clone()} />
                            } else {
                                <span>{ initial }</span>
                            }
                        </div>
                        <div class="entity-card-body" data-testid={format!("item-card-{id}")}>
                            <div class="entity-card-title">{ &item.name }</div>
                            <div class="entity-card-meta">
                                <span class={badge_class}>{ &item.final_visibility }</span>
                                if show_quantities && item.quantity > 1 {
                                    <span>{ format!("×{}", item.quantity) }</span>
                                }
                            </div>
                        </div>
                    </Link<Route>>
                }
            }) }
        </div>
    }
}

/// `on_delete` is `None` on pages for visitors.
pub fn render_items_list(
    items: &[ItemDto],
    options: ListOptions,
    route: impl Fn(String) -> Route,
    on_delete: Option<Callback<EntryRow>>,
) -> Html {
    let rows: Vec<EntryRow> = items
        .iter()
        .map(|item| EntryRow::item(item, route(item.id.clone())))
        .collect();
    html! {
        <EntryTable
            name_heading="Name"
            test_id="items-list"
            row_test_id="item-row"
            {options}
            {rows}
            {on_delete}
        />
    }
}
