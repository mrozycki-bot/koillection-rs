//! The public pages of a user. They have neither actions nor marks of what is private or lent.

use std::future::Future;
use std::rc::Rc;

use koillection_shared::{
    AlbumDto, BreadcrumbItem, CollectionDto, DisplayConfigurationDto, ItemDto,
    SharedAlbumDetailDto, SharedCollectionDetailDto, SharedHeadingsDto, SharedItemDetailDto,
    SharedProfileDto, SharedTagDetailDto, SharedWishlistDetailDto, WishlistDto,
};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{ButtonKind, LinkButton};
use crate::components::collection_totals::{view_count_facts, view_price_facts};
use crate::components::display_dialog::ModeSwitch;
use crate::components::entry_grid::{view_cover, view_item_grid, view_round_grid};
use crate::components::entry_table::EntryRow;
use crate::components::features::view_not_found;
use crate::components::form_state::{use_load, Loader};
use crate::components::item_links::ItemLinks;
use crate::components::name_filter::{use_name_filter, view_no_match};
use crate::components::page_head::{PageHead, SectionHead};
use crate::components::photo_grid::{period, PhotoGrid};
use crate::components::picture_viewer::FieldsWithPictures;
use crate::components::shared_layout::SharedLayout;
use crate::components::states::{Empty, LoadError, Outline, Skeleton};
use crate::components::tag_chips::TagChips;
use crate::formats::{use_formats, Formats};
use crate::i18n::Counted;
use crate::logic::display_settings::ListOptions;
use crate::logic::name_filter::filter_by_name;
use crate::navigation::{entry_crumbs, Crumb};
use crate::pages::collection_detail::render_items_list;
use crate::pages::collections::render_collections_list;
use crate::pages::item_detail::ItemBody;
use crate::pages::signatures::view_signatures;
use crate::pages::wishlist_detail::view_wish;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct SharedUsernameProps {
    pub username: String,
}

#[derive(Properties, PartialEq)]
pub struct SharedResourceProps {
    pub username: String,
    pub id: String,
}

#[derive(Properties, PartialEq)]
pub struct SharedTagItemProps {
    pub username: String,
    pub tag_id: String,
    pub item_id: String,
}

/// Loads the content of a page from its `address`, the user and the ids that it is for.
#[hook]
fn use_shared<A, T, F>(address: A, load: impl Fn(A) -> F + 'static) -> Loader<T>
where
    A: Clone + 'static,
    T: 'static,
    F: Future<Output = Result<T, String>> + 'static,
{
    use_load(move || load(address.clone()))
}

/// Shows `page` once it is loaded. A private entry gets the same answer as one that does not exist.
pub fn view_loaded<T>(
    loader: &Loader<T>,
    username: &str,
    outline: Outline,
    label: &'static str,
    page: impl FnOnce(Rc<T>) -> Html,
) -> Html {
    let view_error = |err: &str, on_retry: Callback<()>| {
        if err != "Not Found" {
            let text = format!("This page could not be loaded: {err}");
            return html! { <LoadError {text} {on_retry} /> };
        }
        view_shared_not_found(username)
    };
    loader.view_with(html! { <Skeleton {outline} {label} /> }, view_error, page)
}

pub fn view_shared_not_found(username: &str) -> Html {
    html! { <SharedNotFound username={username.to_string()} /> }
}

#[function_component(SharedNotFound)]
fn shared_not_found(props: &SharedUsernameProps) -> Html {
    let start = Route::SharedCollections {
        username: props.username.clone(),
    };
    let route = use_route::<Route>();
    let is_start = matches!(
        route,
        Some(Route::SharedProfile { .. } | Route::SharedCollections { .. })
    );
    let action = if is_start {
        Html::default()
    } else {
        html! {
            <LinkButton to={start} kind={ButtonKind::Main}>{"All collections"}</LinkButton>
        }
    };
    view_not_found(
        "shared-not-found",
        "It may have been deleted, or its owner keeps it private.",
        action,
    )
}

/// `what` are the entries that the owner does not show, e.g. `albums`.
fn view_none(what: &str) -> Html {
    html! {
        <Empty title={format!("No visible {what}")} text="The owner has not shared any yet." />
    }
}

/// The heading of a list that the owner has chosen.
fn chosen_label(label: &Option<String>) -> Option<String> {
    label.clone().filter(|label| !label.is_empty())
}

/// The headings of wishlists and albums. The page shows its list first and does not wait for them.
#[hook]
fn use_shared_headings(username: &str) -> SharedHeadingsDto {
    let headings = use_state(SharedHeadingsDto::default);
    {
        let headings = headings.clone();
        use_effect_with(username.to_string(), move |username| {
            let username = username.clone();
            spawn_local(async move {
                // The usual headings are good enough if this fails
                headings.set(
                    api::fetch_shared_headings(&username)
                        .await
                        .unwrap_or_default(),
                );
            });
        });
    }
    (*headings).clone()
}

fn collection_route(username: &str) -> impl Fn(String) -> Route + '_ {
    |id| Route::SharedCollectionDetail {
        username: username.to_string(),
        id,
    }
}

