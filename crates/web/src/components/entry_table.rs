use koillection_shared::{CollectionCountersDto, CollectionDto, ColumnValueDto, ItemDto};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::components::datum_display::view_field_value;
use crate::formats::use_formats;
use crate::logic::display_settings::ListOptions;
use crate::router::Route;

/// An item or a collection as a row of an [`EntryTable`].
#[derive(Clone, PartialEq)]
pub struct EntryRow {
    pub id: String,
    pub name: String,
    pub route: Route,
    pub edit_route: Route,
    /// `None` for collections
    pub quantity: Option<i32>,
    pub visibility: String,
    /// `None` for items
    pub counters: Option<CollectionCountersDto>,
    pub values: Vec<ColumnValueDto>,
}

impl EntryRow {
    pub fn item(item: &ItemDto, route: Route) -> Self {
        Self {
            id: item.id.clone(),
            name: item.name.clone(),
            route,
            edit_route: Route::ItemEdit {
                id: item.id.clone(),
            },
            quantity: Some(item.quantity),
            visibility: item.final_visibility.clone(),
            counters: None,
            values: item.column_values.clone().unwrap_or_default(),
        }
    }

    pub fn collection(collection: &CollectionDto, route: Route) -> Self {
        Self {
            id: collection.id.clone(),
            name: collection.title.clone(),
            route,
            edit_route: Route::CollectionEdit {
                id: collection.id.clone(),
            },
            quantity: None,
            visibility: collection.final_visibility.clone(),
            counters: collection.counters,
            values: collection.column_values.clone().unwrap_or_default(),
        }
    }
}

#[derive(Properties, PartialEq)]
pub struct EntryTableProps {
    pub name_heading: &'static str,
    pub test_id: &'static str,
    /// Prefix of the test ids of the rows
    pub row_test_id: &'static str,
    pub options: ListOptions,
    pub rows: Vec<EntryRow>,
    /// Asks whether to delete a row. Without it, the table is for visitors, who see neither
    /// numbers nor the visibility nor actions.
    #[prop_or_default]
    pub on_delete: Option<Callback<EntryRow>>,
}

/// The list mode of items and collections, with the columns that the user has chosen.
#[function_component(EntryTable)]
pub fn entry_table(props: &EntryTableProps) -> Html {
    let formats = use_formats();
    let options = &props.options;
    let has_quantities =
        options.show_item_quantities && props.rows.iter().any(|row| row.quantity.is_some());
    let show_visibility = options.show_visibility && props.on_delete.is_some();
    let on_delete = props.on_delete.as_ref().filter(|_| options.show_actions);

    let has_counters =
        props.on_delete.is_some() && props.rows.iter().any(|row| row.counters.is_some());
    let show_children = has_counters && options.show_number_of_children;
    let show_items = has_counters && options.show_number_of_items;

    html! {
        <div class="table-scroll">
            <table class="entity-table" data-testid={props.test_id}>
                <thead>
                    <tr>
                        <th>{ props.name_heading }</th>
                        if has_quantities {
                            <th>{"Quantity"}</th>
                        }
                        { for options.columns.iter().map(|name| html! { <th>{ name }</th> }) }
                        if show_children {
                            <th>{"Collections"}</th>
                        }
                        if show_items {
                            <th>{"Items"}</th>
                        }
                        if show_visibility {
                            <th>{"Visibility"}</th>
                        }
                        if on_delete.is_some() {
                            <th>{"Actions"}</th>
                        }
                    </tr>
                </thead>
                <tbody>
                    { for props.rows.iter().map(|row| html! {
                        <tr key={row.id.clone()} data-testid={format!("{}-{}", props.row_test_id, row.id)}>
                            <td>
                                <Link<Route> to={row.route.clone()}>{ &row.name }</Link<Route>>
                            </td>
                            if has_quantities {
                                <td>{ row.quantity }</td>
                            }
                            { for options.columns.iter().map(|name| {
                                let value = row.values.iter().find(|value| value.label == *name);
                                html! {
                                    <td>
                                        { value.map(|value| view_field_value(&value.into(), &formats)) }
                                    </td>
                                }
                            }) }
                            if show_children {
                                <td>{ row.counters.map(|c| c.collections) }</td>
                            }
                            if show_items {
                                <td>{ row.counters.map(|c| c.items) }</td>
                            }
                            if show_visibility {
                                <td>
                                    <span class={format!("badge badge-{}", row.visibility)}>
                                        { &row.visibility }
                                    </span>
                                </td>
                            }
                            if let Some(on_delete) = on_delete {
                                <td>{ view_actions(row, on_delete) }</td>
                            }
                        </tr>
                    }) }
                </tbody>
            </table>
        </div>
    }
}

fn view_actions(row: &EntryRow, on_delete: &Callback<EntryRow>) -> Html {
    let onclick = {
        let row = row.clone();
        on_delete.reform(move |_: MouseEvent| row.clone())
    };
    html! {
        <div class="table-actions">
            <Link<Route> to={row.edit_route.clone()} classes="btn btn-secondary btn-sm">
                <span aria-label={format!("Edit {}", row.name)}>{"Edit"}</span>
            </Link<Route>>
            <button
                type="button"
                class="btn btn-danger btn-sm"
                aria-label={format!("Delete {}", row.name)}
                {onclick}
            >
                {"Delete"}
            </button>
        </div>
    }
}
