use koillection_shared::{
    collection_iri, is_web_address, BreadcrumbItem, CollectionDto, SortWishesRequest,
    TransferWishRequest, WishDto, WishlistDto,
};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlElement, Url};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::dialog::Dialog;
use crate::components::entry_grid::{view_cover, view_round_grid};
use crate::components::entry_table::EntryRow;
use crate::components::field::SelectField;
use crate::components::form_state::use_load;
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::marks::{view_visibility, view_visibility_icon};
use crate::components::menu::Menu;
use crate::components::name_filter::{use_name_filter, view_no_match};
use crate::components::nav_link::NavLink;
use crate::components::page_head::{PageHead, SectionHead};
use crate::components::page_task::spawn_page_task;
use crate::components::paged_list::use_paged_list;
use crate::components::states::{Empty, LoadError, Message, MessageKind, Outline, Skeleton};
use crate::components::toast::use_toaster;
use crate::formats::{use_formats, Formats};
use crate::i18n::Counted;
use crate::logic::columns::move_entry;
use crate::logic::delete_texts::wishlist_impact_text;
use crate::logic::name_filter::filter_by_name;
use crate::navigation::{entry_crumbs, Crumb};
use crate::router::{ParentQuery, Route};

#[derive(Properties, PartialEq)]
pub struct WishlistDetailProps {
    pub id: String,
}