fn item_route(username: &str) -> impl Fn(String) -> Route + '_ {
    |id| Route::SharedItemDetail {
        username: username.to_string(),
        id,
    }
}

/// All collections, then those of `trail` except the current one.
fn collection_crumbs(
    username: &str,
    trail: &[BreadcrumbItem],
    current: Option<&str>,
) -> Vec<Crumb> {
    let first = Route::SharedCollections {
        username: username.to_string(),
    };
    let first = Crumb::page("nav.collections", first);
    entry_crumbs(first, trail, current, collection_route(username))
}

/// Collections in the way that their owner has chosen.
fn view_collections(
    collections: &[CollectionDto],
    config: &DisplayConfigurationDto,
    username: &str,
    formats: &Formats,
) -> Html {
    let options = ListOptions::from(config);
    let route = collection_route(username);
    if config.display_mode == "list" {
        return render_collections_list(collections, options, route, None);
    }
    let row = |collection: &CollectionDto| {
        let mut row = EntryRow::collection(collection, route(collection.id.clone()));
        row.counters = row.counters.filter(|_| options.show_number_of_items);
        row
    };
    let rows: Vec<EntryRow> = collections.iter().map(row).collect();
    let (grid, card) = ("collections-grid", "shared-collection-card");
    view_round_grid(&rows, false, grid, card, formats)
}

fn visitor_options(config: &DisplayConfigurationDto) -> ListOptions {
    ListOptions {
        show_visibility: false,
        ..config.into()
    }
}

fn view_items(items: &[ItemDto], route: impl Fn(String) -> Route, formats: &Formats) -> Html {
    view_item_grid(items, &ListOptions::default(), true, route, formats)
}

#[function_component(SharedProfilePage)]
pub fn shared_profile_page(props: &SharedUsernameProps) -> Html {
    let username = &props.username;
    let formats = use_formats();
    let filter = use_name_filter();
    let loader = use_shared(username.clone(), |username| async move {
        api::fetch_shared_profile(&username).await
    });

    let title = format!("Collections of {username}");
    let view = |profile: Rc<SharedProfileDto>| {
        let config = &profile.collections_display_configuration;
        let shown = filter_by_name(&profile.collections, |c| &c.title, filter.typed());
        let counts = [
            (Counted::Collections, profile.collections_count as i64),
            (Counted::Items, profile.items_count as i64),
        ];
        html! {
            <div data-testid="shared-profile-page">
                <PageHead
                    title={chosen_label(&config.label).unwrap_or_else(|| title.clone())}
                    facts={vec![view_count_facts(&counts, &formats)]}
                >
                    if profile.collections.len() > 1 {
                        { filter.view("Filter collections") }
                    }
                </PageHead>
                <section>
                    if profile.collections.is_empty() {
                        { view_none("collections") }
                    } else if shown.is_empty() {
                        { view_no_match() }
                    } else {
                        { view_collections(&shown, config, username, &formats) }
                    }
                </section>
            </div>
        }
    };

    html! {
        <SharedLayout username={username.clone()} title={title.clone()}>
            { view_loaded(&loader, username, Outline::Grid, "Loading collections...", view) }
        </SharedLayout>
    }
}

