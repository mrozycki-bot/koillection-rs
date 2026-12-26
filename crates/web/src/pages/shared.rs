use koillection_shared::{
    AlbumDto, CollectionCountersDto, ItemDto, SharedAlbumDetailDto, SharedCollectionDetailDto,
    SharedHeadingsDto, SharedItemDetailDto, SharedProfileDto, SharedTagDetailDto,
    SharedWishlistDetailDto, SignatureDto, TagDto, WishlistDto,
};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::collection_totals::{view_card_counter, view_counters, PriceTotals};
use crate::components::features::view_not_found;
use crate::components::item_links::ItemLinks;
use crate::components::markdown::Markdown;
use crate::components::name_filter::{use_name_filter, view_no_match};
use crate::components::picture_viewer::FieldsWithPictures;
use crate::components::shared_layout::SharedLayout;
use crate::components::states::{Empty, Message, MessageKind, Outline, Skeleton};
use crate::formats::use_formats;
use crate::logic::name_filter::filter_by_name;
use crate::pages::collection_detail::render_items_list;
use crate::pages::collections::render_collections_list;
use crate::router::Route;

pub fn view_shared_error(err: &str) -> Html {
    if err != "Not Found" {
        return html! {
            <Message kind={MessageKind::Error} title="This page could not be loaded">
                { err.to_string() }
            </Message>
        };
    }
    view_not_found(
        "shared-not-found",
        "It may have been deleted, or its owner keeps it private.",
        Html::default(),
    )
}

fn collection_route(username: &str) -> impl Fn(String) -> Route + '_ {
    |id| Route::SharedCollectionDetail {
        username: username.to_string(),
        id,
    }
}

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

/// The heading of a list that the owner has chosen.
fn chosen_label(label: &Option<String>) -> Option<&str> {
    label.as_deref().filter(|label| !label.is_empty())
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

#[function_component(SharedProfilePage)]
pub fn shared_profile_page(props: &SharedUsernameProps) -> Html {
    let profile = use_state(|| None::<SharedProfileDto>);
    let formats = use_formats();
    let filter = use_name_filter();
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);

    {
        let username = props.username.clone();
        let profile = profile.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with(username, move |uname| {
            let uname = uname.clone();
            loading.set(true);
            spawn_local(async move {
                match api::fetch_shared_profile(&uname).await {
                    Ok(found) => {
                        profile.set(Some(found));
                        error.set(None);
                    }
                    Err(err) => {
                        profile.set(None);
                        error.set(Some(err));
                    }
                }
                loading.set(false);
            });
            || ()
        });
    }

    let collections = profile
        .as_ref()
        .map(|p| filter_by_name(&p.collections, |c| &c.title, filter.typed()))
        .unwrap_or_default();

    html! {
        <SharedLayout username={props.username.clone()} title={format!("{}'s Collections", props.username)}>
            if *loading {
                <Skeleton outline={Outline::Grid} label="Loading profile..." />
            } else if let Some(ref err) = *error {
                { view_shared_error(err) }
            } else if let Some(ref prof) = *profile {
                <div data-testid="shared-profile-page">
                    <div class="page-header">
                        <h1>
                            { chosen_label(&prof.collections_display_configuration.label)
                                .map(String::from)
                                .unwrap_or_else(|| format!("{}'s Collections", prof.username)) }
                        </h1>
                        { view_counters(
                            &CollectionCountersDto {
                                collections: prof.collections_count as i64,
                                items: prof.items_count as i64,
                            },
                            &formats,
                        ) }
                    </div>

                    if prof.collections.len() > 1 {
                        { filter.view("Filter by name") }
                    }

                    if prof.collections.is_empty() {
                        <Empty title="No visible collections." />
                    } else if collections.is_empty() {
                        { view_no_match() }
                    } else if prof.collections_display_configuration.display_mode == "list" {
                        { render_collections_list(
                            &collections,
                            (&prof.collections_display_configuration).into(),
                            collection_route(&props.username),
                            None,
                        ) }
                    } else {
                        <div class="grid-cards">
                            { for collections.iter().map(|col| {
                                let uname = props.username.clone();
                                let cid = col.id.clone();
                                html! {
                                    <Link<Route>
                                        to={Route::SharedCollectionDetail { username: uname, id: cid }}
                                        classes="card-link"
                                    >
                                        <div class="entity-card" data-testid="shared-collection-card">
                                            if let Some(ref img) = col.image {
                                                <img loading="lazy" src={format!("/{img}")} alt={col.title.clone()} class="card-thumb" />
                                            }
                                            <div class="card-title">{ &col.title }</div>
                                            <div class="entity-card-meta">
                                                { view_card_counter(
                                                    col,
                                                    prof.collections_display_configuration.show_number_of_items,
                                                    &formats,
                                                ) }
                                            </div>
                                        </div>
                                    </Link<Route>>
                                }
                            }) }
                        </div>
                    }
                </div>
            }
        </SharedLayout>
    }
}

