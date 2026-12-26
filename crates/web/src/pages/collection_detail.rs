use koillection_shared::{
    BreadcrumbItem, CollectionDto, CollectionTotalsDto, CollectionUpdateRequest, DatumDto,
    DisplayConfigurationDto, DisplayConfigurationPatch, Feature, ItemDto,
};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::use_preferences;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::collection_totals::{view_count_facts, view_price_facts};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::dialog::Dialog;
use crate::components::display_dialog::{DisplayDialog, DisplayPart, ModeSwitch};
use crate::components::entry_grid::{view_collection_grid, view_cover, view_item_grid};
use crate::components::entry_table::{EntryRow, EntryTable};
use crate::components::features::{use_feature, IfFeature};
use crate::components::form_state::{list_or_warning, view_warnings};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::list_options::OptionsOf;
use crate::components::marks::view_visibility;
use crate::components::menu::Menu;
use crate::components::name_filter::{use_name_filter, view_no_match};
use crate::components::nav_link::NavLink;
use crate::components::page_head::{PageHead, SectionHead};
use crate::components::page_task::spawn_page_task;
use crate::components::paged_list::use_paged_list;
use crate::components::picture_viewer::FieldsWithPictures;
use crate::components::states::{Empty, LoadError, Message, MessageKind, Outline, Skeleton};
use crate::formats::use_formats;
use crate::i18n::Counted;
use crate::logic::display_settings::{changed_mode_patch, ListOptions};
use crate::logic::table_sort::TableSort;
use crate::navigation::{entry_crumbs, Crumb};
use crate::pages::batch_tagging::BatchTaggingForm;
use crate::pages::collections::{delete_collection_request, render_collections_list};
use crate::pages::item_detail::delete_item_request;
use crate::router::{ParentQuery, Route};

#[derive(Properties, PartialEq)]
pub struct CollectionDetailProps {
    pub id: String,
}

/// The two lists of a collection.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Children,
    Items,
}

impl Part {
    fn config(self, collection: &CollectionDto) -> &DisplayConfigurationDto {
        match self {
            Self::Children => &collection.children_display_configuration,
            Self::Items => &collection.items_display_configuration,
        }
    }

