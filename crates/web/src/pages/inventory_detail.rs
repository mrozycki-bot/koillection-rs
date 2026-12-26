use std::collections::HashMap;
use std::rc::Rc;

use gloo_events::{EventListener, EventListenerOptions};
use gloo_timers::callback::Timeout;
use koillection_shared::{InventoryCheckRequest, InventoryDto};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlElement, HtmlInputElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::entry_grid::view_cover;
use crate::components::field::Checkbox;
use crate::components::form_state::{use_edited, Edited};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::marks::view_progress;
use crate::components::menu::Menu;
use crate::components::name_filter::{use_name_filter, view_no_match};
use crate::components::name_table::view_delete_entry;
use crate::components::page_head::PageHead;
use crate::components::page_task::spawn_page_task;
use crate::components::states::{Empty, LoadError, Message, MessageKind, Outline, Skeleton};
use crate::logic::check_queue::CheckQueue;
use crate::logic::format::format_count;
use crate::logic::inventory::{
    progress_of, set_checked, update, ItemFilter, Shared, Shelf, ShelfItem,
};
use crate::logic::paging::{last_page, PAGE_SIZE};
use crate::pages::inventories::delete_inventory_request;
use crate::router::Route;

/// All collections of a smaller inventory are open from the start.
const ITEMS_TO_OPEN: u64 = 200;

#[derive(Clone)]
struct Inventory {
    name: String,
    shelves: Vec<Shared<Shelf>>,
}

impl Inventory {
    fn new(saved: InventoryDto) -> Self {
        Self {
            shelves: Shelf::all(&saved.content),
            name: saved.name,
        }
    }
}

#[derive(Properties, PartialEq)]
pub struct InventoryDetailProps {
    pub id: String,
}