#[function_component(SharedCollectionDetailPage)]
pub fn shared_collection_detail_page(props: &SharedResourceProps) -> Html {
    let detail = use_state(|| None::<SharedCollectionDetailDto>);
    let formats = use_formats();
    let filter = use_name_filter();
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);

    {
        let username = props.username.clone();
        let id = props.id.clone();
        let detail = detail.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with((username, id), move |(uname, cid)| {
            let uname = uname.clone();
            let cid = cid.clone();
            loading.set(true);
            spawn_local(async move {
                match api::fetch_shared_collection(&uname, &cid).await {
                    Ok(found) => {
                        detail.set(Some(found));
                        error.set(None);
                    }
                    Err(err) => {
                        detail.set(None);
                        error.set(Some(err));
                    }
                }
                loading.set(false);
            });
            || ()
        });
    }

    let page_title = detail
        .as_ref()
        .map(|d| d.collection.title.clone())
        .unwrap_or_else(|| "Collection".to_string());
    let (children, items) = detail
        .as_ref()
        .map(|d| {
            (
                filter_by_name(&d.children, |c| &c.title, filter.typed()),
                filter_by_name(&d.items, |i| &i.name, filter.typed()),
            )
        })
        .unwrap_or_default();

    html! {
        <SharedLayout username={props.username.clone()} title={page_title}>
            if *loading {
                <Skeleton outline={Outline::Grid} label="Loading collection..." />
            } else if let Some(ref err) = *error {
                { view_shared_error(err) }
            } else if let Some(ref d) = *detail {
                <div data-testid="shared-collection-detail">
                    <nav class="breadcrumbs">
                        <Link<Route> to={Route::SharedCollections { username: props.username.clone() }}>
                            {"Collections"}
                        </Link<Route>>
                        { for d.breadcrumbs.iter().map(|bc| {
                            let uname = props.username.clone();
                            let cid = bc.id.clone();
                            html! {
                                <>
                                    <span>{"/"}</span>
                                    <Link<Route> to={Route::SharedCollectionDetail { username: uname, id: cid }}>
                                        { &bc.title }
                                    </Link<Route>>
                                </>
                            }
                        }) }
                    </nav>

                    <div class="page-header">
                        <h1 data-testid="shared-collection-title">{ &d.collection.title }</h1>
                        { view_counters(&d.totals.counters, &formats) }
                    </div>

                    if !d.data.is_empty() {
                        <div class="about"><FieldsWithPictures data={d.data.clone()} /></div>
                    }
                    <PriceTotals prices={d.totals.prices.clone()} />
                    if d.children.len() + d.items.len() > 1 {
                        { filter.view("Filter by name") }
                    }

                    if !children.is_empty() {
                        <h2 style="margin: 1rem 0 0.5rem;">
                            { chosen_label(&d.collection.children_display_configuration.label)
                                .unwrap_or("Sub-collections") }
                        </h2>
                        if d.collection.children_display_configuration.display_mode == "list" {
                            { render_collections_list(
                                &children,
                                (&d.collection.children_display_configuration).into(),
                                collection_route(&props.username),
                                None,
                            ) }
                        } else {
                            <div class="grid-cards">
                                { for children.iter().map(|child| {
                                    let uname = props.username.clone();
                                    let cid = child.id.clone();
                                    html! {
                                        <Link<Route>
                                            to={Route::SharedCollectionDetail { username: uname, id: cid }}
                                            classes="card-link"
                                        >
                                            <div class="entity-card">
                                                if let Some(ref img) = child.image {
                                                    <img loading="lazy" src={format!("/{img}")} alt={child.title.clone()} class="card-thumb" />
                                                }
                                                <div class="card-title">{ &child.title }</div>
                                                <div class="entity-card-meta">
                                                    { view_card_counter(
                                                        child,
                                                        d.collection.children_display_configuration.show_number_of_items,
                                                        &formats,
                                                    ) }
                                                </div>
                                            </div>
                                        </Link<Route>>
                                    }
                                }) }
                            </div>
                        }
                    }

                    // A filter hides the lists in which it finds nothing
                    if !items.is_empty() || filter.typed().trim().is_empty() {
                        <h2 style="margin: 1rem 0 0.5rem;">
                            { chosen_label(&d.collection.items_display_configuration.label)
                                .unwrap_or("Items") }
                        </h2>
                        if items.is_empty() {
                            <Empty title="No visible items in this collection." />
                        } else if d.collection.items_display_configuration.display_mode == "list" {
                            { render_items_list(
                                &items,
                                (&d.collection.items_display_configuration).into(),
                                |id| Route::SharedItemDetail { username: props.username.clone(), id },
                                None,
                            ) }
                        } else {
                            <div class="grid-cards">
                                { for items.iter().map(|it| {
                                    let uname = props.username.clone();
                                    let iid = it.id.clone();
                                    let thumb = it.image_small_thumbnail.as_deref().or(it.image.as_deref());
                                    html! {
                                        <Link<Route>
                                            to={Route::SharedItemDetail { username: uname, id: iid }}
                                            classes="card-link"
                                        >
                                            <div class="entity-card">
                                                if let Some(img) = thumb {
                                                    <img loading="lazy" src={format!("/{img}")} alt={it.name.clone()} class="card-thumb" />
                                                }
                                                <div class="card-title">{ &it.name }</div>
                                            </div>
                                        </Link<Route>>
                                    }
                                }) }
                            </div>
                        }
                    } else if children.is_empty() {
                        { view_no_match() }
                    }
                </div>
            }
        </SharedLayout>
    }
}