#[function_component(WishlistDetailPage)]
pub fn wishlist_detail_page(props: &WishlistDetailProps) -> Html {
    let formats = use_formats();
    let toaster = use_toaster();
    let navigator = use_navigator().expect("Navigator must be available");
    let wishlist = use_state(|| None::<WishlistDto>);
    let children = use_paged_list::<WishlistDto>();
    let wishes = use_state(|| None::<Result<Vec<WishDto>, String>>);
    let breadcrumbs = use_state(Vec::<BreadcrumbItem>::new);
    // The wish that is moving to a collection
    let transferred = use_state(|| None::<WishDto>);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let sort_error = use_state(|| None::<String>);
    let reload_trigger = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);
    let filter = use_name_filter();
    let list_ref = use_node_ref();
    // The id of the wish whose menu gets the focus back, because its row loses it when it moves
    let focus = use_mut_ref(|| None::<String>);

    {
        let wishlist = wishlist.clone();
        let children = children.clone();
        let wishes = wishes.clone();
        let breadcrumbs = breadcrumbs.clone();
        let loading = loading.clone();
        let error = error.clone();
        use_effect_with((props.id.clone(), *reload_trigger), move |(id, _)| {
            let id = id.clone();
            spawn_page_task(async move {
                match api::fetch_wishlist(&id).await {
                    Ok(found) => {
                        wishlist.set(Some(found));
                        error.set(None);
                    }
                    Err(err) => {
                        error.set(Some(err));
                        wishlist.set(None);
                        loading.set(false);
                        return;
                    }
                }
                if let Ok(crumbs) = api::fetch_wishlist_breadcrumbs(&id).await {
                    breadcrumbs.set(crumbs);
                }
                let parent = id.clone();
                children
                    .replace(move |page| api::fetch_wishlist_children(&parent, page))
                    .await;
                wishes.set(Some(api::fetch_wishlist_wishes(&id).await));
                loading.set(false);
            })
        });
    }

    {
        let focus = focus.clone();
        let list_ref = list_ref.clone();
        use_effect_with(wishes.clone(), move |_| {
            let Some(id) = focus.take() else { return };
            let button = list_ref.cast::<HtmlElement>().and_then(|list| {
                let selector = format!("[data-id=\"{id}\"] .menu-button");
                list.query_selector(&selector).ok()??.dyn_into().ok()
            });
            if let Some(button) = button {
                let _ = HtmlElement::focus(&button);
            }
        });
    }

    let on_reload = {
        let reload_trigger = reload_trigger.clone();
        Callback::from(move |()| reload_trigger.set(*reload_trigger + 1))
    };
    let on_delete = {
        let id = props.id.clone();
        let wishlist = wishlist.clone();
        let confirm = confirm.clone();
        let navigator = navigator.clone();
        Callback::from(move |_: MouseEvent| {
            let Some(found) = &*wishlist else { return };
            let navigator = navigator.clone();
            let on_deleted = Callback::from(move |()| navigator.push(&Route::Wishlists));
            confirm.set(Some(delete_wishlist_request(&id, &found.name, on_deleted)));
        })
    };
    let on_delete_wish = {
        let confirm = confirm.clone();
        let on_reload = on_reload.clone();
        Callback::from(move |wish: WishDto| {
            let id = wish.id;
            let on_reload = on_reload.clone();
            confirm.set(Some(ConfirmRequest::delete(
                "wish",
                &wish.name,
                "Its image is deleted too.",
                move || {
                    let id = id.clone();
                    let on_reload = on_reload.clone();
                    async move {
                        api::delete_wish(&id).await?;
                        on_reload.emit(());
                        Ok(())
                    }
                },
            )));
        })
    };
    let on_move = {
        let wishlist_id = props.id.clone();
        let wishes = wishes.clone();
        let sort_error = sort_error.clone();
        Callback::from(move |(id, up): (String, bool)| {
            let Some(Ok(current)) = &*wishes else { return };
            let ids: Vec<String> = current.iter().map(|wish| wish.id.clone()).collect();
            let request = SortWishesRequest {
                wish_ids: move_entry(&ids, &id, up),
            };
            let wishlist_id = wishlist_id.clone();
            let wishes = wishes.clone();
            let sort_error = sort_error.clone();
            let focus = focus.clone();
            spawn_local(async move {
                match api::sort_wishlist_wishes(&wishlist_id, &request).await {
                    Ok(sorted) => {
                        focus.replace(Some(id));
                        sort_error.set(None);
                        wishes.set(Some(Ok(sorted)));
                    }
                    Err(err) => sort_error.set(Some(err)),
                }
            });
        })
    };
    let on_transferred = Callback::from(move |item_id: String| {
        toaster.show("The item was created and the wish removed.");
        navigator.push(&Route::ItemDetail { id: item_id });
    });

    let title = wishlist
        .as_ref()
        .map_or_else(|| "Wishlist".to_string(), |found| found.name.clone());
    let crumbs = entry_crumbs(
        Crumb::page("nav.wishlists", Route::Wishlists),
        &breadcrumbs,
        Some(&props.id),
        |id| Route::WishlistDetail { id },
    );

    let loaded_wishes = match &*wishes {
        Some(Ok(wishes)) => &wishes[..],
        _ => &[],
    };
    let is_filtered = !filter.typed().trim().is_empty();
    let view_add_wish = |test_id: Option<&'static str>| {
        html! {
            <LinkButton
                to={Route::WishAdd { id: props.id.clone() }}
                kind={ButtonKind::Main}
                icon={Icon::Plus}
                {test_id}
            >
                {"Add wish"}
            </LinkButton>
        }
    };

    let view_head = |found: &WishlistDto| {
        let mut facts = Vec::new();
        if let Some(Ok(wishes)) = &*wishes {
            facts.push(
                formats
                    .count(Counted::Wishes, wishes.len() as i64)
                    .to_html(),
            );
        }
        facts.push(view_visibility(&found.final_visibility));
        html! {
            <PageHead
                title={found.name.clone()}
                title_test_id="wishlist-name"
                cover={view_cover(found.image.as_deref(), &found.name, Some(&found.color))}
                {facts}
            >
                { view_add_wish(Some("add-wish-btn")) }
                <Menu
                    label={html! { <>{ Icon::More }<span class="sr">{"More actions"}</span></> }}
                    from_left=true
                    test_id="wishlist-menu"
                >
                    <Link<Route, ParentQuery>
                        to={Route::WishlistAdd}
                        query={Some(ParentQuery { parent: Some(props.id.clone()) })}
                    >
                        { Icon::Plus }
                        <span data-testid="add-subwishlist-btn">{"Add wishlist inside"}</span>
                    </Link<Route, ParentQuery>>
                    <NavLink
                        to={Route::WishlistEdit { id: props.id.clone() }}
                        test_id="edit-wishlist-btn"
                    >
                        { Icon::Edit }{"Edit wishlist"}
                    </NavLink>
                    <hr />
                    <button
                        type="button"
                        class="red"
                        onclick={on_delete}
                        data-testid="delete-wishlist-btn"
                    >
                        { Icon::Delete }{"Delete"}
                    </button>
                </Menu>
                if loaded_wishes.len() > 1 {
                    { filter.view("Filter wishes") }
                }
            </PageHead>
        }
    };

    let view_wishes = || {
        let shown = filter_by_name(loaded_wishes, |wish| &wish.name, filter.typed());
        if shown.is_empty() {
            return view_no_match();
        }
        let last = shown.len() - 1;
        html! {
            <ul ref={list_ref} class="wishes" data-testid="wishes-list">
                { for shown.iter().enumerate().map(|(i, wish)| {
                    // Between filtered wishes there can be others, so moving would say too little
                    let can_move = |is_end: bool| !is_filtered && !is_end;
                    let on_transfer = {
                        let transferred = transferred.clone();
                        let wish = wish.clone();
                        Callback::from(move |_: MouseEvent| transferred.set(Some(wish.clone())))
                    };
                    let move_wish = |up: bool| {
                        let id = wish.id.clone();
                        on_move.reform(move |_: MouseEvent| (id.clone(), up))
                    };
                    let on_delete = {
                        let wish = wish.clone();
                        on_delete_wish.reform(move |_: MouseEvent| wish.clone())
                    };
                    let label = html! {
                        <>
                            { Icon::More }
                            <span class="sr">{ format!("Actions for {}", wish.name) }</span>
                        </>
                    };
                    html! {
                        <li
                            key={wish.id.clone()}
                            class="wish"
                            data-testid="wish-card"
                            data-id={wish.id.clone()}
                        >
                            { view_wish(wish, true, &formats) }
                            <Menu {label} plain=true test_id="wish-menu">
                                <button
                                    type="button"
                                    onclick={on_transfer}
                                    data-testid="transfer-wish-btn"
                                >
                                    { Icon::Box }{"I have it, move to a collection"}
                                </button>
                                <NavLink
                                    to={Route::WishEdit { id: wish.id.clone() }}
                                    test_id="edit-wish-btn"
                                >
                                    { Icon::Edit }{"Edit"}
                                </NavLink>
                                if can_move(i == 0) {
                                    <button
                                        type="button"
                                        onclick={move_wish(true)}
                                        data-testid="wish-move-up-btn"
                                    >
                                        { Icon::Up }{"Move up"}
                                    </button>
                                }
                                if can_move(i == last) {
                                    <button
                                        type="button"
                                        onclick={move_wish(false)}
                                        data-testid="wish-move-down-btn"
                                    >
                                        { Icon::Down }{"Move down"}
                                    </button>
                                }
                                <hr />
                                <button
                                    type="button"
                                    class="red"
                                    onclick={on_delete}
                                    data-testid="delete-wish-btn"
                                >
                                    { Icon::Delete }{"Delete"}
                                </button>
                            </Menu>
                        </li>
                    }
                }) }
            </ul>
        }
    };

    html! {
        <AppLayout {title} {crumbs}>
            <div data-testid="wishlist-detail">
                if let Some(ref err) = *error {
                    <LoadError
                        text={format!("The wishlist could not be loaded: {err}")}
                        on_retry={on_reload.clone()}
                        test_id="wishlist-detail-error"
                    />
                } else if let Some(found) = (*wishlist).as_ref().filter(|_| !*loading) {
                    { view_head(found) }
                    if let Some(ref err) = *sort_error {
                        <Message kind={MessageKind::Error}>
                            { format!("The wish could not be moved: {err}") }
                        </Message>
                    }
                    // The filter is for wishes only
                    if !is_filtered && !children.list().is_known_empty() {
                        <section>
                            <SectionHead title="Wishlists inside" />
                            { children.view("sub-wishlists", Html::default(), |children| {
                                let rows: Vec<_> = children.iter().map(wishlist_row).collect();
                                let grid = "wishlist-children-grid";
                                view_round_grid(&rows, true, grid, "wishlist-card", &formats)
                            }) }
                        </section>
                    }
                    <section>
                        <SectionHead title="Wishes" />
                        { match &*wishes {
                            Some(Err(err)) => html! {
                                <LoadError
                                    text={format!("The list of wishes could not be loaded: {err}")}
                                    on_retry={on_reload}
                                    test_id="wishes-load-error"
                                />
                            },
                            Some(Ok(wishes)) if wishes.is_empty() => html! {
                                <Empty
                                    title="No wishes yet"
                                    text="Add what you are looking for, with a price and a link if you have them."
                                    test_id="wishes-empty"
                                >
                                    { view_add_wish(None) }
                                </Empty>
                            },
                            _ => view_wishes(),
                        } }
                    </section>
                } else {
                    <Skeleton outline={Outline::Table} label="Loading wishlist..." />
                }
                <Dialog
                    id="transfer"
                    open={transferred.is_some()}
                    title="Move to a collection"
                    on_close={{
                        let transferred = transferred.clone();
                        Callback::from(move |()| transferred.set(None))
                    }}
                    test_id="transfer-dialog"
                >
                    if let Some(ref wish) = *transferred {
                        <TransferForm
                            wish={wish.clone()}
                            on_cancel={{
                                let transferred = transferred.clone();
                                Callback::from(move |()| transferred.set(None))
                            }}
                            on_done={on_transferred}
                        />
                    }
                </Dialog>
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

/// The picture of a wish and what is known about it.
pub fn view_wish(wish: &WishDto, show_visibility: bool, formats: &Formats) -> Html {
    let price = wish
        .price
        .as_ref()
        .map(|price| formats.price(price, wish.currency.as_deref()));
    let comment = wish.comment.clone().filter(|text| !text.trim().is_empty());
    let details: Vec<String> = price.into_iter().chain(comment).collect();
    let image = wish.image_small_thumbnail.as_deref();
    let image = image.or(wish.image.as_deref());
    html! {
        <>
        { view_cover(image, &wish.name, None) }
        <div>
            <b data-testid="wish-name">{ &wish.name }</b>
            if show_visibility {
                { view_visibility_icon(&wish.final_visibility) }
            }
            if !details.is_empty() {
                <p>{ details.join(" · ") }</p>
            }
            if let Some(ref url) = wish.url {
                <p data-testid="wish-url">
                    if is_web_address(url.trim()) {
                        <a href={url.clone()} title={url.clone()} target="_blank" rel="noopener noreferrer">
                            { host(url) }
                        </a>
                    } else {
                        { url }
                    }
                </p>
            }
        </div>
        </>
    }
}

/// The name of the shop in a web address, or the whole address if the browser cannot read it.
fn host(url: &str) -> String {
    Url::new(url.trim()).map_or_else(|_| url.to_string(), |url| url.host())
}

#[derive(Properties, PartialEq)]
struct TransferFormProps {
    wish: WishDto,
    on_cancel: Callback<()>,
    /// Gets the id of the new item.
    on_done: Callback<String>,
}

/// Asks for the collection of the item that replaces a wish.
#[function_component(TransferForm)]
fn transfer_form(props: &TransferFormProps) -> Html {
    let collections = use_load(api::fetch_all_collections);
    let chosen = use_state(|| None::<String>);
    let saving = use_state(|| false);
    let error = use_state(|| None::<String>);

    let options = collections.ready().cloned().unwrap_or_default();
    let target = (*chosen)
        .clone()
        .or_else(|| options.first().map(|first| first.id.clone()));
    let onsubmit = {
        let target = target.clone();
        let wish_id = props.wish.id.clone();
        let on_done = props.on_done.clone();
        let saving = saving.clone();
        let error = error.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let Some(target) = &target else { return };
            let request = TransferWishRequest {
                collection: collection_iri(target),
            };
            let wish_id = wish_id.clone();
            let on_done = on_done.clone();
            let saving = saving.clone();
            let error = error.clone();
            saving.set(true);
            spawn_local(async move {
                match api::transfer_wish(&wish_id, &request).await {
                    Ok(item) => on_done.emit(item.id),
                    Err(err) => {
                        error.set(Some(err));
                        saving.set(false);
                    }
                }
            });
        })
    };
    let view_select = |collections: &[CollectionDto]| {
        if collections.is_empty() {
            return html! { <p>{"You have no collection yet."}</p> };
        }
        html! {
            <SelectField
                id="transfer-collection"
                label="Collection"
                value={target.clone().unwrap_or_default()}
                onchange={Callback::from(move |id| chosen.set(Some(id)))}
                test_id="transfer-collection-select"
            >
                { for collections.iter().map(|collection| html! {
                    <option
                        value={collection.id.clone()}
                        selected={target.as_ref() == Some(&collection.id)}
                    >
                        { &collection.title }
                    </option>
                }) }
            </SelectField>
        }
    };

    html! {
        <form {onsubmit} data-testid="transfer-wish-panel">
            <p class="mute intro">
                { format!("Creates an item from “{}” and removes the wish.", props.wish.name) }
            </p>
            { collections.view(|collections| view_select(&collections)) }
            if let Some(ref err) = *error {
                <Message kind={MessageKind::Error}>{ err }</Message>
            }
            <div class="act">
                <Button
                    disabled={*saving}
                    onclick={props.on_cancel.reform(|_: MouseEvent| ())}
                >
                    {"Cancel"}
                </Button>
                if collections.ready().is_some_and(|collections| collections.is_empty()) {
                    <LinkButton to={Route::CollectionAdd} kind={ButtonKind::Main}>
                        {"Add collection"}
                    </LinkButton>
                } else {
                    <Button
                        kind={ButtonKind::Main}
                        submit=true
                        busy={*saving}
                        disabled={collections.ready().is_none()}
                        test_id="transfer-confirm-btn"
                    >
                        {"Create item"}
                    </Button>
                }
            </div>
        </form>
    }
}

/// A wishlist on the pages of its owner.
pub fn wishlist_row(wishlist: &WishlistDto) -> EntryRow {
    let id = wishlist.id.clone();
    EntryRow::wishlist(wishlist, Route::WishlistDetail { id })
}

pub fn delete_wishlist_request(id: &str, name: &str, on_deleted: Callback<()>) -> ConfirmRequest {
    let id = id.to_string();
    ConfirmRequest::delete(
        "wishlist",
        name,
        "Everything inside it, at every level, is deleted too.",
        {
            let id = id.clone();
            move || {
                let id = id.clone();
                let on_deleted = on_deleted.clone();
                async move {
                    api::delete_wishlist(&id).await?;
                    on_deleted.emit(());
                    Ok(())
                }
            }
        },
    )
    .with_count(move || {
        let id = id.clone();
        async move {
            Ok(wishlist_impact_text(
                &api::fetch_wishlist_delete_impact(&id).await?,
            ))
        }
    })
}
