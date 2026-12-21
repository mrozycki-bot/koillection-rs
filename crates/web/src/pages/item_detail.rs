use koillection_shared::{extract_id_from_iri, DatumDto, ItemDto};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::datum_display::DatumDisplayList;
use crate::components::layout::AppLayout;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct ItemDetailProps {
    pub id: String,
}

#[function_component(ItemDetailPage)]
pub fn item_detail_page(props: &ItemDetailProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let item = use_state(|| None::<ItemDto>);
    let data = use_state(Vec::<DatumDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let lightbox_open = use_state(|| false);

    {
        let id = props.id.clone();
        let item = item.clone();
        let data = data.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with(id, move |item_id| {
            let item_id = item_id.clone();
            loading.set(true);
            spawn_local(async move {
                match api::fetch_item(&item_id).await {
                    Ok(found) => {
                        item.set(Some(found));
                        error.set(None);
                        if let Ok(datum_list) = api::fetch_item_data(&item_id).await {
                            data.set(datum_list);
                        }
                    }
                    Err(err) => {
                        error.set(Some(err));
                        item.set(None);
                        data.set(Vec::new());
                    }
                }
                loading.set(false);
            });
            || ()
        });
    }

    let on_delete = {
        let id = props.id.clone();
        let item = item.clone();
        let navigator = navigator.clone();
        let error = error.clone();

        Callback::from(move |_| {
            let id = id.clone();
            let col_id = item
                .as_ref()
                .map(|i| extract_id_from_iri(&i.collection).to_string());
            let navigator = navigator.clone();
            let error = error.clone();

            spawn_local(async move {
                match api::delete_item(&id).await {
                    Ok(()) => {
                        if let Some(cid) = col_id {
                            navigator.push(&Route::CollectionDetail { id: cid });
                        } else {
                            navigator.push(&Route::Collections);
                        }
                    }
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };

    let page_title = item
        .as_ref()
        .map(|i| i.name.clone())
        .unwrap_or_else(|| "Item".to_string());

    html! {
        <AppLayout title={page_title}>
            <div data-testid="item-detail">
                if let Some(ref err) = *error {
                    <div class="alert-error">{ err }</div>
                }

                if *loading {
                    <div class="empty-state">{"Loading item..."}</div>
                } else if let Some(ref it) = *item {
                    { render_item_content(it, &data, &lightbox_open, &on_delete) }
                }
            </div>
        </AppLayout>
    }
}

fn render_item_content(
    it: &ItemDto,
    data: &[DatumDto],
    lightbox_open: &UseStateHandle<bool>,
    on_delete: &Callback<MouseEvent>,
) -> Html {
    let col_id = extract_id_from_iri(&it.collection).to_string();
    let item_id = it.id.clone();
    let display_img = it.image_large_thumbnail.as_deref().or(it.image.as_deref());
    let full_img = it.image.clone();

    html! {
        <>
            <nav class="breadcrumbs">
                <Link<Route> to={Route::Collections}>{"Collections"}</Link<Route>>
                <span>{"/"}</span>
                <Link<Route> to={Route::CollectionDetail { id: col_id }}>
                    {"Back to Collection"}
                </Link<Route>>
            </nav>

            <div class="page-header">
                <div>
                    <h2 data-testid="item-name">{ &it.name }</h2>
                    <span class={format!("badge badge-{}", it.final_visibility)}>
                        { &it.final_visibility }
                    </span>
                </div>
                <div class="page-actions">
                    <Link<Route>
                        to={Route::ItemEdit { id: item_id }}
                        classes="btn btn-secondary"
                    >
                        <span data-testid="edit-item-btn">{"Edit"}</span>
                    </Link<Route>>
                    <button
                        type="button"
                        class="btn btn-danger"
                        data-testid="delete-item-btn"
                        onclick={on_delete.clone()}
                    >
                        {"Delete"}
                    </button>
                </div>
            </div>

            <div class="card">
                <div class="item-detail-layout">
                    <div>
                        if let Some(img) = display_img {
                            <img
                                src={format!("/{img}")}
                                alt={it.name.clone()}
                                class="item-detail-image"
                                data-testid="item-image"
                                onclick={{
                                    let lightbox_open = lightbox_open.clone();
                                    Callback::from(move |_| lightbox_open.set(true))
                                }}
                            />
                        } else {
                            <div class="empty-state">{"No image"}</div>
                        }
                    </div>
                    <div>
                        <p data-testid="item-quantity">
                            <strong>{"Quantity: "}</strong>
                            { it.quantity }
                        </p>
                        if let Some(ref desc) = it.description {
                            <p style="margin-top: 0.75rem;" data-testid="item-description">
                                <strong>{"Description: "}</strong>
                                { desc }
                            </p>
                        }
                    </div>
                </div>
            </div>

            <DatumDisplayList data={data.to_vec()} />

            if **lightbox_open {
                if let Some(ref img) = full_img {
                    <div
                        class="lightbox-overlay"
                        data-testid="item-lightbox"
                        onclick={{
                            let lightbox_open = lightbox_open.clone();
                            Callback::from(move |_| lightbox_open.set(false))
                        }}
                    >
                        <img src={format!("/{img}")} alt={it.name.clone()} />
                    </div>
                }
            }
        </>
    }
}