#[function_component(InventoryDetailPage)]
pub fn inventory_detail_page(props: &InventoryDetailProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let inventory = use_edited(|| None::<Inventory>);
    let queue = use_mut_ref(CheckQueue::default);
    let loading = use_state(|| true);
    let attempt = use_state(|| 0u32);
    let error = use_state(|| None::<String>);
    let confirm = use_state(|| None::<ConfirmRequest>);
    let hides_checked = use_state(|| false);
    let filter = use_name_filter();

    {
        let id = props.id.clone();
        let inventory = inventory.clone();
        let loading = loading.clone();
        let error = error.clone();
        use_effect_with((id, *attempt), move |(id, _)| {
            let id = id.clone();
            loading.set(true);
            spawn_page_task(async move {
                match api::fetch_inventory(&id).await {
                    Ok(found) => {
                        inventory.edit(|inventory| *inventory = Some(Inventory::new(found)));
                        error.set(None);
                    }
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            })
        });
    }
    {
        // The browser asks before it closes a page with checks that are not saved yet
        let queue = queue.clone();
        use_effect_with((), move |()| {
            let listener = EventListener::new_with_options(
                &gloo_utils::window(),
                "beforeunload",
                EventListenerOptions::enable_prevent_default(),
                move |event| {
                    if queue.borrow().is_sending() {
                        event.prevent_default();
                    }
                },
            );
            move || drop(listener)
        });
    }

    let on_toggle_item = {
        let inv_id = props.id.clone();
        let inventory = inventory.clone();
        let error = error.clone();

        Callback::from(move |(item_id, checked): (String, bool)| {
            // At once, not only when the server has answered
            show_checked(&inventory, &item_id, checked);
            if !queue.borrow_mut().push(item_id, checked) {
                return;
            }
            let inv_id = inv_id.clone();
            let queue = queue.clone();
            let inventory = inventory.clone();
            let error = error.clone();
            spawn_local(async move {
                error.set(None);
                loop {
                    let Some((item_id, checked)) = queue.borrow_mut().next() else {
                        break;
                    };
                    let req = InventoryCheckRequest { item_id, checked };
                    match api::check_inventory_item(&inv_id, &req).await {
                        // Also brings what others have checked. An earlier answer does not know the
                        // checks that are still waiting.
                        Ok(saved) if queue.borrow().is_last() => {
                            inventory.edit(move |inventory| {
                                if let Some(inventory) = inventory {
                                    update(&mut inventory.shelves, &saved.content);
                                }
                            });
                        }
                        Ok(_) => {}
                        Err(err) => {
                            error.set(Some(err));
                            if !queue.borrow().is_waiting(&req.item_id) {
                                show_checked(&inventory, &req.item_id, !checked);
                            }
                        }
                    }
                }
            });
        })
    };

    // The same callback for every render, so that the rows need not be drawn again
    let on_toggle = {
        let latest = use_mut_ref(|| None);
        latest.replace(Some(on_toggle_item));
        use_callback((), move |check: (String, bool), ()| {
            let on_toggle: Option<Callback<(String, bool)>> = latest.borrow().clone();
            if let Some(on_toggle) = on_toggle {
                on_toggle.emit(check);
            }
        })
    };

    let on_delete = {
        let id = props.id.clone();
        let inventory = inventory.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let Some(ref found) = *inventory else {
                return;
            };
            let navigator = navigator.clone();
            let on_deleted = Callback::from(move |()| navigator.push(&Route::Inventories));
            confirm.set(Some(delete_inventory_request(&id, &found.name, on_deleted)));
        })
    };

    let title = inventory
        .as_ref()
        .map_or("Inventory".to_string(), |inventory| inventory.name.clone());
    let items = ItemFilter::new(filter.applied(), *hides_checked);
    let view = |inventory: &Inventory| {
        let progress = progress_of(&inventory.shelves);
        let is_open = progress.total <= ITEMS_TO_OPEN;
        let is_found = inventory
            .shelves
            .iter()
            .any(|shelf| items.shows_shelf(shelf));
        let facts = html! {
            <span data-testid="inventory-progress">
                { format!(
                    "{} of {} items checked",
                    format_count(progress.checked as usize),
                    format_count(progress.total as usize),
                ) }
            </span>
        };
        html! {
            <>
                <PageHead
                    title={inventory.name.clone()}
                    title_test_id="inventory-name"
                    facts={vec![facts]}
                >
                    <Checkbox
                        label="Hide checked items"
                        checked={*hides_checked}
                        onchange={
                            let hides_checked = hides_checked.clone();
                            Callback::from(move |hides| hides_checked.set(hides))
                        }
                        test_id="inventory-hide-checked"
                    />
                    <Menu
                        label={html! { <>{ Icon::More }<span class="sr">{"More actions"}</span></> }}
                        from_left=true
                        test_id="inventory-menu"
                    >
                        { view_delete_entry(on_delete, "delete-inventory-btn") }
                    </Menu>
                    { filter.view("Filter by name") }
                </PageHead>
                <div class="inventory-bar">
                    { view_progress("Checked items", progress.checked as f64, progress.total as f64) }
                </div>
                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error} test_id="inventory-error">
                        { format!("A check was not saved: {err}") }
                    </Message>
                }
                if inventory.shelves.is_empty() {
                    <Empty title="This inventory has no collections" />
                } else {
                    if !is_found {
                        { view_no_match() }
                    }
                    <div class="tree">
                        { for inventory.shelves.iter().enumerate().map(|(i, shelf)| html! {
                            <CollectionPart
                                key={shelf.id.to_string()}
                                shelf={shelf.clone()}
                                filter={items.clone()}
                                is_open={is_open || i == 0}
                                on_toggle={on_toggle.clone()}
                            />
                        }) }
                    </div>
                }
            </>
        }
    };

    html! {
        <AppLayout {title}>
            <div class="inventory" data-testid="inventory-detail">
                if *loading {
                    <Skeleton outline={Outline::Table} label="Loading inventory..." />
                } else if let Some(ref found) = *inventory {
                    { view(found) }
                } else if let Some(ref err) = *error {
                    <LoadError
                        text={format!("The inventory could not be loaded: {err}")}
                        on_retry={Callback::from(move |()| attempt.set(*attempt + 1))}
                    />
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

fn show_checked(inventory: &Edited<Option<Inventory>>, item_id: &str, checked: bool) {
    let item_id = item_id.to_string();
    inventory.edit(move |inventory| {
        if let Some(inventory) = inventory {
            set_checked(&mut inventory.shelves, &item_id, checked);
        }
    });
}

#[derive(Properties, PartialEq)]
struct CollectionPartProps {
    shelf: Shared<Shelf>,
    filter: ItemFilter,
    /// Whether it is open until the user changes that.
    is_open: bool,
    on_toggle: Callback<(String, bool)>,
}

/// Small pictures of items by their id. An inventory itself has only names.
type Pictures = Rc<HashMap<String, AttrValue>>;

/// A collection that opens and closes, with its items and the collections below it.
///
/// It stays in the page if the filter finds nothing in it, to remember whether it is open.
#[function_component(CollectionPart)]
fn collection_part(props: &CollectionPartProps) -> Html {
    let CollectionPartProps {
        shelf,
        filter,
        on_toggle,
        ..
    } = props;
    let chosen = use_state(|| props.is_open);
    // Everything that is found is visible
    let is_open = *chosen || filter.has_text();
    let pictures = use_state(Pictures::default);
    {
        let pictures = pictures.clone();
        let id = (is_open && shelf.has_items()).then(|| shelf.id.to_string());
        use_effect_with(id, move |id| {
            let id = id.clone().filter(|_| pictures.is_empty());
            spawn_page_task(async move {
                // Without them, the items have their first letter
                if let Some(Ok(found)) = match id {
                    Some(id) => Some(fetch_pictures(&id).await),
                    None => None,
                } {
                    pictures.set(Rc::new(found));
                }
            })
        });
    }
    let on_open = {
        let chosen = chosen.clone();
        Callback::from(move |_: MouseEvent| chosen.set(!is_open))
    };
    let progress = shelf.progress;

    html! {
        <div data-testid="inventory-collection-node" hidden={!filter.shows_shelf(shelf)}>
            <button
                type="button"
                class="tree-head"
                aria-expanded={if is_open { "true" } else { "false" }}
                // Closing would do nothing while the filter keeps it open
                disabled={filter.has_text()}
                onclick={on_open}
            >
                { Icon::Right }
                <b>{ &shelf.title }</b>
                <small>
                    { format!(
                        "{} of {}",
                        format_count(progress.checked as usize),
                        format_count(progress.total as usize),
                    ) }
                </small>
            </button>
            if is_open {
                <div role="list">
                    { for shelf.groups.iter().enumerate().map(|(i, items)| html! {
                        <ItemGroup
                            key={i}
                            items={items.clone()}
                            filter={filter.clone()}
                            pictures={(*pictures).clone()}
                            on_toggle={on_toggle.clone()}
                        />
                    }) }
                </div>
                <div class="tree-below">
                    { for shelf
                        .children
                        .iter()
                        .map(|child| html! {
                            <CollectionPart
                                key={child.id.to_string()}
                                shelf={child.clone()}
                                filter={filter.clone()}
                                is_open={props.is_open}
                                on_toggle={on_toggle.clone()}
                            />
                        }) }
                </div>
            }
        </div>
    }
}

async fn fetch_pictures(collection_id: &str) -> Result<HashMap<String, AttrValue>, String> {
    let mut pictures = HashMap::new();
    for page in 1.. {
        let loaded = api::fetch_bare_collection_items(collection_id, page).await?;
        pictures.extend(loaded.entries.into_iter().filter_map(|item| {
            let picture = item.image_small_thumbnail.or(item.image)?;
            Some((item.id, picture.into()))
        }));
        if page >= last_page(loaded.total, PAGE_SIZE) {
            break;
        }
    }
    Ok(pictures)
}

#[derive(Properties, PartialEq)]
struct ItemGroupProps {
    items: Shared<[ShelfItem]>,
    filter: ItemFilter,
    pictures: Pictures,
    on_toggle: Callback<(String, bool)>,
}

/// Some rows. As a component, they are drawn again only when one of them changes, which matters
/// with thousands of items.
#[function_component(ItemGroup)]
fn item_group(props: &ItemGroupProps) -> Html {
    let ItemGroupProps {
        items,
        filter,
        pictures,
        on_toggle,
    } = props;
    let rows: Vec<_> = items
        .iter()
        .filter(|item| filter.shows(item))
        .map(|item| {
            let onchange = {
                let id = item.id.to_string();
                let hides_checked = filter.hides_checked;
                on_toggle.reform(move |e: Event| {
                    let input: HtmlInputElement = e.target_unchecked_into();
                    if hides_checked {
                        keep_place(&input);
                    }
                    (id.clone(), input.checked())
                })
            };
            let picture = pictures.get(item.id.as_str()).map(AttrValue::as_str);
            html! {
                <div key={item.id.to_string()} role="listitem">
                    <label class="ck">
                        <input
                            type="checkbox"
                            checked={item.checked}
                            {onchange}
                            data-testid="inventory-item-checkbox"
                        />
                        <span class="pic" aria-hidden="true">
                            { view_cover(picture, &item.name, None) }
                        </span>
                        <span>{ &item.name }</span>
                    </label>
                </div>
            }
        })
        .collect();
    if rows.is_empty() {
        return Html::default();
    }
    html! {
        <div
            role="presentation"
            class="inventory-rows"
            style={format!("--rows: {}", rows.len())}
        >
            { for rows }
        </div>
    }
}

/// A row that disappears takes the focus with it, so the one that takes its place gets it.
fn keep_place(input: &HtmlInputElement) {
    let rows = || {
        let selector = "[data-testid=inventory-item-checkbox]";
        gloo_utils::document().query_selector_all(selector).ok()
    };
    let input = input.clone();
    let Some(place) =
        rows().and_then(|rows| (0..rows.length()).find(|i| rows.get(*i).as_ref() == Some(&input)))
    else {
        return;
    };
    Timeout::new(0, move || {
        if input.is_connected() {
            return;
        }
        let next =
            rows().and_then(|rows| rows.get(place).or_else(|| rows.get(place.checked_sub(1)?)));
        if let Some(next) = next {
            let _ = next.unchecked_into::<HtmlElement>().focus();
        }
    })
    .forget();
}