#[function_component(SharedCollectionDetailPage)]
pub fn shared_collection_detail_page(props: &SharedResourceProps) -> Html {
    let username = &props.username;
    let formats = use_formats();
    let filter = use_name_filter();
    // The settings of the owner decide until the visitor chooses something else
    let chosen_mode = use_state(|| None::<&'static str>);
    let address = (username.clone(), props.id.clone());
    let loader = use_shared(address, |(username, id)| async move {
        api::fetch_shared_collection(&username, &id).await
    });

    let view_head = |detail: &SharedCollectionDetailDto| {
        let collection = &detail.collection;
        let counters = &detail.totals.counters;
        let counts = [
            (Counted::Items, counters.items),
            (Counted::Subcollections, counters.collections),
        ];
        let mut facts = vec![view_count_facts(&counts, &formats)];
        if !detail.totals.prices.is_empty() {
            facts.push(view_price_facts(&detail.totals.prices, &formats));
        }
        let image = collection.image.as_deref();
        html! {
            <PageHead
                title={collection.title.clone()}
                title_test_id="shared-collection-title"
                cover={view_cover(image, &collection.title, Some(&collection.color))}
                {facts}
            >
                if detail.children.len() + detail.items.len() > 1 {
                    { filter.view("Filter this collection") }
                }
            </PageHead>
        }
    };
    let view = |detail: Rc<SharedCollectionDetailDto>| {
        let collection = &detail.collection;
        let children_config = &collection.children_display_configuration;
        let items_config = &collection.items_display_configuration;
        let children = filter_by_name(&detail.children, |c| &c.title, filter.typed());
        let items = filter_by_name(&detail.items, |i| &i.name, filter.typed());
        let items_heading =
            chosen_label(&items_config.label).unwrap_or_else(|| "Items".to_string());
        let mode = chosen_mode.unwrap_or(&items_config.display_mode);
        let on_mode = {
            let chosen_mode = chosen_mode.clone();
            Callback::from(move |mode| chosen_mode.set(Some(mode)))
        };
        let view_empty = || {
            if detail.children.is_empty() && detail.items.is_empty() {
                view_none("items")
            } else {
                view_no_match()
            }
        };
        html! {
            <div data-testid="shared-collection-detail">
                { view_head(&detail) }
                <div class="about"><FieldsWithPictures data={detail.data.clone()} /></div>
                // Lists without entries are left out, also while the filter finds nothing in them
                if !children.is_empty() {
                    <section>
                        <SectionHead
                            title={chosen_label(&children_config.label)
                                .unwrap_or_else(|| "Subcollections".to_string())}
                        />
                        { view_collections(&children, children_config, username, &formats) }
                    </section>
                }
                if !items.is_empty() {
                    <section>
                        <SectionHead title={items_heading.clone()}>
                            <ModeSwitch
                                label={format!("Show {items_heading} as")}
                                mode={mode.to_string()}
                                onchange={on_mode}
                            />
                        </SectionHead>
                        if mode == "list" {
                            { render_items_list(
                                &items,
                                visitor_options(items_config),
                                item_route(username),
                                None,
                            ) }
                        } else {
                            { view_item_grid(
                                &items,
                                &visitor_options(items_config),
                                true,
                                item_route(username),
                                &formats,
                            ) }
                        }
                    </section>
                }
                if children.is_empty() && items.is_empty() {
                    <section>{ view_empty() }</section>
                }
            </div>
        }
    };

    let detail = loader.ready();
    let title = detail.map_or_else(
        || "Collection".to_string(),
        |detail| detail.collection.title.clone(),
    );
    let crumbs =
        detail.map(|detail| collection_crumbs(username, &detail.breadcrumbs, Some(&props.id)));
    html! {
        <SharedLayout username={username.clone()} {title} {crumbs}>
            { view_loaded(&loader, username, Outline::Grid, "Loading collection...", view) }
        </SharedLayout>
    }
}

#[function_component(SharedCollectionItemsPage)]
pub fn shared_collection_items_page(props: &SharedResourceProps) -> Html {
    let username = &props.username;
    let formats = use_formats();
    let address = (username.clone(), props.id.clone());
    let loader = use_shared(address, |(username, id)| async move {
        api::fetch_shared_collection_items(&username, &id).await
    });

    let view = |items: Rc<Vec<ItemDto>>| {
        html! {
            <div data-testid="shared-collection-items">
                <PageHead title="Items" />
                <section>
                    if items.is_empty() {
                        { view_none("items") }
                    } else {
                        { view_items(&items, item_route(username), &formats) }
                    }
                </section>
            </div>
        }
    };
    html! {
        <SharedLayout username={username.clone()} title="Items">
            { view_loaded(&loader, username, Outline::Grid, "Loading items...", view) }
        </SharedLayout>
    }
}

/// `route` leads to the previous and the next item.
fn view_item(
    username: &str,
    detail: &SharedItemDetailDto,
    route: impl Fn(String) -> Route + 'static,
    formats: &Formats,
) -> Html {
    let owner = AttrValue::from(username.to_string());
    html! {
        <div data-testid="shared-item-detail">
            <ItemBody
                item={detail.item.clone()}
                data={detail.data.clone()}
                tags={html! { <TagChips tags={detail.tags.clone()} {owner} test_id="item-tags" /> }}
                viewer_test_id="datum-lightbox"
            />
            if !detail.related_items.is_empty() {
                <section data-testid="item-related-items">
                    <SectionHead title="Related items" />
                    { view_items(&detail.related_items, item_route(username), formats) }
                </section>
            }
            <ItemLinks neighbours={detail.neighbours.clone()} route={Callback::from(route)} />
        </div>
    }
}

fn view_item_page(
    username: &str,
    loader: &Loader<SharedItemDetailDto>,
    route: impl Fn(String) -> Route + 'static,
    formats: &Formats,
) -> Html {
    let detail = loader.ready();
    let title = detail.map_or_else(|| "Item".to_string(), |detail| detail.item.name.clone());
    let crumbs = detail.map(|detail| collection_crumbs(username, &detail.breadcrumbs, None));
    html! {
        <SharedLayout username={username.to_string()} {title} {crumbs}>
            { view_loaded(loader, username, Outline::Item, "Loading item...", |detail| {
                view_item(username, &detail, route, formats)
            }) }
        </SharedLayout>
    }
}

#[function_component(SharedItemDetailPage)]
pub fn shared_item_detail_page(props: &SharedResourceProps) -> Html {
    let formats = use_formats();
    let address = (props.username.clone(), props.id.clone());
    let loader = use_shared(address, |(username, id)| async move {
        api::fetch_shared_item(&username, &id).await
    });
    let route = {
        let username = props.username.clone();
        move |id| item_route(&username)(id)
    };
    view_item_page(&props.username, &loader, route, &formats)
}

#[function_component(SharedTagItemDetailPage)]
pub fn shared_tag_item_detail_page(props: &SharedTagItemProps) -> Html {
    let formats = use_formats();
    let SharedTagItemProps {
        username,
        tag_id,
        item_id,
    } = props;
    let address = (username.clone(), tag_id.clone(), item_id.clone());
    let loader = use_shared(address, |(username, tag_id, item_id)| async move {
        api::fetch_shared_tag_item(&username, &tag_id, &item_id).await
    });
    view_item_page(
        username,
        &loader,
        tag_item_route(username.clone(), tag_id.clone()),
        &formats,
    )
}

fn tag_item_route(username: String, tag_id: String) -> impl Fn(String) -> Route {
    move |item_id| Route::SharedTagItemDetail {
        username: username.clone(),
        tag_id: tag_id.clone(),
        item_id,
    }
}

#[function_component(SharedTagsPage)]
pub fn shared_tags_page(props: &SharedUsernameProps) -> Html {
    let username = &props.username;
    let loader = use_shared(username.clone(), |username| async move {
        api::fetch_shared_tags(&username).await
    });

    let view = |tags: Rc<Vec<_>>| {
        html! {
            <div data-testid="shared-tags-page">
                <PageHead title="Tags" />
                <section>
                    if tags.is_empty() {
                        { view_none("tags") }
                    } else {
                        <TagChips tags={(*tags).clone()} owner={username.clone()} large=true />
                    }
                </section>
            </div>
        }
    };
    html! {
        <SharedLayout username={username.clone()} title="Tags">
            { view_loaded(&loader, username, Outline::Table, "Loading tags...", view) }
        </SharedLayout>
    }
}

#[function_component(SharedTagDetailPage)]
pub fn shared_tag_detail_page(props: &SharedResourceProps) -> Html {
    let username = &props.username;
    let formats = use_formats();
    let address = (username.clone(), props.id.clone());
    let loader = use_shared(address, |(username, id)| async move {
        api::fetch_shared_tag(&username, &id).await
    });

    let view = |detail: Rc<SharedTagDetailDto>| {
        let tag = &detail.tag;
        let image = tag
            .image_small_thumbnail
            .as_deref()
            .or(tag.image.as_deref());
        let count = formats.count(Counted::Items, detail.items.len() as i64);
        let description = tag.description.clone().filter(|text| !text.is_empty());
        let route = tag_item_route(username.clone(), props.id.clone());
        html! {
            <div data-testid="shared-tag-detail">
                <PageHead
                    title={tag.label.clone()}
                    cover={image.map(|image| view_cover(Some(image), &tag.label, None))}
                    facts={vec![count.to_html()]}
                    lead={description}
                />
                <section>
                    <SectionHead
                        title={chosen_label(&detail.items_label)
                            .unwrap_or_else(|| "Items".to_string())}
                    />
                    if detail.items.is_empty() {
                        { view_none("items") }
                    } else {
                        { view_items(&detail.items, route, &formats) }
                    }
                </section>
            </div>
        }
    };

    let title = loader
        .ready()
        .map_or_else(|| "Tag".to_string(), |detail| detail.tag.label.clone());
    let tags = Route::SharedTags {
        username: username.clone(),
    };
    html! {
        <SharedLayout
            username={username.clone()}
            {title}
            crumbs={loader.ready().map(|_| vec![Crumb::page("nav.tags", tags)])}
        >
            { view_loaded(&loader, username, Outline::Grid, "Loading tag...", view) }
        </SharedLayout>
    }
}

fn wishlist_rows(username: &str, wishlists: &[WishlistDto]) -> Vec<EntryRow> {
    let row = |wishlist: &WishlistDto| {
        let route = wishlist_route(username)(wishlist.id.clone());
        EntryRow::wishlist(wishlist, route)
    };
    wishlists.iter().map(row).collect()
}

fn wishlist_route(username: &str) -> impl Fn(String) -> Route + '_ {
    |id| Route::SharedWishlistDetail {
        username: username.to_string(),
        id,
    }
}

