use js_sys::wasm_bindgen::JsCast;
use koillection_shared::DatumType;
use web_sys::{Element, HtmlElement};
use yew::prelude::*;

use crate::api;
use crate::components::page_task::spawn_page_task;
use crate::components::states::{Message, MessageKind};
use crate::logic::columns::{move_column, selectable_columns, toggle_column, unique_columns};
use crate::logic::display_settings::ListOptions;

/// The list that the options belong to.
#[derive(Debug, Clone, PartialEq)]
pub enum OptionsOf {
    RootCollections,
    /// With the id of the parent collection
    Subcollections(String),
    /// With the id of the collection
    Items(String),
    SearchResults,
}

#[derive(Properties, PartialEq)]
pub struct ListOptionsFieldsProps {
    pub title: &'static str,
    pub list: OptionsOf,
    pub options: UseStateHandle<ListOptions>,
}

type Switch = (&'static str, fn(&mut ListOptions) -> &mut bool);

const VISIBILITY: Switch = ("Show visibility", |o| &mut o.show_visibility);
const ACTIONS: Switch = ("Show actions", |o| &mut o.show_actions);
const CHILDREN: Switch = ("Show number of collections", |o| {
    &mut o.show_number_of_children
});
const ITEMS: Switch = ("Show number of items", |o| &mut o.show_number_of_items);
const QUANTITIES: Switch = ("Show item quantities", |o| &mut o.show_item_quantities);

/// The part of a display settings form with the switches and the columns of the table.
#[function_component(ListOptionsFields)]
pub fn list_options_fields(props: &ListOptionsFieldsProps) -> Html {
    let options = &props.options;
    let switches: &[Switch] = match props.list {
        OptionsOf::Items(_) | OptionsOf::SearchResults => &[VISIBILITY, ACTIONS, QUANTITIES],
        _ => &[VISIBILITY, ACTIONS, CHILDREN, ITEMS],
    };
    html! {
        <fieldset class="list-options">
            <legend>{ props.title }</legend>
            { for switches.iter().map(|&(label, field)| {
                let checked = *field(&mut (**options).clone());
                let onchange = {
                    let options = options.clone();
                    Callback::from(move |_: Event| {
                        let mut changed = (*options).clone();
                        *field(&mut changed) = !checked;
                        options.set(changed);
                    })
                };
                html! {
                    <label><input type="checkbox" {checked} {onchange} />{ label }</label>
                }
            }) }
            <ColumnPicker list={props.list.clone()} options={options.clone()} />
        </fieldset>
    }
}

#[derive(Properties, PartialEq)]
struct ColumnPickerProps {
    list: OptionsOf,
    options: UseStateHandle<ListOptions>,
}

/// Checkboxes for the columns, and buttons that move the chosen ones up and down.
#[function_component(ColumnPicker)]
fn column_picker(props: &ColumnPickerProps) -> Html {
    let options = &props.options;
    let chosen = &options.columns;
    // With the names that were chosen at first, so that they can be chosen again
    let available = use_state(|| chosen.clone());
    let error = use_state(|| None::<String>);
    let list_ref = use_node_ref();
    // Name of a column and the control in its row that gets the focus after the next change
    let focus = use_mut_ref(|| None::<(String, &'static str)>);

    {
        let available = available.clone();
        let error = error.clone();
        use_effect_with(props.list.clone(), move |list| {
            let list = list.clone();
            spawn_page_task(async move {
                let result = match &list {
                    OptionsOf::RootCollections => api::fetch_root_available_columns().await,
                    OptionsOf::Subcollections(id) => {
                        api::fetch_children_available_columns(id).await
                    }
                    OptionsOf::Items(id) => api::fetch_items_available_columns(id).await,
                    OptionsOf::SearchResults => {
                        api::fetch_datum_label_options().await.map(|fields| {
                            let names: Vec<String> = fields
                                .into_iter()
                                .filter(|field| {
                                    DatumType::AVAILABLE_AS_COLUMN
                                        .contains(&field.datum_type.as_str())
                                })
                                .map(|field| field.label)
                                .collect();
                            unique_columns(&names)
                        })
                    }
                };
                match result {
                    Ok(names) => available.set(selectable_columns(&names, &available)),
                    Err(err) => error.set(Some(err)),
                }
            })
        });
    }

    let names = selectable_columns(chosen, &available);
    {
        // Rows that move lose the focus, but the next key press should reach the same column
        let focus = focus.clone();
        let list_ref = list_ref.clone();
        let names = names.clone();
        use_effect_with(chosen.clone(), move |_| {
            let control = focus.take().and_then(|(name, control)| {
                let row = names.iter().position(|n| *n == name)? + 1;
                let list = list_ref.cast::<Element>()?;
                let selector = format!("li:nth-child({row}) {control}");
                list.query_selector(&selector).ok()??.dyn_into().ok()
            });
            if let Some(control) = control {
                let _ = HtmlElement::focus(&control);
            }
        });
    }

    let on_change = {
        let options = options.clone();
        let focus = focus.clone();
        move |name: &str, control: &'static str, columns: Vec<String>| {
            focus.replace(Some((name.to_string(), control)));
            options.set(ListOptions {
                columns,
                ..(*options).clone()
            });
        }
    };

    html! {
        <>
            <p>{"Table columns"}</p>
            if let Some(err) = &*error {
                <Message kind={MessageKind::Error}>
                    { format!("The list of columns could not be loaded: {err}") }
                </Message>
            } else if names.is_empty() {
                <p class="text-muted">{"No entry has fields yet."}</p>
            }
            <ul ref={list_ref} data-testid="column-picker">
                { for names.iter().map(|name| {
                    let place = chosen.iter().position(|c| c == name);
                    let onchange = {
                        let (on_change, name, chosen) = (on_change.clone(), name.clone(), chosen.clone());
                        Callback::from(move |_: Event| {
                            on_change(&name, "input", toggle_column(&chosen, &name));
                        })
                    };
                    let move_button = |up: bool, disabled: bool| {
                        let (on_change, moved, chosen) = (on_change.clone(), name.clone(), chosen.clone());
                        let onclick = Callback::from(move |_: MouseEvent| {
                            let columns = move_column(&chosen, &moved, up);
                            // The button for the same direction is disabled at the end of the list
                            let at_end = if up { columns.first() } else { columns.last() };
                            let up_next = up != (at_end == Some(&moved));
                            on_change(&moved, if up_next { ".move-up" } else { ".move-down" }, columns);
                        });
                        let (class, arrow, word) =
                            if up { ("move-up", "↑", "up") } else { ("move-down", "↓", "down") };
                        html! {
                            <button
                                type="button"
                                class={classes!("btn", "btn-secondary", "btn-sm", class)}
                                aria-label={format!("Move {name} {word}")}
                                {disabled}
                                {onclick}
                            >
                                { arrow }
                            </button>
                        }
                    };
                    html! {
                        <li key={name.clone()}>
                            <label>
                                <input type="checkbox" checked={place.is_some()} {onchange} />
                                { name }
                            </label>
                            if let Some(place) = place {
                                { move_button(true, place == 0) }
                                { move_button(false, place + 1 == chosen.len()) }
                            }
                        </li>
                    }
                }) }
            </ul>
        </>
    }
}
