use std::collections::HashSet;

use koillection_shared::{CollectionDto, InventoryCreateRequest};
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind};
use crate::components::field::{view_form_buttons, TextField};
use crate::components::form::{Form, SaveError};
use crate::components::form_state::{use_load, use_page_open};
use crate::components::layout::AppLayout;
use crate::components::page_head::PageHead;
use crate::logic::inventory::CollectionTree;
use crate::router::Route;

#[function_component(InventoryFormPage)]
pub fn inventory_form_page() -> Html {
    let loader = use_load(api::fetch_all_collections);
    html! {
        <AppLayout title="Start inventory">
            { loader.view(|collections| html! {
                <>
                    <PageHead title="Start inventory" />
                    <InventoryForm collections={(*collections).clone()} />
                </>
            }) }
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct InventoryFormProps {
    collections: Vec<CollectionDto>,
}

#[function_component(InventoryForm)]
fn inventory_form(props: &InventoryFormProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let name = use_state(String::new);
    let chosen = use_state(|| CollectionTree::new(&props.collections).all());
    let error = use_state(|| None::<String>);
    let submitting = use_state(|| false);
    let is_all = chosen.len() == props.collections.len();

    let on_submit = {
        let name = name.clone();
        let chosen = chosen.clone();
        let error = error.clone();
        let submitting = submitting.clone();
        let navigator = navigator.clone();
        Callback::from(move |()| {
            let name = name.trim().to_string();
            if name.is_empty() {
                error.set(Some("Enter a name.".to_string()));
                return;
            }
            // The server would take an empty list for all collections
            if chosen.is_empty() && !is_all {
                error.set(Some("Choose at least one collection.".to_string()));
                return;
            }
            let request = InventoryCreateRequest {
                name,
                collection_ids: if is_all {
                    vec!["all".to_string()]
                } else {
                    chosen.iter().cloned().collect()
                },
            };
            submitting.set(true);
            error.set(None);
            let error = error.clone();
            let submitting = submitting.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();
            spawn_local(async move {
                match api::create_inventory(&request).await {
                    Ok(created) if page_open.get() => {
                        navigator.push(&Route::InventoryDetail { id: created.id });
                    }
                    Ok(_) => {}
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };
    let on_toggle = {
        let chosen = chosen.clone();
        let collections = props.collections.clone();
        Callback::from(move |(id, checked): (Option<String>, bool)| {
            let tree = CollectionTree::new(&collections);
            chosen.set(match id {
                Some(id) => tree.toggled(&chosen, &id, checked),
                None if checked => tree.all(),
                None => HashSet::new(),
            });
        })
    };
    let on_cancel = Callback::from(move |_: MouseEvent| navigator.push(&Route::Inventories));

    html! {
        <>
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="inventory-form-error" />
            }
            <Form onsubmit={on_submit} test_id="inventory-form">
                <TextField
                    id="inventory-name"
                    label="Name"
                    required=true
                    value={(*name).clone()}
                    oninput={Callback::from(move |text| name.set(text))}
                    test_id="inventory-name-input"
                />
                <fieldset class="tree">
                    <legend>{"Collections to check"}</legend>
                    <ul>
                        <li>
                            { view_choice("All collections", is_all, on_toggle.reform(|on| (None, on)), "inventory-select-all") }
                        </li>
                        { view_level(&CollectionTree::new(&props.collections), None, &chosen, &on_toggle) }
                    </ul>
                </fieldset>
                { view_form_buttons(
                    html! {
                        <Button
                            kind={ButtonKind::Main}
                            submit=true
                            busy={*submitting}
                            test_id="inventory-submit"
                        >
                            { if *submitting { "Starting..." } else { "Start inventory" } }
                        </Button>
                    },
                    on_cancel,
                    false,
                ) }
            </Form>
        </>
    }
}

fn view_choice(
    name: &str,
    checked: bool,
    on_toggle: Callback<bool>,
    test_id: &'static str,
) -> Html {
    let onchange =
        on_toggle.reform(|e: Event| e.target_unchecked_into::<HtmlInputElement>().checked());
    html! {
        <label class="ck">
            <input type="checkbox" {checked} {onchange} data-testid={test_id} />
            <span>{ name }</span>
        </label>
    }
}

/// The collections below `parent` with everything below them.
fn view_level(
    tree: &CollectionTree,
    parent: Option<&str>,
    chosen: &HashSet<String>,
    on_toggle: &Callback<(Option<String>, bool)>,
) -> Html {
    tree.children(parent)
        .iter()
        .map(|collection| {
            let id = collection.id.clone();
            let below = view_level(tree, Some(&collection.id), chosen, on_toggle);
            html! {
                <li key={id.clone()}>
                    { view_choice(
                        &collection.title,
                        chosen.contains(&id),
                        on_toggle.reform(move |on| (Some(id.clone()), on)),
                        "inventory-collection",
                    ) }
                    if !tree.children(Some(&collection.id)).is_empty() {
                        <ul>{ below }</ul>
                    }
                </li>
            }
        })
        .collect()
}