    fn default_heading(self) -> &'static str {
        match self {
            Self::Children => "Subcollections",
            Self::Items => "Items",
        }
    }

    fn heading(self, collection: &CollectionDto) -> String {
        let heading = self.config(collection).label.as_deref();
        heading
            .filter(|heading| !heading.is_empty())
            .unwrap_or(self.default_heading())
            .to_string()
    }

    /// The collection with another display mode for this list.
    fn with_mode(self, collection: &CollectionDto, mode: &str) -> CollectionDto {
        let mut changed = collection.clone();
        let config = match self {
            Self::Children => &mut changed.children_display_configuration,
            Self::Items => &mut changed.items_display_configuration,
        };
        config.display_mode = mode.to_string();
        changed
    }

    fn update(self, patch: DisplayConfigurationPatch) -> CollectionUpdateRequest {
        match self {
            Self::Children => CollectionUpdateRequest {
                children_display_configuration: Some(patch),
                ..Default::default()
            },
            Self::Items => CollectionUpdateRequest {
                items_display_configuration: Some(patch),
                ..Default::default()
            },
        }
    }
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
    let mode_error = use_state(|| None::<String>);
    let show_config = use_state(|| false);
    let tagging = use_state(|| false);
    let saving = use_state(|| false);
    let save_error = use_state(|| None::<String>);
    let reload_trigger = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);
    let totals = use_state(|| None::<CollectionTotalsDto>);
    let formats = use_formats();
    let preferences = use_preferences();
    let can_import = use_feature(Feature::Import);
    let filter = use_name_filter();
    // The filter of the shown lists, and the number of entries in both without a filter
    let shown_filter = use_state(String::new);
    let entry_count = use_state(|| 0usize);
    // The order that was chosen with the headings, for this visit only
    let visit_sort = use_state(|| None::<TableSort>);
    // What the subcollections were loaded for, because sorting the items leaves them alone
    let children_loaded = use_mut_ref(|| None::<(u32, String)>);
    // The value of `reload_trigger` that the collection was loaded for
    let loaded = use_state(|| None::<u32>);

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

        use_effect_with((id, *reload_trigger), move |(col_id, reload)| {
            let col_id = col_id.clone();
            let reload = *reload;
            spawn_page_task(async move {
                match api::fetch_collection(&col_id).await {
                    Ok(col) => {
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
        let entry_count = entry_count.clone();
        let children_loaded = children_loaded.clone();
        let is_loaded = *loaded == Some(*reload_trigger);

        use_effect_with(
            (
                is_loaded,
                *reload_trigger,
                filter.applied().to_string(),
                (*visit_sort).clone(),
            ),
            move |(is_loaded, reload, filter, visit_sort)| {
                let (reload, filter, visit_sort) = (*reload, filter.clone(), visit_sort.clone());
                let col = (*collection).clone().filter(|_| *is_loaded);
                let task = col.map(|col| {
                    spawn_page_task(async move {
                        let wanted = Some((reload, filter.clone()));
                        if *children_loaded.borrow() != wanted {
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
                            children_loaded.replace(wanted);
                        }
                        let sort = visit_sort
                            .unwrap_or_else(|| stored_sort(&col.items_display_configuration));
                        let name = filter.clone();
                        items
                            .replace(move |page| {
                                api::fetch_collection_items(
                                    &id,
                                    &name,
                                    sort.property(),
                                    Some(sort.direction()),
                                    page,
                                )
                            })
                            .await;
                        if filter.is_empty() {
                            let total = |total: Option<usize>| total.unwrap_or(0);
                            entry_count
                                .set(total(children.list().total()) + total(items.list().total()));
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

    let set_config_open = |open: bool| {
        let show_config = show_config.clone();
        let save_error = save_error.clone();
        Callback::from(move |()| {
            save_error.set(None);
            show_config.set(open);
        })
    };

    let on_save_config = {
        let id = props.id.clone();
        let show_config = show_config.clone();
        let saving = saving.clone();
        let save_error = save_error.clone();
        let reload_trigger = reload_trigger.clone();
        let visit_sort = visit_sort.clone();
        Callback::from(move |patches: Vec<DisplayConfigurationPatch>| {
            // In the order of the parts of the dialog
            let mut patches = patches.into_iter();
            let request = CollectionUpdateRequest {
                items_display_configuration: patches.next(),
                children_display_configuration: patches.next(),
                ..Default::default()
            };
            let id = id.clone();
            let show_config = show_config.clone();
            let saving = saving.clone();
            let save_error = save_error.clone();
            let reload_trigger = reload_trigger.clone();
            let visit_sort = visit_sort.clone();
            saving.set(true);
            spawn_local(async move {
                match api::update_collection(&id, &request).await {
                    Ok(_) => {
                        save_error.set(None);
                        show_config.set(false);
                        visit_sort.set(None);
                        reload_trigger.set(*reload_trigger + 1);
                    }
                    Err(err) => save_error.set(Some(err)),
                }
                saving.set(false);
            });
        })
    };

    let view_mode_switch = |col: &CollectionDto, part: Part| {
        let onchange = {
            let collection = collection.clone();
            let mode_error = mode_error.clone();
            Callback::from(move |mode: &'static str| {
                let Some(saved) = (*collection).clone() else {
                    return;
                };
                let Some(patch) = changed_mode_patch(&part.config(&saved).display_mode, mode)
                else {
                    return;
                };
                collection.set(Some(part.with_mode(&saved, mode)));
                let collection = collection.clone();
                let mode_error = mode_error.clone();
                spawn_local(async move {
                    match api::update_collection(&saved.id, &part.update(patch)).await {
                        Ok(_) => mode_error.set(None),
                        Err(err) => {
                            collection.set(Some(saved));
                            mode_error.set(Some(err));
                        }
                    }
                });
            })
        };
        html! {
            <ModeSwitch
                label={format!("Show {} as", part.heading(col))}
                mode={part.config(col).display_mode.clone()}
                {onchange}
            />
        }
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
    let crumbs = entry_crumbs(
        Crumb::page("nav.collections", Route::Collections),
        &breadcrumbs,
        Some(&col_id),
        |id| Route::CollectionDetail { id },
    );

    let view_add_item = |test_id: Option<&'static str>| {
        html! {
            <LinkButton
                to={Route::ItemAdd { id: col_id.clone() }}
                kind={ButtonKind::Main}
                icon={Icon::Plus}
                {test_id}
            >
                {"Add item"}
            </LinkButton>
        }
    };
    let new_subcollection = ParentQuery {
        parent: Some(col_id.clone()),
    };

    let set_tagging = |open: bool| {
        let tagging = tagging.clone();
        Callback::from(move |()| tagging.set(open))
    };
    let view_head = |col: &CollectionDto| {
        let mut facts = Vec::new();
        if let Some(totals) = &*totals {
            facts.push(view_count_facts(
                &[
                    (Counted::Items, totals.counters.items),
                    (Counted::Subcollections, totals.counters.collections),
                ],
                &formats,
            ));
            if !totals.prices.is_empty() {
                facts.push(view_price_facts(&totals.prices, &formats));
            }
        }
        facts.push(view_visibility(&col.final_visibility));
        html! {
            <PageHead
                title={col.title.clone()}
                title_test_id="collection-title"
                cover={view_cover(col.image.as_deref(), &col.title, Some(&col.color))}
                {facts}
            >
                { view_add_item(Some("add-item-btn")) }
                <Button
                    icon={Icon::Sliders}
                    onclick={set_config_open(true).reform(|_: MouseEvent| ())}
                    test_id="collection-display-config-btn"
                >
                    {"Display"}
                </Button>
                <Menu
                    label={html! { <>{ Icon::More }<span class="sr">{"More actions"}</span></> }}
                    from_left=true
                    test_id="collection-menu"
                >
                    <Link<Route, ParentQuery>
                        to={Route::CollectionAdd}
                        query={Some(new_subcollection.clone())}
                    >
                        { Icon::Plus }
                        <span data-testid="add-subcollection-btn">{"Add subcollection"}</span>
                    </Link<Route, ParentQuery>>
                    <NavLink
                        to={Route::CollectionEdit { id: col_id.clone() }}
                        test_id="edit-collection-btn"
                    >
                        { Icon::Edit }{"Edit collection"}
                    </NavLink>
                    <IfFeature feature={Feature::Import}>
                        <NavLink
                            to={Route::CollectionImport { id: col_id.clone() }}
                            test_id="collection-import-btn"
                        >
                            { Icon::Upload }{"Import from CSV"}
                        </NavLink>
                    </IfFeature>
                    <IfFeature feature={Feature::Tags}>
                        <button
                            type="button"
                            onclick={set_tagging(true).reform(|_: MouseEvent| ())}
                            data-testid="batch-tagging-btn"
                        >
                            { Icon::Tag }{"Tag all items"}
                        </button>
                    </IfFeature>
                    <hr />
                    <button
                        type="button"
                        class="red"
                        onclick={on_delete}
                        data-testid="delete-collection-btn"
                    >
                        { Icon::Delete }{"Delete"}
                    </button>
                </Menu>
                if *entry_count > 1 {
                    { filter.view("Filter this collection") }
                }
            </PageHead>
        }
    };

    let view_empty = || {
        html! {
            <Empty
                title="Nothing here yet"
                text={if can_import {
                    "Add the first item, or bring in a list you already have."
                } else {
                    "Add the first item."
                }}
                test_id="collection-items-empty"
            >
                { view_add_item(None) }
                <Link<Route, ParentQuery>
                    to={Route::CollectionAdd}
                    query={Some(new_subcollection.clone())}
                    classes="btn"
                >
                    {"Add subcollection"}
                </Link<Route, ParentQuery>>
                <IfFeature feature={Feature::Import}>
                    <LinkButton
                        to={Route::CollectionImport { id: col_id.clone() }}
                        icon={Icon::Upload}
                    >
                        {"Import from CSV"}
                    </LinkButton>
                </IfFeature>
            </Empty>
        }
    };

    let view_children = |col: &CollectionDto| {
        html! {
            <section>
                <SectionHead title={Part::Children.heading(col)}>
                    { view_mode_switch(col, Part::Children) }
                </SectionHead>
                { children.view("subcollections", Html::default(), |children| {
                    let config = &col.children_display_configuration;
                    let options = ListOptions::from(config);
                    if config.display_mode == "list" {
                        render_collections_list(
                            children,
                            options,
                            |id| Route::CollectionDetail { id },
                            Some(on_delete_child),
                        )
                    } else {
                        view_collection_grid(children, &options, &formats)
                    }
                }) }
            </section>
        }
    };

    let view_items = |col: &CollectionDto| {
        html! {
            <section>
                <SectionHead title={Part::Items.heading(col)}>
                    if !items.list().is_known_empty() {
                        { view_mode_switch(col, Part::Items) }
                    }
                </SectionHead>
                { items.view(
                    "items",
                    html! {
                        <Empty
                            title="No items in this collection yet."
                            test_id="collection-items-empty"
                        >
                            { view_add_item(None) }
                        </Empty>
                    },
                    |items| {
                        let config = &col.items_display_configuration;
                        let options = ListOptions::from(config);
                        if config.display_mode == "list" {
                            let sort = (*visit_sort).clone();
                            let on_sort = Callback::from(move |sort| visit_sort.set(Some(sort)));
                            html! {
                                <EntryTable
                                    test_id="items-list"
                                    row_test_id="item-row"
                                    {options}
                                    rows={item_rows(items, |id| Route::ItemDetail { id })}
                                    on_delete={on_delete_item}
                                    sort={sort.unwrap_or_else(|| stored_sort(config))}
                                    {on_sort}
                                    panel=true
                                />
                            }
                        } else {
                            view_item_grid(
                                items,
                                &options,
                                preferences.names_in_grid,
                                |id| Route::ItemDetail { id },
                                &formats,
                            )
                        }
                    },
                ) }
            </section>
        }
    };

    html! {
        <AppLayout title={page_title} {crumbs}>
            <div data-testid="collection-detail">
                if let Some(ref err) = *error {
                    <LoadError
                        text={format!("The collection could not be loaded: {err}")}
                        on_retry={{
                            let reload_trigger = reload_trigger.clone();
                            Callback::from(move |()| reload_trigger.set(*reload_trigger + 1))
                        }}
                    />
                } else if let Some(col) = (*collection).as_ref().filter(|_| !*loading) {
                    { view_head(col) }
                    <DisplayDialog
                        open={*show_config}
                        parts={vec![
                            DisplayPart {
                                name: Part::Items.default_heading(),
                                list: OptionsOf::Items(col_id.clone()),
                                saved: (&col.items_display_configuration).into(),
                            },
                            DisplayPart {
                                name: Part::Children.default_heading(),
                                list: OptionsOf::Subcollections(col_id.clone()),
                                saved: (&col.children_display_configuration).into(),
                            },
                        ]}
                        saving={*saving}
                        error={(*save_error).clone()}
                        on_close={set_config_open(false)}
                        on_save={on_save_config}
                        test_id="collection-display-config-form"
                    />
                    if let Some(ref err) = *mode_error {
                        <Message kind={MessageKind::Error}>{ err }</Message>
                    }
                    { view_warnings(&warnings) }
                    <div class="about"><FieldsWithPictures data={(*data).clone()} /></div>

                    if !children.list().is_known_empty() {
                        { view_children(col) }
                    }
                    // A filter hides the lists in which it finds nothing
                    if !shown_filter.is_empty() {
                        if !items.list().is_known_empty() {
                            { view_items(col) }
                        } else if children.list().is_known_empty() {
                            { view_no_match() }
                        }
                    } else if items.list().is_known_empty() && children.list().is_known_empty() {
                        { view_empty() }
                    } else {
                        { view_items(col) }
                    }
                } else {
                    <Skeleton outline={Outline::Grid} label="Loading collection..." />
                }
                <Dialog
                    id="tagging"
                    open={*tagging}
                    title="Tag all items"
                    on_close={set_tagging(false)}
                    test_id="batch-tagging-dialog"
                >
                    if let Some(col) = (*collection).as_ref().filter(|_| *tagging) {
                        <BatchTaggingForm
                            collection={col.clone()}
                            in_dialog=true
                            on_saved={set_tagging(false)}
                            on_cancel={set_tagging(false)}
                        />
                    }
                </Dialog>
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

fn stored_sort(config: &DisplayConfigurationDto) -> TableSort {
    TableSort::stored(
        config.sorting_property.as_deref(),
        &config.sorting_direction,
    )
}

fn item_rows(items: &[ItemDto], route: impl Fn(String) -> Route) -> Vec<EntryRow> {
    let row = |item: &ItemDto| EntryRow::item(item, route(item.id.clone()));
    items.iter().map(row).collect()
}

/// `on_delete` is `None` on pages for visitors.
pub fn render_items_list(
    items: &[ItemDto],
    options: ListOptions,
    route: impl Fn(String) -> Route,
    on_delete: Option<Callback<EntryRow>>,
) -> Html {
    html! {
        <EntryTable
            test_id="items-list"
            row_test_id="item-row"
            {options}
            rows={item_rows(items, route)}
            {on_delete}
        />
    }
}