#[function_component(SharedCollectionItemsPage)]
pub fn shared_collection_items_page(props: &SharedResourceProps) -> Html {
    let items = use_state(Vec::<ItemDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);

    {
        let username = props.username.clone();
        let id = props.id.clone();
        let items = items.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with((username, id), move |(uname, cid)| {
            let uname = uname.clone();
            let cid = cid.clone();
            loading.set(true);
            spawn_local(async move {
                match api::fetch_shared_collection_items(&uname, &cid).await {
                    Ok(list) => {
                        items.set(list);
                        error.set(None);
                    }
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    html! {
        <SharedLayout username={props.username.clone()} title="Items">
            if *loading {
                <Skeleton outline={Outline::Grid} label="Loading items..." />
            } else if let Some(ref err) = *error {
                { view_shared_error(err) }
            } else {
                <div data-testid="shared-collection-items">
                    <div class="grid-cards">
                        { for items.iter().map(|it| {
                            let uname = props.username.clone();
                            let iid = it.id.clone();
                            html! {
                                <Link<Route>
                                    to={Route::SharedItemDetail { username: uname, id: iid }}
                                    classes="card-link"
                                >
                                    <div class="entity-card">
                                        <div class="card-title">{ &it.name }</div>
                                    </div>
                                </Link<Route>>
                            }
                        }) }
                    </div>
                </div>
            }
        </SharedLayout>
    }
}

/// `item_route` leads to the previous and the next item.
fn render_shared_item_body(
    username: &str,
    d: &SharedItemDetailDto,
    item_route: Callback<String, Route>,
) -> Html {
    let display_img = d
        .item
        .image_large_thumbnail
        .as_deref()
        .or(d.item.image.as_deref());

    html! {
        <div data-testid="shared-item-detail">
            <nav class="breadcrumbs">
                <Link<Route> to={Route::SharedCollections { username: username.to_string() }}>
                    {"Collections"}
                </Link<Route>>
                { for d.breadcrumbs.iter().map(|bc| {
                    let uname = username.to_string();
                    let cid = bc.id.clone();
                    html! {
                        <>
                            <span>{"/"}</span>
                            <Link<Route> to={Route::SharedCollectionDetail { username: uname, id: cid }}>
                                { &bc.title }
                            </Link<Route>>
                        </>
                    }
                }) }
            </nav>

            <div class="page-header">
                <h1>{ &d.item.name }</h1>
            </div>

            <div class="card">
                <div class="item-detail-layout">
                    <div>
                        if let Some(img) = display_img {
                            <img src={format!("/{img}")} alt={d.item.name.clone()} class="item-detail-image" />
                        } else {
                            <Empty title="No image" />
                        }
                    </div>
                    <div>
                        <p>
                            <strong>{"Quantity: "}</strong>
                            { d.item.quantity }
                        </p>
                        if let Some(ref desc) = d.item.description {
                            <div style="margin-top:0.75rem;" data-testid="item-description">
                                <strong>{"Description:"}</strong>
                                <Markdown text={desc.clone()} />
                            </div>
                        }
                        if !d.tags.is_empty() {
                            <div style="margin-top:1rem;">
                                <strong>{"Tags:"}</strong>
                                <div class="name-list" style="display:flex;flex-wrap:wrap;gap:0.4rem;margin-top:0.4rem;">
                                    { for d.tags.iter().map(|t| {
                                        let uname = username.to_string();
                                        let tid = t.id.clone();
                                        html! {
                                            <Link<Route>
                                                to={Route::SharedTagDetail { username: uname, id: tid }}
                                                classes="btn btn-secondary btn-sm"
                                            >
                                                { &t.label }
                                            </Link<Route>>
                                        }
                                    }) }
                                </div>
                            </div>
                        }
                    </div>
                </div>
            </div>

            <div class="about"><FieldsWithPictures data={d.data.clone()} /></div>

            if !d.related_items.is_empty() {
                <div class="card" style="margin-top:1rem;">
                    <h2 style="margin-bottom:0.75rem;">{"Related Items"}</h2>
                    <div class="name-list" style="display:flex;flex-wrap:wrap;gap:0.5rem;">
                        { for d.related_items.iter().map(|rel| {
                            let uname = username.to_string();
                            let rid = rel.id.clone();
                            html! {
                                <Link<Route>
                                    to={Route::SharedItemDetail { username: uname, id: rid }}
                                    classes="btn btn-secondary btn-sm"
                                >
                                    { &rel.name }
                                </Link<Route>>
                            }
                        }) }
                    </div>
                </div>
            }

            <ItemLinks neighbours={d.neighbours.clone()} route={item_route} />
        </div>
    }
}

#[function_component(SharedItemDetailPage)]
pub fn shared_item_detail_page(props: &SharedResourceProps) -> Html {
    let detail = use_state(|| None::<SharedItemDetailDto>);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);

    {
        let username = props.username.clone();
        let id = props.id.clone();
        let detail = detail.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with((username, id), move |(uname, iid)| {
            let uname = uname.clone();
            let iid = iid.clone();
            loading.set(true);
            spawn_local(async move {
                match api::fetch_shared_item(&uname, &iid).await {
                    Ok(found) => {
                        detail.set(Some(found));
                        error.set(None);
                    }
                    Err(err) => {
                        detail.set(None);
                        error.set(Some(err));
                    }
                }
                loading.set(false);
            });
            || ()
        });
    }

    let item_route = {
        let username = props.username.clone();
        Callback::from(move |id| Route::SharedItemDetail {
            username: username.clone(),
            id,
        })
    };

    let page_title = detail
        .as_ref()
        .map(|d| d.item.name.clone())
        .unwrap_or_else(|| "Item".to_string());

    html! {
        <SharedLayout username={props.username.clone()} title={page_title}>
            if *loading {
                <Skeleton outline={Outline::Item} label="Loading item..." />
            } else if let Some(ref err) = *error {
                { view_shared_error(err) }
            } else if let Some(ref d) = *detail {
                { render_shared_item_body(&props.username, d, item_route) }
            }
        </SharedLayout>
    }
}

#[function_component(SharedTagsPage)]
pub fn shared_tags_page(props: &SharedUsernameProps) -> Html {
    let tags = use_state(Vec::<TagDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);

    {
        let username = props.username.clone();
        let tags = tags.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with(username, move |uname| {
            let uname = uname.clone();
            loading.set(true);
            spawn_local(async move {
                match api::fetch_shared_tags(&uname).await {
                    Ok(list) => {
                        tags.set(list);
                        error.set(None);
                    }
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    html! {
        <SharedLayout username={props.username.clone()} title="Tags">
            if *loading {
                <Skeleton outline={Outline::Table} label="Loading tags..." />
            } else if let Some(ref err) = *error {
                { view_shared_error(err) }
            } else {
                <div data-testid="shared-tags-page">
                    <div class="page-header">
                        <h1>{"Tags"}</h1>
                    </div>
                    if tags.is_empty() {
                        <Empty title="No visible tags." />
                    } else {
                        <div class="name-list" style="display:flex;flex-wrap:wrap;gap:0.5rem;">
                            { for tags.iter().map(|t| {
                                let uname = props.username.clone();
                                let tid = t.id.clone();
                                html! {
                                    <Link<Route>
                                        to={Route::SharedTagDetail { username: uname, id: tid }}
                                        classes="btn btn-secondary"
                                    >
                                        { &t.label }
                                    </Link<Route>>
                                }
                            }) }
                        </div>
                    }
                </div>
            }
        </SharedLayout>
    }
}

#[function_component(SharedTagDetailPage)]
pub fn shared_tag_detail_page(props: &SharedResourceProps) -> Html {
    let detail = use_state(|| None::<SharedTagDetailDto>);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);

    {
        let username = props.username.clone();
        let id = props.id.clone();
        let detail = detail.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with((username, id), move |(uname, tid)| {
            let uname = uname.clone();
            let tid = tid.clone();
            loading.set(true);
            spawn_local(async move {
                match api::fetch_shared_tag(&uname, &tid).await {
                    Ok(found) => {
                        detail.set(Some(found));
                        error.set(None);
                    }
                    Err(err) => {
                        detail.set(None);
                        error.set(Some(err));
                    }
                }
                loading.set(false);
            });
            || ()
        });
    }

    let page_title = detail
        .as_ref()
        .map(|d| d.tag.label.clone())
        .unwrap_or_else(|| "Tag".to_string());

    html! {
        <SharedLayout username={props.username.clone()} title={page_title}>
            if *loading {
                <Skeleton outline={Outline::Table} label="Loading tag..." />
            } else if let Some(ref err) = *error {
                { view_shared_error(err) }
            } else if let Some(ref d) = *detail {
                <div data-testid="shared-tag-detail">
                    <div class="page-header">
                        <h1>{ &d.tag.label }</h1>
                    </div>
                    if let Some(ref desc) = d.tag.description {
                        <p style="margin-bottom:1rem;">{ desc }</p>
                    }
                    <h2 style="margin: 1rem 0 0.5rem;">
                        { chosen_label(&d.items_label).unwrap_or("Items") }
                    </h2>
                    if d.items.is_empty() {
                        <Empty title="No visible items with this tag." />
                    } else {
                        <div class="grid-cards">
                            { for d.items.iter().map(|it| {
                                let uname = props.username.clone();
                                let tid = props.id.clone();
                                let iid = it.id.clone();
                                html! {
                                    <Link<Route>
                                        to={Route::SharedTagItemDetail { username: uname, tag_id: tid, item_id: iid }}
                                        classes="card-link"
                                    >
                                        <div class="entity-card">
                                            <div class="card-title">{ &it.name }</div>
                                        </div>
                                    </Link<Route>>
                                }
                            }) }
                        </div>
                    }
                </div>
            }
        </SharedLayout>
    }
}

#[function_component(SharedTagItemDetailPage)]
pub fn shared_tag_item_detail_page(props: &SharedTagItemProps) -> Html {
    let detail = use_state(|| None::<SharedItemDetailDto>);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);

    {
        let username = props.username.clone();
        let tag_id = props.tag_id.clone();
        let item_id = props.item_id.clone();
        let detail = detail.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with((username, tag_id, item_id), move |(uname, tid, iid)| {
            let uname = uname.clone();
            let tid = tid.clone();
            let iid = iid.clone();
            loading.set(true);
            spawn_local(async move {
                match api::fetch_shared_tag_item(&uname, &tid, &iid).await {
                    Ok(found) => {
                        detail.set(Some(found));
                        error.set(None);
                    }
                    Err(err) => {
                        detail.set(None);
                        error.set(Some(err));
                    }
                }
                loading.set(false);
            });
            || ()
        });
    }

    let item_route = {
        let username = props.username.clone();
        let tag_id = props.tag_id.clone();
        Callback::from(move |item_id| Route::SharedTagItemDetail {
            username: username.clone(),
            tag_id: tag_id.clone(),
            item_id,
        })
    };

    let page_title = detail
        .as_ref()
        .map(|d| d.item.name.clone())
        .unwrap_or_else(|| "Item".to_string());

    html! {
        <SharedLayout username={props.username.clone()} title={page_title}>
            if *loading {
                <Skeleton outline={Outline::Item} label="Loading item..." />
            } else if let Some(ref err) = *error {
                { view_shared_error(err) }
            } else if let Some(ref d) = *detail {
                { render_shared_item_body(&props.username, d, item_route) }
            }
        </SharedLayout>
    }
}

#[function_component(SharedWishlistsPage)]
pub fn shared_wishlists_page(props: &SharedUsernameProps) -> Html {
    let headings = use_shared_headings(&props.username);
    let wishlists = use_state(Vec::<WishlistDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);

    {
        let username = props.username.clone();
        let wishlists = wishlists.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with(username, move |uname| {
            let uname = uname.clone();
            loading.set(true);
            spawn_local(async move {
                match api::fetch_shared_wishlists(&uname).await {
                    Ok(list) => {
                        wishlists.set(list);
                        error.set(None);
                    }
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    html! {
        <SharedLayout username={props.username.clone()} title="Wishlists">
            if *loading {
                <Skeleton outline={Outline::Grid} label="Loading wishlists..." />
            } else if let Some(ref err) = *error {
                { view_shared_error(err) }
            } else {
                <div data-testid="shared-wishlists-page">
                    <div class="page-header">
                        <h1>{ chosen_label(&headings.wishlists).unwrap_or("Wishlists").to_string() }</h1>
                    </div>
                    if wishlists.is_empty() {
                        <Empty title="No visible wishlists." />
                    } else {
                        <div class="grid-cards">
                            { for wishlists.iter().map(|wl| {
                                let uname = props.username.clone();
                                let wid = wl.id.clone();
                                html! {
                                    <Link<Route>
                                        to={Route::SharedWishlistDetail { username: uname, id: wid }}
                                        classes="card-link"
                                    >
                                        <div class="entity-card">
                                            if let Some(ref img) = wl.image {
                                                <img loading="lazy" src={format!("/{img}")} alt={wl.name.clone()} class="card-thumb" />
                                            }
                                            <div class="card-title">{ &wl.name }</div>
                                        </div>
                                    </Link<Route>>
                                }
                            }) }
                        </div>
                    }
                </div>
            }
        </SharedLayout>
    }
}

#[function_component(SharedWishlistDetailPage)]
pub fn shared_wishlist_detail_page(props: &SharedResourceProps) -> Html {
    let formats = use_formats();
    let detail = use_state(|| None::<SharedWishlistDetailDto>);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);

    {
        let username = props.username.clone();
        let id = props.id.clone();
        let detail = detail.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with((username, id), move |(uname, wid)| {
            let uname = uname.clone();
            let wid = wid.clone();
            loading.set(true);
            spawn_local(async move {
                match api::fetch_shared_wishlist(&uname, &wid).await {
                    Ok(found) => {
                        detail.set(Some(found));
                        error.set(None);
                    }
                    Err(err) => {
                        detail.set(None);
                        error.set(Some(err));
                    }
                }
                loading.set(false);
            });
            || ()
        });
    }

    let page_title = detail
        .as_ref()
        .map(|d| d.wishlist.name.clone())
        .unwrap_or_else(|| "Wishlist".to_string());

    html! {
        <SharedLayout username={props.username.clone()} title={page_title}>
            if *loading {
                <Skeleton outline={Outline::Grid} label="Loading wishlist..." />
            } else if let Some(ref err) = *error {
                { view_shared_error(err) }
            } else if let Some(ref d) = *detail {
                <div data-testid="shared-wishlist-detail">
                    <div class="page-header">
                        <h1>{ &d.wishlist.name }</h1>
                    </div>
                    if !d.children.is_empty() {
                        <div class="grid-cards" style="margin-bottom:1rem;">
                            { for d.children.iter().map(|child| {
                                let uname = props.username.clone();
                                let wid = child.id.clone();
                                html! {
                                    <Link<Route>
                                        to={Route::SharedWishlistDetail { username: uname, id: wid }}
                                        classes="card-link"
                                    >
                                        <div class="entity-card">
                                            <div class="card-title">{ &child.name }</div>
                                        </div>
                                    </Link<Route>>
                                }
                            }) }
                        </div>
                    }
                    if d.wishes.is_empty() {
                        <Empty title="No visible wishes." />
                    } else {
                        <div class="card">
                            <table class="data-table">
                                <thead>
                                    <tr>
                                        <th>{"Name"}</th>
                                        <th>{"Price"}</th>
                                        <th>{"Comment"}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    { for d.wishes.iter().map(|w| html! {
                                        <tr>
                                            <td>{ &w.name }</td>
                                            <td>
                                                { w.price.as_deref().map_or_else(
                                                    || "—".to_string(),
                                                    |price| formats.price(price, w.currency.as_deref()),
                                                ) }
                                            </td>
                                            <td>{ w.comment.as_deref().unwrap_or("—") }</td>
                                        </tr>
                                    }) }
                                </tbody>
                            </table>
                        </div>
                    }
                </div>
            }
        </SharedLayout>
    }
}

#[function_component(SharedAlbumsPage)]
pub fn shared_albums_page(props: &SharedUsernameProps) -> Html {
    let headings = use_shared_headings(&props.username);
    let albums = use_state(Vec::<AlbumDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);

    {
        let username = props.username.clone();
        let albums = albums.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with(username, move |uname| {
            let uname = uname.clone();
            loading.set(true);
            spawn_local(async move {
                match api::fetch_shared_albums(&uname).await {
                    Ok(list) => {
                        albums.set(list);
                        error.set(None);
                    }
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    html! {
        <SharedLayout username={props.username.clone()} title="Albums">
            if *loading {
                <Skeleton outline={Outline::Grid} label="Loading albums..." />
            } else if let Some(ref err) = *error {
                { view_shared_error(err) }
            } else {
                <div data-testid="shared-albums-page">
                    <div class="page-header">
                        <h1>{ chosen_label(&headings.albums).unwrap_or("Albums").to_string() }</h1>
                    </div>
                    if albums.is_empty() {
                        <Empty title="No visible albums." />
                    } else {
                        <div class="grid-cards">
                            { for albums.iter().map(|a| {
                                let uname = props.username.clone();
                                let aid = a.id.clone();
                                html! {
                                    <Link<Route>
                                        to={Route::SharedAlbumDetail { username: uname, id: aid }}
                                        classes="card-link"
                                    >
                                        <div class="entity-card">
                                            if let Some(ref img) = a.image {
                                                <img loading="lazy" src={format!("/{img}")} alt={a.title.clone()} class="card-thumb" />
                                            }
                                            <div class="card-title">{ &a.title }</div>
                                        </div>
                                    </Link<Route>>
                                }
                            }) }
                        </div>
                    }
                </div>
            }
        </SharedLayout>
    }
}

#[function_component(SharedAlbumDetailPage)]
pub fn shared_album_detail_page(props: &SharedResourceProps) -> Html {
    let detail = use_state(|| None::<SharedAlbumDetailDto>);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);

    {
        let username = props.username.clone();
        let id = props.id.clone();
        let detail = detail.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with((username, id), move |(uname, aid)| {
            let uname = uname.clone();
            let aid = aid.clone();
            loading.set(true);
            spawn_local(async move {
                match api::fetch_shared_album(&uname, &aid).await {
                    Ok(found) => {
                        detail.set(Some(found));
                        error.set(None);
                    }
                    Err(err) => {
                        detail.set(None);
                        error.set(Some(err));
                    }
                }
                loading.set(false);
            });
            || ()
        });
    }

    let page_title = detail
        .as_ref()
        .map(|d| d.album.title.clone())
        .unwrap_or_else(|| "Album".to_string());

    html! {
        <SharedLayout username={props.username.clone()} title={page_title}>
            if *loading {
                <Skeleton outline={Outline::Grid} label="Loading album..." />
            } else if let Some(ref err) = *error {
                { view_shared_error(err) }
            } else if let Some(ref d) = *detail {
                <div data-testid="shared-album-detail">
                    <div class="page-header">
                        <h1>{ &d.album.title }</h1>
                    </div>
                    if !d.children.is_empty() {
                        <div class="grid-cards" style="margin-bottom:1rem;">
                            { for d.children.iter().map(|child| {
                                let uname = props.username.clone();
                                let aid = child.id.clone();
                                html! {
                                    <Link<Route>
                                        to={Route::SharedAlbumDetail { username: uname, id: aid }}
                                        classes="card-link"
                                    >
                                        <div class="entity-card">
                                            <div class="card-title">{ &child.title }</div>
                                        </div>
                                    </Link<Route>>
                                }
                            }) }
                        </div>
                    }
                    if d.photos.is_empty() {
                        <Empty title="No visible photos." />
                    } else {
                        <div class="grid-cards">
                            { for d.photos.iter().map(|p| {
                                let src = p.image_small_thumbnail.as_deref().or(p.image.as_deref());
                                html! {
                                    <div class="entity-card">
                                        if let Some(img) = src {
                                            <img loading="lazy" src={format!("/{img}")} alt={p.title.clone()} class="card-thumb" />
                                        }
                                        <div class="card-title">{ &p.title }</div>
                                    </div>
                                }
                            }) }
                        </div>
                    }
                </div>
            }
        </SharedLayout>
    }
}

#[function_component(SharedSignaturesPage)]
pub fn shared_signatures_page(props: &SharedUsernameProps) -> Html {
    let signatures = use_state(Vec::<SignatureDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);

    {
        let username = props.username.clone();
        let signatures = signatures.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with(username, move |uname| {
            let uname = uname.clone();
            loading.set(true);
            spawn_local(async move {
                match api::fetch_shared_signatures(&uname).await {
                    Ok(list) => {
                        signatures.set(list);
                        error.set(None);
                    }
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    html! {
        <SharedLayout username={props.username.clone()} title="Signatures">
            if *loading {
                <Skeleton outline={Outline::Grid} label="Loading signatures..." />
            } else if let Some(ref err) = *error {
                { view_shared_error(err) }
            } else {
                <div data-testid="shared-signatures-page">
                    <div class="page-header">
                        <h1>{"Signatures"}</h1>
                    </div>
                    if signatures.is_empty() {
                        <Empty title="No visible signatures." />
                    } else {
                        <div class="grid-cards">
                            { for signatures.iter().map(|sig| {
                                let uname = props.username.clone();
                                let iid = sig.item_id.clone();
                                let src = sig.image_small_thumbnail.as_deref().or(sig.image.as_deref());
                                html! {
                                    <Link<Route>
                                        to={Route::SharedItemDetail { username: uname, id: iid }}
                                        classes="card-link"
                                    >
                                        <div class="entity-card">
                                            if let Some(img) = src {
                                                <img loading="lazy" src={format!("/{img}")} alt={sig.item_name.clone()} class="card-thumb" />
                                            }
                                            <div class="card-title">{ &sig.item_name }</div>
                                        </div>
                                    </Link<Route>>
                                }
                            }) }
                        </div>
                    }
                </div>
            }
        </SharedLayout>
    }
}