#[function_component(SharedWishlistsPage)]
pub fn shared_wishlists_page(props: &SharedUsernameProps) -> Html {
    let username = &props.username;
    let formats = use_formats();
    let headings = use_shared_headings(username);
    let loader = use_shared(username.clone(), |username| async move {
        api::fetch_shared_wishlists(&username).await
    });

    let view = |wishlists: Rc<Vec<WishlistDto>>| {
        let title = chosen_label(&headings.wishlists).unwrap_or_else(|| "Wishlists".to_string());
        let rows = wishlist_rows(username, &wishlists);
        html! {
            <div data-testid="shared-wishlists-page">
                <PageHead {title} />
                <section>
                    if rows.is_empty() {
                        { view_none("wishlists") }
                    } else {
                        { view_round_grid(&rows, false, "wishlists-grid", "wishlist-card", &formats) }
                    }
                </section>
            </div>
        }
    };
    html! {
        <SharedLayout username={username.clone()} title="Wishlists">
            { view_loaded(&loader, username, Outline::Grid, "Loading wishlists...", view) }
        </SharedLayout>
    }
}

#[function_component(SharedWishlistDetailPage)]
pub fn shared_wishlist_detail_page(props: &SharedResourceProps) -> Html {
    let username = &props.username;
    let formats = use_formats();
    let address = (username.clone(), props.id.clone());
    let loader = use_shared(address, |(username, id)| async move {
        api::fetch_shared_wishlist(&username, &id).await
    });

    let view = |detail: Rc<SharedWishlistDetailDto>| {
        let wishlist = &detail.wishlist;
        let image = wishlist.image.as_deref();
        let count = formats.count(Counted::Wishes, detail.wishes.len() as i64);
        let children = wishlist_rows(username, &detail.children);
        let grid = "wishlist-children-grid";
        html! {
            <div data-testid="shared-wishlist-detail">
                <PageHead
                    title={wishlist.name.clone()}
                    cover={view_cover(image, &wishlist.name, Some(&wishlist.color))}
                    facts={vec![count.to_html()]}
                />
                if !children.is_empty() {
                    <section>
                        <SectionHead title="Wishlists inside" />
                        { view_round_grid(&children, false, grid, "wishlist-card", &formats) }
                    </section>
                }
                if !detail.wishes.is_empty() {
                    <section>
                        // Without other lists, the title of the page says it already
                        if !children.is_empty() {
                            <SectionHead title="Wishes" />
                        }
                        <ul class="wishes" data-testid="wishes-list">
                            { for detail.wishes.iter().map(|wish| html! {
                                <li key={wish.id.clone()} class="wish" data-testid="wish-card">
                                    { view_wish(wish, false, &formats) }
                                </li>
                            }) }
                        </ul>
                    </section>
                } else if children.is_empty() {
                    <section>{ view_none("wishes") }</section>
                }
            </div>
        }
    };

    let detail = loader.ready();
    let title = detail.map_or_else(
        || "Wishlist".to_string(),
        |detail| detail.wishlist.name.clone(),
    );
    let first = Route::SharedWishlists {
        username: username.clone(),
    };
    let first = Crumb::page("nav.wishlists", first);
    let route = wishlist_route(username);
    let crumbs =
        detail.map(|detail| entry_crumbs(first, &detail.breadcrumbs, Some(&props.id), route));
    html! {
        <SharedLayout username={username.clone()} {title} {crumbs}>
            { view_loaded(&loader, username, Outline::Table, "Loading wishlist...", view) }
        </SharedLayout>
    }
}

