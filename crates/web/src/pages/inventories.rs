use std::collections::HashSet;

use koillection_shared::{
    set_inventory_item_checked, CollectionDto, InventoryCheckRequest, InventoryCollectionSnapshot,
    InventoryCreateRequest, InventoryDto,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::form_state::{use_edited, Edited};
use crate::components::layout::AppLayout;
use crate::components::states::{Empty, Message, MessageKind, Outline, Skeleton};
use crate::formats::use_formats;
use crate::logic::check_queue::CheckQueue;
use crate::router::Route;

#[function_component(InventoriesPage)]
pub fn inventories_page() -> Html {
    let formats = use_formats();
    let inventories = use_state(Vec::<InventoryDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let reload_tick = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);

    {
        let inventories = inventories.clone();
        let loading = loading.clone();
        let error = error.clone();
        let tick = *reload_tick;

        use_effect_with(tick, move |_| {
            loading.set(true);
            spawn_local(async move {
                match api::fetch_inventories().await {
                    Ok(list) => {
                        inventories.set(list);
                        error.set(None);
                    }
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    let on_delete = {
        let reload_tick = reload_tick.clone();
        let confirm = confirm.clone();
        Callback::from(move |(id, name): (String, String)| {
            let reload_tick = reload_tick.clone();
            confirm.set(Some(ConfirmRequest::delete(
                "inventory",
                &name,
                "",
                move || {
                    let id = id.clone();
                    let reload_tick = reload_tick.clone();
                    async move {
                        api::delete_inventory(&id).await?;
                        reload_tick.set(*reload_tick + 1);
                        Ok(())
                    }
                },
            )));
        })
    };

    html! {
        <AppLayout title="Inventories">
            <div data-testid="inventories-page">
                <div class="page-header">
                    <h1>{"Inventories"}</h1>
                    <Link<Route> to={Route::InventoryAdd} classes="btn btn-primary">
                        <span data-testid="add-inventory-btn">{"New Inventory"}</span>
                    </Link<Route>>
                </div>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }

                if *loading {
                    <Skeleton outline={Outline::Table} label="Loading inventories..." />
                } else if inventories.is_empty() {
                    if error.is_none() {
                        <Empty title="No inventories yet." />
                    }
                } else {
                    <div class="card">
                        <table class="data-table">
                            <thead>
                                <tr>
                                    <th>{"Name"}</th>
                                    <th>{"Progress"}</th>
                                    <th>{"Created At"}</th>
                                    <th>{"Actions"}</th>
                                </tr>
                            </thead>
                            <tbody>
                                { for inventories.iter().map(|inv| {
                                    let total: u64 = inv.content.iter().map(|c| c.total_items).sum();
                                    let checked: u64 = inv.content.iter().map(|c| c.total_checked_items).sum();
                                    let inv_id = inv.id.clone();
                                    let to_delete = (inv.id.clone(), inv.name.clone());
                                    let on_delete = on_delete.clone();
                                    html! {
                                        <tr data-testid="inventory-row">
                                            <td>
                                                <Link<Route> to={Route::InventoryDetail { id: inv_id }}>
                                                    { &inv.name }
                                                </Link<Route>>
                                            </td>
                                            <td>{ format!("{checked} / {total}") }</td>
                                            <td>{ formats.timestamp_day(&inv.created_at) }</td>
                                            <td>
                                                <button
                                                    type="button"
                                                    class="btn btn-danger btn-sm"
                                                    data-testid="delete-inventory-btn"
                                                    onclick={Callback::from(move |_| on_delete.emit(to_delete.clone()))}
                                                >
                                                    {"Delete"}
                                                </button>
                                            </td>
                                        </tr>
                                    }
                                }) }
                            </tbody>
                        </table>
                    </div>
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

#[function_component(InventoryFormPage)]
pub fn inventory_form_page() -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let name = use_state(String::new);
    let collections = use_state(Vec::<CollectionDto>::new);
    let select_all = use_state(|| true);
    let selected_ids = use_state(HashSet::<String>::new);
    let error = use_state(|| None::<String>);
    let submitting = use_state(|| false);

    {
        let collections = collections.clone();
        let error = error.clone();
        use_effect_with((), move |_| {
            spawn_local(async move {
                match api::fetch_all_collections().await {
                    Ok(list) => collections.set(list),
                    Err(err) => error.set(Some(format!(
                        "The list of collections could not be loaded: {err}"
                    ))),
                }
            });
            || ()
        });
    }

    let on_submit = {
        let name = name.clone();
        let select_all = select_all.clone();
        let selected_ids = selected_ids.clone();
        let error = error.clone();
        let submitting = submitting.clone();
        let navigator = navigator.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let name_val = (*name).trim().to_string();
            if name_val.is_empty() {
                error.set(Some("Name is required.".to_string()));
                return;
            }
            let collection_ids: Vec<String> = if *select_all {
                vec!["all".to_string()]
            } else {
                selected_ids.iter().cloned().collect()
            };

            let error = error.clone();
            let submitting = submitting.clone();
            let navigator = navigator.clone();
            submitting.set(true);

            spawn_local(async move {
                let req = InventoryCreateRequest {
                    name: name_val,
                    collection_ids,
                };
                match api::create_inventory(&req).await {
                    Ok(inv) => navigator.push(&Route::InventoryDetail { id: inv.id }),
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    html! {
        <AppLayout title="New Inventory">
            <div class="card" style="max-width: 640px;">
                <h1>{"New Inventory"}</h1>
                <form onsubmit={on_submit} data-testid="inventory-form">
                    if let Some(ref err) = *error {
                        <Message kind={MessageKind::Error}>{ err }</Message>
                    }

                    <div class="form-group">
                        <label for="inventory-name">{"Name"}</label>
                        <input
                            id="inventory-name"
                            type="text"
                            required=true
                            data-testid="inventory-name-input"
                            value={(*name).clone()}
                            oninput={{
                                let name = name.clone();
                                Callback::from(move |e: InputEvent| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    name.set(input.value());
                                })
                            }}
                        />
                    </div>

                    <div class="form-group">
                        <label>{"Collections to include"}</label>
                        <div style="margin-top:0.4rem;">
                            <label style="display:flex;align-items:center;gap:0.5rem;">
                                <input
                                    type="checkbox"
                                    data-testid="inventory-select-all"
                                    checked={*select_all}
                                    onchange={{
                                        let select_all = select_all.clone();
                                        Callback::from(move |e: Event| {
                                            let input: HtmlInputElement = e.target_unchecked_into();
                                            select_all.set(input.checked());
                                        })
                                    }}
                                />
                                <span>{"All collections"}</span>
                            </label>
                        </div>

                        if !*select_all {
                            <div style="margin-top:0.5rem;display:flex;flex-direction:column;gap:0.35rem;">
                                { for collections.iter().map(|col| {
                                    let cid = col.id.clone();
                                    let is_checked = selected_ids.contains(&cid);
                                    let selected_ids = selected_ids.clone();
                                    html! {
                                        <label style="display:flex;align-items:center;gap:0.5rem;">
                                            <input
                                                type="checkbox"
                                                checked={is_checked}
                                                onchange={Callback::from(move |e: Event| {
                                                    let input: HtmlInputElement = e.target_unchecked_into();
                                                    let mut next = (*selected_ids).clone();
                                                    if input.checked() {
                                                        next.insert(cid.clone());
                                                    } else {
                                                        next.remove(&cid);
                                                    }
                                                    selected_ids.set(next);
                                                })}
                                            />
                                            <span>{ &col.title }</span>
                                        </label>
                                    }
                                }) }
                            </div>
                        }
                    </div>

                    <div style="display:flex;gap:0.75rem;">
                        <button
                            type="submit"
                            class="btn btn-primary"
                            disabled={*submitting}
                            data-testid="inventory-submit"
                        >
                            { if *submitting { "Creating..." } else { "Create Inventory" } }
                        </button>
                        <Link<Route> to={Route::Inventories} classes="btn btn-secondary">
                            {"Cancel"}
                        </Link<Route>>
                    </div>
                </form>
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
pub struct InventoryDetailProps {
    pub id: String,
}

#[function_component(InventoryDetailPage)]
pub fn inventory_detail_page(props: &InventoryDetailProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let inventory = use_edited(|| None::<InventoryDto>);
    let queue = use_mut_ref(CheckQueue::default);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let confirm = use_state(|| None::<ConfirmRequest>);

    {
        let id = props.id.clone();
        let inventory = inventory.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with(id, move |inv_id| {
            let inv_id = inv_id.clone();
            loading.set(true);
            spawn_local(async move {
                match api::fetch_inventory(&inv_id).await {
                    Ok(found) => {
                        inventory.edit(|inventory| *inventory = Some(found));
                        error.set(None);
                    }
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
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
                            inventory.edit(|inventory| *inventory = Some(saved));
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

    let on_delete = {
        let id = props.id.clone();
        let inventory = inventory.clone();
        let navigator = navigator.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let Some(ref found) = *inventory else {
                return;
            };
            let request = ConfirmRequest::delete("inventory", &found.name, "", {
                let id = id.clone();
                let navigator = navigator.clone();
                move || {
                    let id = id.clone();
                    let navigator = navigator.clone();
                    async move {
                        api::delete_inventory(&id).await?;
                        navigator.push(&Route::Inventories);
                        Ok(())
                    }
                }
            });
            confirm.set(Some(request));
        })
    };

    let page_title = inventory
        .as_ref()
        .map(|i| i.name.clone())
        .unwrap_or_else(|| "Inventory".to_string());

    html! {
        <AppLayout title={page_title}>
            <div data-testid="inventory-detail">
                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }

                if *loading {
                    <Skeleton outline={Outline::Table} label="Loading inventory..." />
                } else if let Some(ref inv) = *inventory {
                    { render_inventory_detail_body(inv, &on_toggle_item, &on_delete) }
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

fn show_checked(inventory: &Edited<Option<InventoryDto>>, item_id: &str, checked: bool) {
    let item_id = item_id.to_string();
    inventory.edit(move |inventory| {
        if let Some(inventory) = inventory {
            set_inventory_item_checked(&mut inventory.content, &item_id, checked);
        }
    });
}

fn render_inventory_detail_body(
    inv: &InventoryDto,
    on_toggle_item: &Callback<(String, bool)>,
    on_delete: &Callback<MouseEvent>,
) -> Html {
    let total: u64 = inv.content.iter().map(|c| c.total_items).sum();
    let checked: u64 = inv.content.iter().map(|c| c.total_checked_items).sum();
    html! {
        <>
            <div class="page-header">
                <div>
                    <h1 data-testid="inventory-name">{ &inv.name }</h1>
                    <span data-testid="inventory-progress">
                        { format!("{checked} / {total} items checked") }
                    </span>
                </div>
                <div class="page-actions">
                    <Link<Route> to={Route::Inventories} classes="btn btn-secondary">
                        {"All Inventories"}
                    </Link<Route>>
                    <button
                        type="button"
                        class="btn btn-danger"
                        data-testid="delete-inventory-btn"
                        onclick={on_delete.clone()}
                    >
                        {"Delete"}
                    </button>
                </div>
            </div>

            if inv.content.is_empty() {
                <Empty title="This inventory snapshot has no collections." />
            } else {
                { for inv.content.iter().map(|col| render_collection_snapshot(col, on_toggle_item)) }
            }
        </>
    }
}

fn render_collection_snapshot(
    col: &InventoryCollectionSnapshot,
    on_toggle: &Callback<(String, bool)>,
) -> Html {
    html! {
        <div class="card" style="margin-bottom: 1rem;" data-testid="inventory-collection-node">
            <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:0.5rem;">
                <h2>{ &col.title }</h2>
                <span>{ format!("{} / {}", col.total_checked_items, col.total_items) }</span>
            </div>

            if !col.items.is_empty() {
                <ul style="list-style:none;padding:0;margin:0;display:flex;flex-direction:column;gap:0.4rem;">
                    { for col.items.iter().map(|item| {
                        let item_id = item.id.clone();
                        let on_toggle = on_toggle.clone();
                        html! {
                            <li>
                                <label style="display:flex;align-items:center;gap:0.5rem;">
                                    <input
                                        type="checkbox"
                                        data-testid="inventory-item-checkbox"
                                        checked={item.checked}
                                        onchange={Callback::from(move |e: Event| {
                                            let input: HtmlInputElement = e.target_unchecked_into();
                                            on_toggle.emit((item_id.clone(), input.checked()));
                                        })}
                                    />
                                    <span>{ &item.name }</span>
                                </label>
                            </li>
                        }
                    }) }
                </ul>
            }

            if !col.children.is_empty() {
                <div style="margin-left:1rem;margin-top:0.75rem;">
                    { for col.children.iter().map(|child| render_collection_snapshot(child, on_toggle)) }
                </div>
            }
        </div>
    }
}
