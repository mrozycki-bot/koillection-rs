use koillection_shared::{
    collection_iri, is_web_address, BreadcrumbItem, CollectionDto, SortWishesRequest,
    TransferWishRequest, WishDto, WishlistDto,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlSelectElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::form_state::{list_or_warning, view_warnings};
use crate::components::layout::AppLayout;
use crate::components::marks::view_visibility_icon;
use crate::components::page_task::spawn_page_task;
use crate::components::paged_list::use_paged_list;
use crate::components::states::{Empty, Message, MessageKind, Outline, Skeleton};
use crate::formats::use_formats;
use crate::logic::delete_texts::wishlist_impact_text;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct WishlistDetailProps {
    pub id: String,
}

#[function_component(WishlistDetailPage)]
pub fn wishlist_detail_page(props: &WishlistDetailProps) -> Html {
    let formats = use_formats();
    let navigator = use_navigator().expect("Navigator must be available");
    let wishlist = use_state(|| None::<WishlistDto>);
    let children = use_paged_list::<WishlistDto>();
    let wishes = use_state(Vec::<WishDto>::new);
    let wishes_error = use_state(|| None::<String>);
    let warnings = use_state(Vec::<String>::new);
    let breadcrumbs = use_state(Vec::<BreadcrumbItem>::new);
    let collections = use_state(Vec::<CollectionDto>::new);
    let transfer_target_col = use_state(String::new);
    let transfer_wish_id = use_state(|| None::<String>);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let reload_trigger = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);

    {
        let id = props.id.clone();
        let wishlist = wishlist.clone();
        let children = children.clone();
        let wishes = wishes.clone();
        let wishes_error = wishes_error.clone();
        let warnings = warnings.clone();
        let breadcrumbs = breadcrumbs.clone();
        let collections = collections.clone();
        let transfer_target_col = transfer_target_col.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with((id, *reload_trigger), move |(wid, _)| {
            let wid = wid.clone();
            loading.set(true);
            spawn_page_task(async move {
                match api::fetch_wishlist(&wid).await {
                    Ok(wl) => {
                        wishlist.set(Some(wl));
                        error.set(None);
                    }
                    Err(err) => {
                        error.set(Some(err));
                        loading.set(false);
                        return;
                    }
                }
                let id = wid.clone();
                children
                    .load(move |page| api::fetch_wishlist_children(&id, page))
                    .await;
                match api::fetch_wishlist_wishes(&wid).await {
                    Ok(wlist) => {
                        wishes.set(wlist);
                        wishes_error.set(None);
                    }
                    Err(err) => wishes_error.set(Some(err)),
                }
                if let Ok(bc) = api::fetch_wishlist_breadcrumbs(&wid).await {
                    breadcrumbs.set(bc);
                }
                let mut failed = Vec::new();
                let cols = api::fetch_all_collections().await;
                let cols = list_or_warning(cols, "collections", &mut failed);
                if transfer_target_col.is_empty() {
                    if let Some(first) = cols.first() {
                        transfer_target_col.set(first.id.clone());
                    }
                }
                collections.set(cols);
                warnings.set(failed);
                loading.set(false);
            })
        });
    }

    let on_delete_wishlist = {
        let id = props.id.clone();
        let wishlist = wishlist.clone();
        let navigator = navigator.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let Some(ref found) = *wishlist else {
                return;
            };
            let request = ConfirmRequest::delete(
                "wishlist",
                &found.name,
                "Everything inside it, at every level, is deleted too.",
                {
                    let id = id.clone();
                    let navigator = navigator.clone();
                    move || {
                        let id = id.clone();
                        let navigator = navigator.clone();
                        async move {
                            api::delete_wishlist(&id).await?;
                            navigator.push(&Route::Wishlists);
                            Ok(())
                        }
                    }
                },
            )
            .with_count({
                let id = id.clone();
                move || {
                    let id = id.clone();
                    async move {
                        Ok(wishlist_impact_text(
                            &api::fetch_wishlist_delete_impact(&id).await?,
                        ))
                    }
                }
            });
            confirm.set(Some(request));
        })
    };

    let on_confirm_transfer = {
        let transfer_wish_id = transfer_wish_id.clone();
        let transfer_target_col = transfer_target_col.clone();
        let navigator = navigator.clone();
        let error = error.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let Some(ref wid) = *transfer_wish_id else {
                return;
            };
            let col_id = (*transfer_target_col).clone();
            if col_id.is_empty() {
                return;
            }
            let wid = wid.clone();
            let navigator = navigator.clone();
            let error = error.clone();
            let transfer_wish_id = transfer_wish_id.clone();
            spawn_local(async move {
                let req = TransferWishRequest {
                    collection: collection_iri(&col_id),
                };
                match api::transfer_wish(&wid, &req).await {
                    Ok(item) => {
                        transfer_wish_id.set(None);
                        navigator.push(&Route::ItemDetail { id: item.id });
                    }
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };

    let page_title = wishlist
        .as_ref()
        .map(|w| w.name.clone())
        .unwrap_or_else(|| "Wishlist".to_string());

    html! {
        <AppLayout title={page_title.clone()}>
            <div data-testid="wishlist-detail">
                if !breadcrumbs.is_empty() {
                    <nav class="breadcrumbs" data-testid="wishlist-breadcrumbs">
                        <Link<Route> to={Route::Wishlists}>{"Wishlists"}</Link<Route>>
                        { for breadcrumbs.iter().map(|bc| {
                            html! {
                                <>
                                    <span>{" / "}</span>
                                    <Link<Route> to={Route::WishlistDetail { id: bc.id.clone() }}>
                                        { &bc.title }
                                    </Link<Route>>
                                </>
                            }
                        }) }
                    </nav>
                }

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error} test_id="wishlist-detail-error">{ err }</Message>
                }

                if *loading {
                    <Skeleton outline={Outline::Grid} label="Loading wishlist..." />
                } else if let Some(ref wl) = *wishlist {
                    <div class="page-header">
                        <h1 data-testid="wishlist-name">{ &wl.name }</h1>
                        <div class="page-actions">
                            <Link<Route> to={Route::WishAdd { id: wl.id.clone() }} classes="btn btn-primary">
                                <span data-testid="add-wish-btn">{"Add Wish"}</span>
                            </Link<Route>>
                            <Link<Route> to={Route::WishlistEdit { id: wl.id.clone() }} classes="btn btn-secondary">
                                <span data-testid="edit-wishlist-btn">{"Edit"}</span>
                            </Link<Route>>
                            <button
                                type="button"
                                class="btn btn-danger"
                                data-testid="delete-wishlist-btn"
                                onclick={on_delete_wishlist}
                            >
                                {"Delete"}
                            </button>
                        </div>
                    </div>

                    if !children.list().is_known_empty() {
                        <section class="section">
                            <h2>{"Sub-wishlists"}</h2>
                            { children.view("sub-wishlists", Html::default(), |children| html! {
                                <div class="card-grid" data-testid="wishlist-children-grid">
                                    { for children.iter().map(|child| {
                                        let cid = child.id.clone();
                                        let bg = format!("background-color: #{};", child.color);
                                        html! {
                                            <Link<Route> to={Route::WishlistDetail { id: cid }} classes="entity-card">
                                                <div>
                                                    if let Some(ref img) = child.image {
                                                        <img loading="lazy" class="card-thumb" src={format!("/{img}")} alt={child.name.clone()} />
                                                    } else {
                                                        <div class="card-color-banner" style={bg}>
                                                            { child.name.chars().next().unwrap_or('W').to_uppercase().to_string() }
                                                        </div>
                                                    }
                                                    <div class="card-body">
                                                        <div class="card-title">{ &child.name }</div>
                                                        { view_visibility_icon(&child.final_visibility) }
                                                    </div>
                                                </div>
                                            </Link<Route>>
                                        }
                                    }) }
                                </div>
                            }) }
                        </section>
                    }

                    if let Some(ref active_wish_id) = *transfer_wish_id {
                        <form
                            class="config-panel"
                            onsubmit={on_confirm_transfer}
                            data-testid="transfer-wish-panel"
                        >
                            <h2>{"Transfer Wish to Collection"}</h2>
                            { view_warnings(&warnings) }
                            <div class="form-group">
                                <label for="transfer-col-select">{"Target Collection"}</label>
                                <select
                                    id="transfer-col-select"
                                    data-testid="transfer-collection-select"
                                    value={(*transfer_target_col).clone()}
                                    onchange={{
                                        let transfer_target_col = transfer_target_col.clone();
                                        Callback::from(move |e: Event| {
                                            let sel: HtmlSelectElement = e.target_unchecked_into();
                                            transfer_target_col.set(sel.value());
                                        })
                                    }}
                                >
                                    { for collections.iter().map(|col| {
                                        html! {
                                            <option
                                                value={col.id.clone()}
                                                selected={*transfer_target_col == col.id}
                                            >
                                                { &col.title }
                                            </option>
                                        }
                                    }) }
                                </select>
                            </div>
                            <div class="form-actions">
                                <button
                                    type="submit"
                                    class="btn btn-primary"
                                    data-testid="transfer-confirm-btn"
                                >
                                    {"Confirm Transfer"}
                                </button>
                                <button
                                    type="button"
                                    class="btn btn-secondary"
                                    onclick={{
                                        let transfer_wish_id = transfer_wish_id.clone();
                                        let _ = active_wish_id;
                                        Callback::from(move |_| transfer_wish_id.set(None))
                                    }}
                                >
                                    {"Cancel"}
                                </button>
                            </div>
                        </form>
                    }

                    <section class="section">
                        <h2>{"Wishes"}</h2>
                        if let Some(ref err) = *wishes_error {
                            <Message kind={MessageKind::Error} test_id="wishes-load-error">
                                { format!("The list of wishes could not be loaded: {err}") }
                            </Message>
                        } else if wishes.is_empty() {
                            <Empty title="No wishes in this wishlist yet." test_id="wishes-empty" />
                        } else {
                            <div class="wishes-list" data-testid="wishes-list">
                                { for wishes.iter().enumerate().map(|(idx, wish)| {
                                    let wish_id = wish.id.clone();
                                    let wl_id = wl.id.clone();
                                    let count = wishes.len();

                                    let on_move_up = {
                                        let wishes = wishes.clone();
                                        let wl_id = wl_id.clone();
                                        let error = error.clone();
                                        Callback::from(move |_| {
                                            if idx == 0 {
                                                return;
                                            }
                                            let mut ids: Vec<String> = wishes.iter().map(|w| w.id.clone()).collect();
                                            ids.swap(idx, idx - 1);
                                            let wishes = wishes.clone();
                                            let wl_id = wl_id.clone();
                                            let error = error.clone();
                                            spawn_local(async move {
                                                match api::sort_wishlist_wishes(&wl_id, &SortWishesRequest { wish_ids: ids }).await {
                                                    Ok(updated) => wishes.set(updated),
                                                    Err(err) => error.set(Some(err)),
                                                }
                                            });
                                        })
                                    };

                                    let on_move_down = {
                                        let wishes = wishes.clone();
                                        let wl_id = wl_id.clone();
                                        let error = error.clone();
                                        Callback::from(move |_| {
                                            if idx + 1 >= count {
                                                return;
                                            }
                                            let mut ids: Vec<String> = wishes.iter().map(|w| w.id.clone()).collect();
                                            ids.swap(idx, idx + 1);
                                            let wishes = wishes.clone();
                                            let wl_id = wl_id.clone();
                                            let error = error.clone();
                                            spawn_local(async move {
                                                match api::sort_wishlist_wishes(&wl_id, &SortWishesRequest { wish_ids: ids }).await {
                                                    Ok(updated) => wishes.set(updated),
                                                    Err(err) => error.set(Some(err)),
                                                }
                                            });
                                        })
                                    };

                                    let on_open_transfer = {
                                        let transfer_wish_id = transfer_wish_id.clone();
                                        let wid = wish_id.clone();
                                        Callback::from(move |_| transfer_wish_id.set(Some(wid.clone())))
                                    };

                                    let on_delete_wish = {
                                        let id = wish_id.clone();
                                        let name = wish.name.clone();
                                        let reload_trigger = reload_trigger.clone();
                                        let confirm = confirm.clone();
                                        Callback::from(move |_: MouseEvent| {
                                            let id = id.clone();
                                            let reload_trigger = reload_trigger.clone();
                                            confirm.set(Some(ConfirmRequest::delete(
                                                "wish",
                                                &name,
                                                "Its image is deleted too.",
                                                move || {
                                                    let id = id.clone();
                                                    let reload_trigger = reload_trigger.clone();
                                                    async move {
                                                        api::delete_wish(&id).await?;
                                                        reload_trigger.set(*reload_trigger + 1);
                                                        Ok(())
                                                    }
                                                },
                                            )));
                                        })
                                    };

                                    html! {
                                        <div class="wish-card" key={wish_id.clone()} data-testid="wish-card">
                                            if let Some(ref thumb) = wish.image_small_thumbnail {
                                                <img loading="lazy" class="wish-thumb" src={format!("/{thumb}")} alt={wish.name.clone()} />
                                            }
                                            <div class="wish-info">
                                                <div class="wish-title" data-testid="wish-name">{ &wish.name }</div>
                                                if let Some(ref price) = wish.price {
                                                    <div class="wish-price">
                                                        { formats.price(price, wish.currency.as_deref()) }
                                                    </div>
                                                }
                                                if let Some(ref url) = wish.url {
                                                    <div class="wish-url" data-testid="wish-url">
                                                        if is_web_address(url.trim()) {
                                                            <a href={url.clone()} target="_blank" rel="noopener noreferrer">{ url }</a>
                                                        } else {
                                                            { url }
                                                        }
                                                    </div>
                                                }
                                                if let Some(ref comment) = wish.comment {
                                                    <p class="wish-comment">{ comment }</p>
                                                }
                                            </div>
                                            <div class="wish-actions">
                                                <button
                                                    type="button"
                                                    class="btn btn-secondary"
                                                    disabled={idx == 0}
                                                    data-testid="wish-move-up-btn"
                                                    onclick={on_move_up}
                                                >
                                                    {"↑"}
                                                </button>
                                                <button
                                                    type="button"
                                                    class="btn btn-secondary"
                                                    disabled={idx + 1 >= count}
                                                    data-testid="wish-move-down-btn"
                                                    onclick={on_move_down}
                                                >
                                                    {"↓"}
                                                </button>
                                                <button
                                                    type="button"
                                                    class="btn btn-primary"
                                                    data-testid="transfer-wish-btn"
                                                    onclick={on_open_transfer}
                                                >
                                                    {"Transfer to Collection"}
                                                </button>
                                                <Link<Route> to={Route::WishEdit { id: wish_id.clone() }} classes="btn btn-secondary">
                                                    {"Edit"}
                                                </Link<Route>>
                                                <button
                                                    type="button"
                                                    class="btn btn-danger"
                                                    data-testid="delete-wish-btn"
                                                    onclick={on_delete_wish}
                                                >
                                                    {"Delete"}
                                                </button>
                                            </div>
                                        </div>
                                    }
                                }) }
                            </div>
                        }
                    </section>
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}