fn album_rows(username: &str, albums: &[AlbumDto]) -> Vec<EntryRow> {
    let row = |album: &AlbumDto| EntryRow::album(album, album_route(username)(album.id.clone()));
    albums.iter().map(row).collect()
}

fn album_route(username: &str) -> impl Fn(String) -> Route + '_ {
    |id| Route::SharedAlbumDetail {
        username: username.to_string(),
        id,
    }
}

#[function_component(SharedAlbumsPage)]
pub fn shared_albums_page(props: &SharedUsernameProps) -> Html {
    let username = &props.username;
    let formats = use_formats();
    let headings = use_shared_headings(username);
    let loader = use_shared(username.clone(), |username| async move {
        api::fetch_shared_albums(&username).await
    });

    let view = |albums: Rc<Vec<AlbumDto>>| {
        let title = chosen_label(&headings.albums).unwrap_or_else(|| "Albums".to_string());
        let rows = album_rows(username, &albums);
        html! {
            <div data-testid="shared-albums-page">
                <PageHead {title} />
                <section>
                    if rows.is_empty() {
                        { view_none("albums") }
                    } else {
                        { view_round_grid(&rows, false, "albums-grid", "album-card", &formats) }
                    }
                </section>
            </div>
        }
    };
    html! {
        <SharedLayout username={username.clone()} title="Albums">
            { view_loaded(&loader, username, Outline::Grid, "Loading albums...", view) }
        </SharedLayout>
    }
}

