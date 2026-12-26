use std::collections::HashSet;
use std::rc::Rc;

use gloo_events::{EventListener, EventListenerOptions};
use koillection_shared::{
    AlbumDto, CollectionCountersDto, CollectionDto, ColumnValueDto, Feature, ItemDto, WishlistDto,
};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, KeyboardEvent, ScrollIntoViewOptions, ScrollLogicalPosition};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::components::datum_display::view_cell;
use crate::components::entry_grid::{view_cover, view_lent_mark};
use crate::components::features::use_feature;
use crate::components::icon::Icon;
use crate::components::item_panel::ItemPanel;
use crate::components::lend_dialog::{LendDialog, ToLend};
use crate::components::marks::{view_visibility, view_visibility_icon};
use crate::components::media_query::use_media_query;
use crate::components::menu::Menu;
use crate::components::nav_link::NavLink;
use crate::formats::use_formats;
use crate::logic::display_settings::ListOptions;
use crate::logic::format::format_count;
use crate::logic::paging::Entry;
use crate::logic::table_sort::TableSort;
use crate::router::Route;

/// Columns that a phone shows below the name.
const PHONE_COLUMNS: usize = 2;
/// From here on there is room for the panel. The same width is in `components.css`.
const PANEL_QUERY: &str = "(min-width: 1320px)";

/// An item, a collection, a wishlist or an album as a row of an [`EntryTable`].
#[derive(Clone, PartialEq)]
pub struct EntryRow {
    pub id: String,
    pub name: String,
    pub image: Option<String>,
    pub route: Route,
    pub edit_route: Route,
    /// Only items have one
    pub quantity: Option<i32>,
    pub lent: bool,
    pub visibility: String,
    /// `None` for items
    pub color: Option<String>,
    pub counters: Option<CollectionCountersDto>,
    pub values: Vec<ColumnValueDto>,
}

impl EntryRow {
    pub fn item(item: &ItemDto, route: Route) -> Self {
        Self {
            id: item.id.clone(),
            name: item.name.clone(),
            image: item
                .image_small_thumbnail
                .clone()
                .or_else(|| item.image.clone()),
            route,
            edit_route: Route::ItemEdit {
                id: item.id.clone(),
            },
            quantity: Some(item.quantity),
            lent: item.lent == Some(true),
            visibility: item.final_visibility.clone(),
            color: None,
            counters: None,
            values: item.column_values.clone().unwrap_or_default(),
        }
    }

    pub fn collection(collection: &CollectionDto, route: Route) -> Self {
        Self {
            id: collection.id.clone(),
            name: collection.title.clone(),
            image: collection.image.clone(),
            route,
            edit_route: Route::CollectionEdit {
                id: collection.id.clone(),
            },
            quantity: None,
            lent: false,
            visibility: collection.final_visibility.clone(),
            color: Some(collection.color.clone()),
            counters: collection.counters,
            values: collection.column_values.clone().unwrap_or_default(),
        }
    }

    pub fn wishlist(wishlist: &WishlistDto, route: Route) -> Self {
        let id = || wishlist.id.clone();
        Self {
            id: id(),
            name: wishlist.name.clone(),
            image: wishlist.image.clone(),
            route,
            edit_route: Route::WishlistEdit { id: id() },
            quantity: None,
            lent: false,
            visibility: wishlist.final_visibility.clone(),
            color: Some(wishlist.color.clone()),
            counters: None,
            values: Vec::new(),
        }
    }

    pub fn album(album: &AlbumDto, route: Route) -> Self {
        let id = || album.id.clone();
        Self {
            id: id(),
            name: album.title.clone(),
            image: album.image.clone(),
            route,
            edit_route: Route::AlbumEdit { id: id() },
            quantity: None,
            lent: false,
            visibility: album.final_visibility.clone(),
            color: Some(album.color.clone()),
            counters: None,
            values: Vec::new(),
        }
    }

    fn value(&self, column: &str) -> Option<&ColumnValueDto> {
        self.values.iter().find(|value| value.label == column)
    }
}

impl Entry for EntryRow {
    fn id(&self) -> &str {
        &self.id
    }
}

