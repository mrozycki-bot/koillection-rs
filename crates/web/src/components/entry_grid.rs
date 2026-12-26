//! Items and collections as pictures with their names.

use koillection_shared::{CollectionDto, ColumnValueDto, ItemDto};
use yew::prelude::*;

use super::datum_display::view_short_value;
use super::entry_table::EntryRow;
use super::icon::Icon;
use super::marks::view_visibility_icon;
use super::nav_link::NavLink;
use crate::formats::Formats;
use crate::i18n::Counted;
use crate::logic::display_settings::ListOptions;
use crate::router::Route;

/// So many of the chosen columns are shown below the name of an item.
pub const GRID_COLUMNS: usize = 2;

/// The picture of an entry, or the first letter of its name. The name must be next to it.
///
/// `colour` is what the letter stands on, as hexadecimal digits.
pub fn view_cover(image: Option<&str>, name: &str, colour: Option<&str>) -> Html {
    html! {
        <span class="cv">
            if let Some(image) = image {
                <img loading="lazy" src={format!("/{image}")} alt="" />
            } else {
                <span
                    class="none"
                    style={colour.map(|colour| format!("background: #{colour}"))}
                    data-letter={name.chars().next().unwrap_or('?').to_uppercase().to_string()}
                />
            }
        </span>
    }
}

pub fn view_item_cover(item: &ItemDto) -> Html {
    let image = item.image_small_thumbnail.as_deref();
    view_cover(image.or(item.image.as_deref()), &item.name, None)
}

pub fn view_lent_mark() -> Html {
    html! { <span class="st wait">{ Icon::Swap }{"Lent"}</span> }
}

/// Collections as round covers.
pub fn view_collection_grid(
    collections: &[CollectionDto],
    options: &ListOptions,
    formats: &Formats,
) -> Html {
    html! {
            <div class="rounds" data-testid="collections-grid">
                { for collections.iter().map(|col| {
                    let items = col.counters.filter(|_| options.show_number_of_items);
                    html! {
                        <NavLink
                            key={col.id.clone()}
                            to={Route::CollectionDetail { id: col.id.clone() }}
                            test_id={format!("collection-card-{}", col.id)}
                        >
                            { view_cover(col.image.as_deref(), &col.title, Some(&col.color)) }
                            <b title={col.title.clone()}>{ &col.title }</b>
                            <small>
                                if let Some(counters) = items {
                                    <span>{ formats.count(Counted::Items, counters.items) }</span>
                                }
                                if options.show_visibility {
    { view_visibility_icon(&col.final_visibility) }
    }
                            </small>
                        </NavLink>
                    }
                }) }
            </div>
        }
}

/// Entries as round covers, with the number of items if `rows` have it.
pub fn view_round_grid(
    rows: &[EntryRow],
    show_visibility: bool,
    test_id: &'static str,
    card_test_id: &'static str,
    formats: &Formats,
) -> Html {
    html! {
        <div class="rounds" data-testid={test_id}>
            { for rows.iter().map(|row| html! {
                <NavLink key={row.id.clone()} to={row.route.clone()} test_id={card_test_id}>
                    { view_cover(row.image.as_deref(), &row.name, row.color.as_deref()) }
                    <b title={row.name.clone()}>{ &row.name }</b>
                    if show_visibility || row.counters.is_some() {
                        <small>
                            if let Some(counters) = row.counters {
                                <span>{ formats.count(Counted::Items, counters.items) }</span>
                            }
                            if show_visibility {
                                { view_visibility_icon(&row.visibility) }
                            }
                        </small>
                    }
                </NavLink>
            }) }
        </div>
    }
}

/// Items as tiles.
///
/// `show_names` is a setting of the user. An item without a picture always shows its name, because
/// nothing else would tell which one it is.
pub fn view_item_grid(
    items: &[ItemDto],
    options: &ListOptions,
    show_names: bool,
    route: impl Fn(String) -> Route,
    formats: &Formats,
) -> Html {
    html! {
            <div class="items" data-testid="items-grid">
                { for items.iter().map(|item| {
                    let has_picture = item.image.is_some() || item.image_small_thumbnail.is_some();
                    let hides_name = has_picture && !show_names;
                    html! {
                        <NavLink
                            key={item.id.clone()}
                            to={route(item.id.clone())}
                            test_id={format!("item-card-{}", item.id)}
                        >
                            { view_item_cover(item) }
                            <b class={hides_name.then_some("sr")} title={item.name.clone()}>
                                { &item.name }
                            </b>
                            <small>
                                { for grid_values(item, &options.columns)
                                    .map(|value| view_short_value(value, formats)) }
                                if options.show_item_quantities && item.quantity > 1 {
                                    <span>{ formats.count(Counted::Copies, item.quantity.into()) }</span>
                                }
                                if item.lent == Some(true) {
                                    { view_lent_mark() }
                                }
                                if options.show_visibility {
    { view_visibility_icon(&item.final_visibility) }
    }
                            </small>
                        </NavLink>
                    }
                }) }
            </div>
        }
}

/// The values of the first columns, without fields that the item does not have.
pub fn grid_values<'a>(
    item: &'a ItemDto,
    columns: &'a [String],
) -> impl Iterator<Item = &'a ColumnValueDto> {
    let values = item.column_values.as_deref().unwrap_or_default();
    columns
        .iter()
        .take(GRID_COLUMNS)
        .filter_map(|column| values.iter().find(|value| value.label == *column))
}