#[function_component(SharedAlbumDetailPage)]
pub fn shared_album_detail_page(props: &SharedResourceProps) -> Html {
    let username = &props.username;
    let formats = use_formats();
    let address = (username.clone(), props.id.clone());
    let loader = use_shared(address, |(username, id)| async move {
        api::fetch_shared_album(&username, &id).await
    });

    let view = |detail: Rc<SharedAlbumDetailDto>| {
        let album = &detail.album;
        let image = album.image.as_deref();
        let count = formats.count(Counted::Photos, detail.photos.len() as i64);
        let days = period(&detail.photos, &formats);
        let facts: Vec<Html> = std::iter::once(count)
            .chain(days)
            .map(|fact| fact.to_html())
            .collect();
        let children = album_rows(username, &detail.children);
        let grid = "album-children-grid";
        html! {
            <div data-testid="shared-album-detail">
                <PageHead
                    title={album.title.clone()}
                    cover={view_cover(image, &album.title, Some(&album.color))}
                    {facts}
                />
                if !children.is_empty() {
                    <section>
                        <SectionHead title="Albums inside" />
                        { view_round_grid(&children, false, grid, "album-card", &formats) }
                    </section>
                }
                if !detail.photos.is_empty() {
                    <section>
                        if !children.is_empty() {
                            <SectionHead title="Photos" />
                        }
                        <PhotoGrid photos={detail.photos.clone()} />
                    </section>
                } else if children.is_empty() {
                    <section>{ view_none("photos") }</section>
                }
            </div>
        }
    };

    let detail = loader.ready();
    let title = detail.map_or_else(|| "Album".to_string(), |detail| detail.album.title.clone());
    let first = Route::SharedAlbums {
        username: username.clone(),
    };
    let first = Crumb::page("nav.albums", first);
    let route = album_route(username);
    let crumbs =
        detail.map(|detail| entry_crumbs(first, &detail.breadcrumbs, Some(&props.id), route));
    html! {
        <SharedLayout username={username.clone()} {title} {crumbs}>
            { view_loaded(&loader, username, Outline::Grid, "Loading album...", view) }
        </SharedLayout>
    }
}

#[function_component(SharedSignaturesPage)]
pub fn shared_signatures_page(props: &SharedUsernameProps) -> Html {
    let username = &props.username;
    let loader = use_shared(username.clone(), |username| async move {
        api::fetch_shared_signatures(&username).await
    });

    let view = |signatures: Rc<Vec<_>>| {
        html! {
            <div data-testid="shared-signatures-page">
                <PageHead title="Signatures" />
                <section>
                    if signatures.is_empty() {
                        { view_none("signatures") }
                    } else {
                        { view_signatures(&signatures, item_route(username)) }
                    }
                </section>
            </div>
        }
    };
    html! {
        <SharedLayout username={username.clone()} title="Signatures">
            { view_loaded(&loader, username, Outline::Grid, "Loading signatures...", view) }
        </SharedLayout>
    }
}