/// A shared [`EntryRow`]. Comparing two of them is quick, so that a long table can be drawn again.
#[derive(Clone)]
struct SharedRow(Rc<EntryRow>);

impl PartialEq for SharedRow {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

#[derive(PartialEq, Eq)]
struct Column {
    name: String,
    /// Numbers and prices stand at the right.
    right: bool,
    /// Whether the value alone does not say what it is, where there are no headings.
    needs_label: bool,
}

/// What a table shows besides the names.
#[derive(PartialEq, Eq)]
struct Columns {
    /// Those that the user has chosen
    chosen: Vec<Column>,
    items: bool,
    quantities: bool,
    children: bool,
    contents: bool,
    /// The visibility as a word, for collections. Items have an icon next to the name.
    visibility: bool,
    marks: bool,
    lend: bool,
}

#[derive(Properties, PartialEq)]
pub struct EntryTableProps {
    pub test_id: &'static str,
    /// Prefix of the test ids of the rows
    pub row_test_id: &'static str,
    pub options: ListOptions,
    pub rows: Vec<EntryRow>,
    /// Asks whether to delete a row. Without it, the table is for visitors, who see neither
    /// numbers nor marks nor actions.
    #[prop_or_default]
    pub on_delete: Option<Callback<EntryRow>>,
    /// The order of the rows, for lists that can be sorted with their headings.
    #[prop_or_default]
    pub sort: Option<TableSort>,
    #[prop_or_default]
    pub on_sort: Callback<TableSort>,
    /// Selects rows and shows the selected item in a panel, if the window is wide enough.
    #[prop_or_default]
    pub panel: bool,
}

/// The list mode of items and collections, with the columns that the user has chosen.
#[function_component(EntryTable)]
pub fn entry_table(props: &EntryTableProps) -> Html {
    let can_lend = use_feature(Feature::Loans);
    let has_panel = use_media_query(PANEL_QUERY) && props.panel;
    let selected = use_state(|| None::<String>);
    let table_ref = use_node_ref();
    let to_lend = use_state(|| None::<ToLend>);
    // Items that were lent here, after the rows were loaded
    let lent = use_state(HashSet::<String>::new);

    let rows = use_memo((props.rows.clone(), (*lent).clone()), |(rows, lent)| {
        let share = |row: &EntryRow| {
            let mut row = row.clone();
            row.lent |= lent.contains(&row.id);
            SharedRow(Rc::new(row))
        };
        rows.iter().map(share).collect::<Vec<_>>()
    });
    let on_lend = {
        let to_lend = to_lend.clone();
        use_callback((), move |row: EntryRow, ()| {
            to_lend.set(Some(ToLend {
                id: row.id,
                name: row.name.into(),
            }));
        })
    };
    let on_lent = {
        let lent = lent.clone();
        Callback::from(move |id: String| {
            let mut all = (*lent).clone();
            all.insert(id);
            lent.set(all);
        })
    };
    let is_public = props.on_delete.is_none();
    let columns = use_memo(
        (rows.clone(), props.options.clone(), is_public, can_lend),
        |(rows, options, is_public, can_lend)| find_columns(rows, options, *is_public, *can_lend),
    );
    // Rows are not drawn again for a new callback, so they get one that calls the latest
    let latest_delete = use_mut_ref(|| None);
    latest_delete.replace(props.on_delete.clone());
    let on_delete = use_callback((), move |row: EntryRow, ()| {
        let latest = latest_delete.borrow().clone();
        if let Some(on_delete) = latest {
            on_delete.emit(row);
        }
    });
    let on_delete = (props.on_delete.is_some() && props.options.show_actions).then_some(on_delete);

    // The first row until the user has selected one, and again when that one is gone
    let chosen = selected.as_ref();
    let position = has_panel.then(|| {
        let find = |id: &String| rows.iter().position(|row| row.0.id == *id);
        chosen.and_then(find).unwrap_or(0)
    });
    let on_select = {
        let selected = selected.clone();
        use_callback((), move |id: String, ()| selected.set(Some(id)))
    };
    use_table_keys(position, &rows, &table_ref, on_select.clone());

    let heading = |label: &str, property: Option<&str>, class: Classes| {
        let Some(sort) = &props.sort else {
            return html! { <th {class}>{ label }</th> };
        };
        let direction = sort.direction_of(property);
        let next = sort.after_click(property);
        html! {
            <th {class} aria-sort={direction.map(|d| if d.is_ascending() { "ascending" } else { "descending" })}>
                <button type="button" onclick={props.on_sort.reform(move |_: MouseEvent| next.clone())}>
                    { label }
                    { for direction.map(|d| if d.is_ascending() { Icon::Up } else { Icon::Down }) }
                </button>
            </th>
        }
    };
    let number = || classes!("r");
    let round = (!columns.items).then_some("round");

    html! {
        <div class={classes!("split", has_panel.then_some("on"))}>
            <div>
                <div class="scroll">
                    <table ref={table_ref} class={classes!("entries", round)} data-testid={props.test_id}>
                        <thead>
                            <tr>
                                <th class="im"><span class="sr">{"Picture"}</span></th>
                                { heading("Name", None, classes!("nm")) }
                                { for columns.chosen.iter().map(|column| {
                                    let class = classes!(column.right.then_some("r"));
                                    heading(&column.name, Some(&column.name), class)
                                }) }
                                if columns.quantities {
                                    { heading("Quantity", Some(TableSort::QUANTITY), number()) }
                                }
                                if columns.contents {
                                    <th class="r">{"Items"}</th>
                                }
                                if columns.children {
                                    <th class="r">{"Subcollections"}</th>
                                }
                                if columns.visibility {
                                    <th>{"Visibility"}</th>
                                }
                                if on_delete.is_some() {
                                    <th class="ac"><span class="sr">{"Actions"}</span></th>
                                }
                            </tr>
                        </thead>
                        <tbody>
                            { for rows.iter().enumerate().map(|(i, row)| html! {
                                <TableRow
                                    key={row.0.id.clone()}
                                    row={row.clone()}
                                    columns={columns.clone()}
                                    test_id={props.row_test_id}
                                    selected={position.map(|selected| selected == i)}
                                    on_select={on_select.clone()}
                                    on_lend={on_lend.clone()}
                                    on_delete={on_delete.clone()}
                                />
                            }) }
                        </tbody>
                    </table>
                </div>
                if has_panel {
                    <p class="keys">
                        <span><kbd>{"↑"}</kbd>{" "}<kbd>{"↓"}</kbd>{" choose a row"}</span>
                        <span><kbd>{"Enter"}</kbd>{" open"}</span>
                        <span><kbd>{"/"}</kbd>{" search"}</span>
                    </p>
                }
            </div>
            if let Some(row) = position.and_then(|position| rows.get(position)) {
                <ItemPanel row={(*row.0).clone()} {on_lend} />
            }
            <LendDialog
                item={(*to_lend).clone()}
                on_close={Callback::from(move |()| to_lend.set(None))}
                {on_lent}
            />
        </div>
    }
}

fn find_columns(
    rows: &[SharedRow],
    options: &ListOptions,
    is_public: bool,
    can_lend: bool,
) -> Columns {
    let has_counters = !is_public && rows.iter().any(|row| row.0.counters.is_some());
    let items = rows.iter().any(|row| row.0.quantity.is_some());
    let marks = !is_public && options.show_visibility;
    let chosen = options.columns.iter().map(|name| {
        let datum_type = rows
            .iter()
            .find_map(|row| row.0.value(name))
            .map(|value| value.datum_type.as_str());
        Column {
            name: name.clone(),
            right: matches!(datum_type, Some("number" | "price")),
            needs_label: matches!(datum_type, Some("number" | "price" | "date" | "checkbox")),
        }
    });
    Columns {
        chosen: chosen.collect(),
        items,
        quantities: items && options.show_item_quantities,
        children: has_counters && options.show_number_of_children,
        contents: has_counters && options.show_number_of_items,
        visibility: marks && !items,
        marks,
        lend: can_lend && items,
    }
}

#[derive(Properties)]
struct TableRowProps {
    row: SharedRow,
    columns: Rc<Columns>,
    test_id: &'static str,
    /// `None` if a click opens the entry
    selected: Option<bool>,
    on_lend: Callback<EntryRow>,
    on_select: Callback<String>,
    on_delete: Option<Callback<EntryRow>>,
}

impl PartialEq for TableRowProps {
    /// Without the callbacks, which are always the same ones
    fn eq(&self, other: &Self) -> bool {
        self.selected == other.selected
            && self.on_delete.is_some() == other.on_delete.is_some()
            && self.row == other.row
            && self.columns == other.columns
    }
}

#[function_component(TableRow)]
fn table_row(props: &TableRowProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let formats = use_formats();
    let (row, columns) = (&*props.row.0, &*props.columns);

    let onclick = {
        let (id, route) = (row.id.clone(), row.route.clone());
        let selects = props.selected.is_some();
        let on_select = props.on_select.clone();
        Callback::from(move |e: MouseEvent| {
            let target = e.target_dyn_into::<Element>();
            let control = target.and_then(|t| t.closest("a, button, .menu").ok().flatten());
            if control.is_some() {
                return;
            }
            if selects {
                on_select.emit(id.clone());
            } else {
                navigator.push(&route);
            }
        })
    };
    let fills_phone = columns.chosen.len() < PHONE_COLUMNS;

    html! {
        <tr
            class="go"
            aria-current={(props.selected == Some(true)).then_some("true")}
            data-testid={format!("{}-{}", props.test_id, row.id)}
            {onclick}
        >
            <td class="im">{ view_cover(row.image.as_deref(), &row.name, row.color.as_deref()) }</td>
            <td class="nm" title={row.name.clone()}>
                <NavLink to={row.route.clone()}>{ &row.name }</NavLink>
                if columns.marks && columns.items {
                    { view_visibility_icon(&row.visibility) }
                }
                if row.lent {
                    { view_lent_mark() }
                }
            </td>
            { for columns.chosen.iter().enumerate().map(|(i, column)| {
                let class = classes!(
                    column.right.then_some("r"),
                    (i >= PHONE_COLUMNS).then_some("hx"),
                );
                let label = column.needs_label.then(|| column.name.clone());
                let value = row.value(&column.name);
                html! {
                    <td {class} data-label={label}>
                        { for value.map(|value| view_cell(&value.into(), &formats)) }
                    </td>
                }
            }) }
            if columns.quantities {
                <td class="r hx">{ row.quantity }</td>
            }
            if columns.contents {
                <td class={classes!("r", (!fills_phone).then_some("hx"))} data-label="Items">
                    { row.counters.map(|c| format_count(usize::try_from(c.items).unwrap_or(0))) }
                </td>
            }
            if columns.children {
                <td class="r hx">
                    { row.counters.map(|c| format_count(usize::try_from(c.collections).unwrap_or(0))) }
                </td>
            }
            if columns.visibility {
                <td class="hx">{ view_visibility(&row.visibility) }</td>
            }
            if let Some(on_delete) = &props.on_delete {
                <td class="ac">{ view_actions(row, columns, &props.on_lend, on_delete) }</td>
            }
        </tr>
    }
}

fn view_actions(
    row: &EntryRow,
    columns: &Columns,
    on_lend: &Callback<EntryRow>,
    on_delete: &Callback<EntryRow>,
) -> Html {
    let with_row = |callback: &Callback<EntryRow>| {
        let row = row.clone();
        callback.reform(move |_: MouseEvent| row.clone())
    };
    let label = html! {
        <>{ Icon::More }<span class="sr">{ format!("Actions for {}", row.name) }</span></>
    };
    let open_icon = if columns.items {
        Icon::Box
    } else {
        Icon::Folder
    };
    html! {
        <Menu {label} plain=true>
            <NavLink to={row.route.clone()}>{ open_icon }{"Open"}</NavLink>
            <NavLink to={row.edit_route.clone()}>{ Icon::Edit }{"Edit"}</NavLink>
            if columns.lend {
                <button type="button" onclick={with_row(on_lend)}>{ Icon::Swap }{"Lend"}</button>
            }
            <hr />
            <button type="button" class="red" onclick={with_row(on_delete)}>
                { Icon::Delete }{"Delete"}
            </button>
        </Menu>
    }
}

/// Up and down select a row, Enter opens it, and `/` goes to the search. Nothing happens while
/// something else needs these keys. The focus goes to the name in the selected row: a screen reader
/// then says it, and Tab goes on from there.
#[hook]
fn use_table_keys(
    position: Option<usize>,
    rows: &Rc<Vec<SharedRow>>,
    table: &NodeRef,
    on_select: Callback<String>,
) {
    let navigator = use_navigator().expect("Navigator must be available");
    let rows = rows.clone();
    let table = table.clone();
    // Without dependencies, so that the listener always knows the current rows
    use_effect(move || {
        let listener = position.map(|position| {
            let document = gloo_utils::document();
            let options = EventListenerOptions::enable_prevent_default();
            EventListener::new_with_options(&document, "keydown", options, move |event| {
                let Some(event) = event.dyn_ref::<KeyboardEvent>().filter(|e| is_free(e)) else {
                    return;
                };
                let position = focused_row(event).unwrap_or(position);
                let target = match event.key().as_str() {
                    "ArrowDown" => (position + 1).min(rows.len().saturating_sub(1)),
                    "ArrowUp" => position.saturating_sub(1),
                    "Enter" if !is_on(event, "a, button, summary") => {
                        if let Some(row) = rows.get(position) {
                            event.prevent_default();
                            navigator.push(&row.0.route);
                        }
                        return;
                    }
                    "/" => {
                        focus_search(event);
                        return;
                    }
                    _ => return,
                };
                event.prevent_default();
                if let Some(row) = rows.get(target) {
                    on_select.emit(row.0.id.clone());
                    show_row(&table, target);
                }
            })
        });
        move || drop(listener)
    });
}

fn is_on(event: &KeyboardEvent, selector: &str) -> bool {
    let target = event.target().and_then(|t| t.dyn_into::<Element>().ok());
    target.is_some_and(|target| matches!(target.closest(selector), Ok(Some(_))))
}

/// Whether no field, menu or dialog is in use and no other key is pressed.
fn is_free(event: &KeyboardEvent) -> bool {
    let has_modifier = event.ctrl_key() || event.alt_key() || event.meta_key();
    let in_field = is_on(
        event,
        "input, textarea, select, video, audio, [contenteditable]",
    );
    let is_open = gloo_utils::document()
        .query_selector("dialog[open], .menu-list")
        .is_ok_and(|open| open.is_some());
    !has_modifier && !in_field && !is_open && !event.default_prevented()
}

/// The position of the row that has the focus.
fn focused_row(event: &KeyboardEvent) -> Option<usize> {
    let target = event.target()?.dyn_into::<Element>().ok()?;
    let row = target.closest(".entries > tbody > tr").ok()??;
    let above = std::iter::successors(row.previous_element_sibling(), |row| {
        row.previous_element_sibling()
    });
    Some(above.count())
}

fn focus_search(event: &KeyboardEvent) {
    let field = gloo_utils::document().query_selector("[data-testid=topbar-search-input]");
    if let Some(field) = field
        .ok()
        .flatten()
        .and_then(|f| f.dyn_into::<HtmlElement>().ok())
    {
        event.prevent_default();
        let _ = field.focus();
    }
}

fn show_row(table: &NodeRef, position: usize) {
    let rows = table.cast::<Element>().and_then(|table| {
        table
            .query_selector(&format!("tbody > :nth-child({})", position + 1))
            .ok()
    });
    if let Some(row) = rows.flatten() {
        let options = ScrollIntoViewOptions::new();
        options.set_block(ScrollLogicalPosition::Nearest);
        row.scroll_into_view_with_scroll_into_view_options(&options);
        let name = row.query_selector(".nm > a").ok().flatten();
        if let Some(name) = name.and_then(|name| name.dyn_into::<HtmlElement>().ok()) {
            let _ = name.focus();
        }
    }
}
