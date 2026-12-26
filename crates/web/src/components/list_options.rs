//! The options of a list, for its display settings.

use std::collections::HashMap;
use std::rc::Rc;

use js_sys::wasm_bindgen::JsCast;
use koillection_shared::DatumType;
use web_sys::{Element, HtmlElement};
use yew::prelude::*;

use super::field::Checkbox;
use super::icon::Icon;
use super::states::{Message, MessageKind};
use crate::api;
use crate::components::page_task::spawn_page_task;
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

/// A setting that is on or off, with its label.
pub type OptionSwitch = (&'static str, fn(&mut ListOptions) -> &mut bool);

pub const VISIBILITY: OptionSwitch = ("Visibility", |o| &mut o.show_visibility);
pub const ACTIONS: OptionSwitch = ("Actions", |o| &mut o.show_actions);
pub const CHILDREN: OptionSwitch = ("Number of subcollections", |o| {
    &mut o.show_number_of_children
});
pub const ITEMS: OptionSwitch = ("Number of items", |o| &mut o.show_number_of_items);
pub const QUANTITIES: OptionSwitch = ("Quantities", |o| &mut o.show_item_quantities);

#[derive(Properties, PartialEq)]
pub struct ListOptionsFieldsProps {
    pub title: &'static str,
    pub list: OptionsOf,
    pub options: UseStateHandle<ListOptions>,
}

/// The part of the form of a search with the options of its results.
#[function_component(ListOptionsFields)]
pub fn list_options_fields(props: &ListOptionsFieldsProps) -> Html {
    let options = &props.options;
    let available = use_available_columns(props.list.clone(), &options.columns);
    html! {
        <fieldset class="list-options">
            <legend>{ props.title }</legend>
            { for [VISIBILITY, ACTIONS, QUANTITIES].iter().map(|&(label, field)| {
                let onchange = {
                    let options = options.clone();
                    Callback::from(move |on| {
                        let mut changed = (*options).clone();
                        *field(&mut changed) = on;
                        options.set(changed);
                    })
                };
                html! {
                    <Checkbox
                        label={format!("Show {}", label.to_lowercase())}
                        checked={*field(&mut (**options).clone())}
                        {onchange}
                    />
                }
            }) }
            <ColumnPicker
                chosen={options.columns.clone()}
                {available}
                onchange={{
                    let options = options.clone();
                    Callback::from(move |columns| {
                        options.set(ListOptions { columns, ..(*options).clone() });
                    })
                }}
            />
        </fieldset>
    }
}

/// The fields that a list can show as columns.
#[derive(Clone, PartialEq)]
pub struct AvailableColumns {
    /// First those that were chosen when the settings were opened, so that they can be chosen again.
    pub names: Vec<String>,
    /// Types of the fields, for sorting by them. Empty if they could not be loaded.
    pub types: Rc<HashMap<String, String>>,
    state: ColumnsState,
}

#[derive(Clone, PartialEq)]
enum ColumnsState {
    Loading,
    Ready,
    Failed(String),
}

#[hook]
pub fn use_available_columns(list: OptionsOf, chosen: &[String]) -> AvailableColumns {
    let available = use_state(|| AvailableColumns {
        names: chosen.to_vec(),
        types: Rc::default(),
        state: ColumnsState::Loading,
    });
    {
        let available = available.clone();
        use_effect_with(list, move |list| {
            let list = list.clone();
            spawn_page_task(async move {
                let names = match &list {
                    OptionsOf::RootCollections => Some(api::fetch_root_available_columns().await),
                    OptionsOf::Subcollections(id) => {
                        Some(api::fetch_children_available_columns(id).await)
                    }
                    OptionsOf::Items(id) => Some(api::fetch_items_available_columns(id).await),
                    OptionsOf::SearchResults => None,
                };
                // The types are needed only for sorting and for the results of a search
                let fields = match &list {
                    OptionsOf::Items(_) | OptionsOf::SearchResults => {
                        api::fetch_datum_label_options().await
                    }
                    _ => Ok(Vec::new()),
                };
                let names = names.unwrap_or_else(|| {
                    let fields = fields.clone()?.into_iter().filter(|field| {
                        DatumType::AVAILABLE_AS_COLUMN.contains(&field.datum_type.as_str())
                    });
                    Ok(unique_columns(
                        &fields.map(|field| field.label).collect::<Vec<_>>(),
                    ))
                });
                let types = fields.unwrap_or_default().into_iter();
                let types = types.map(|field| (field.label, field.datum_type)).collect();
                let (names, state) = match names {
                    Ok(names) => (names, ColumnsState::Ready),
                    Err(err) => (Vec::new(), ColumnsState::Failed(err)),
                };
                available.set(AvailableColumns {
                    names: selectable_columns(&available.names, &names),
                    types: Rc::new(types),
                    state,
                });
            })
        });
    }
    (*available).clone()
}

#[derive(Properties, PartialEq)]
pub struct ColumnPickerProps {
    pub chosen: Vec<String>,
    pub available: AvailableColumns,
    pub onchange: Callback<Vec<String>>,
}

/// Checkboxes for the columns, and buttons that move the chosen ones up and down.
#[function_component(ColumnPicker)]
pub fn column_picker(props: &ColumnPickerProps) -> Html {
    let chosen = &props.chosen;
    let list_ref = use_node_ref();
    // Name of a column and the control in its row that gets the focus after the next change
    let focus = use_mut_ref(|| None::<(String, &'static str)>);

    let names = selectable_columns(chosen, &props.available.names);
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
        let onchange = props.onchange.clone();
        let focus = focus.clone();
        move |name: &str, control: &'static str, columns: Vec<String>| {
            focus.replace(Some((name.to_string(), control)));
            onchange.emit(columns);
        }
    };

    html! {
        <>
            if let ColumnsState::Failed(err) = &props.available.state {
                <Message kind={MessageKind::Error}>
                    { format!("The list of columns could not be loaded: {err}") }
                </Message>
            } else if names.is_empty() && props.available.state == ColumnsState::Ready {
                <p class="help">{"No entry has fields yet."}</p>
            }
            <ul ref={list_ref} class="cols" data-testid="column-picker">
                { for names.iter().map(|name| {
                    let place = chosen.iter().position(|c| c == name);
                    let onchange = {
                        let (on_change, name, chosen) = (on_change.clone(), name.clone(), chosen.clone());
                        Callback::from(move |_: bool| {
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
                        let (class, icon, word) = if up {
                            ("move-up", Icon::Up, "up")
                        } else {
                            ("move-down", Icon::Down, "down")
                        };
                        html! {
                            <button
                                type="button"
                                {class}
                                aria-label={format!("Move {name} {word}")}
                                {disabled}
                                {onclick}
                            >
                                { Html::from(icon) }
                            </button>
                        }
                    };
                    html! {
                        <li key={name.clone()}>
                            <Checkbox label={name.clone()} checked={place.is_some()} {onchange} />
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
