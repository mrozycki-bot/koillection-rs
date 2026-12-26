use koillection_shared::{
    extract_id_from_iri, BreadcrumbItem, DatumDto, Feature, ItemDto, ItemNeighboursDto, TagDto,
};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::datum_display::DatumDisplayList;
use crate::components::features::IfFeature;
use crate::components::form_state::{list_or_warning, view_warnings};
use crate::components::item_links::ItemLinks;
use crate::components::layout::AppLayout;
use crate::components::markdown::Markdown;
use crate::components::marks::view_visibility;
use crate::components::page_task::spawn_page_task;
use crate::components::states::{Empty, Message, MessageKind, Outline, Skeleton};
use crate::navigation::{entry_crumbs, Crumb};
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
    let tags = use_state(Vec::<TagDto>::new);
    let related_items = use_state(Vec::<ItemDto>::new);
    let breadcrumbs = use_state(Vec::<BreadcrumbItem>::new);
    let neighbours = use_state(ItemNeighboursDto::default);
    let warnings = use_state(Vec::<String>::new);
    let tag_warnings = use_state(Vec::<String>::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let lightbox_open = use_state(|| false);
    let confirm = use_state(|| None::<ConfirmRequest>);

    {
        let id = props.id.clone();
        let item = item.clone();
        let data = data.clone();
        let tags = tags.clone();
        let related_items = related_items.clone();
        let breadcrumbs = breadcrumbs.clone();
        let neighbours = neighbours.clone();
        let warnings = warnings.clone();
        let tag_warnings = tag_warnings.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with(id, move |item_id| {
            let item_id = item_id.clone();
            loading.set(true);
            spawn_page_task(async move {
                match api::fetch_item(&item_id).await {
                    Ok(found) => {
                        let collection_id = extract_id_from_iri(&found.collection).to_string();
                        item.set(Some(found));
                        error.set(None);
                        // Without the names, there is still the link to all collections
                        if let Ok(trail) = api::fetch_collection_breadcrumbs(&collection_id).await {
                            breadcrumbs.set(trail);
                        }
                        let mut failed = Vec::new();
                        let fields = api::fetch_item_data(&item_id).await;
                        data.set(list_or_warning(fields, "custom fields", &mut failed));
                        // Also when the user has switched tags off, which hides them below. That is
                        // not known yet, and waiting for it would load the page later or twice.
                        let tag_list = api::fetch_item_tags(&item_id).await;
                        let mut tags_failed = Vec::new();
                        tags.set(list_or_warning(tag_list, "tags", &mut tags_failed));
                        tag_warnings.set(tags_failed);
                        let related = api::fetch_item_all_related_items(&item_id).await;
                        related_items.set(list_or_warning(related, "related items", &mut failed));
                        match api::fetch_item_neighbours(&item_id).await {
                            Ok(found) => neighbours.set(found),
                            Err(err) => failed.push(format!(
                                "The previous and next item could not be loaded: {err}"
                            )),
                        }
                        warnings.set(failed);
                    }
                    Err(err) => {
                        error.set(Some(err));
                        item.set(None);
                        data.set(Vec::new());
                        tags.set(Vec::new());
                        related_items.set(Vec::new());
                    }
                }
                loading.set(false);
            })
        });
    }

    let on_delete = {
        let id = props.id.clone();
        let item = item.clone();
        let navigator = navigator.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let Some(ref found) = *item else {
                return;
            };
            let col_id = extract_id_from_iri(&found.collection).to_string();
            let navigator = navigator.clone();
            let on_deleted = Callback::from(move |()| {
                navigator.push(&Route::CollectionDetail { id: col_id.clone() });
            });
            confirm.set(Some(delete_item_request(&id, &found.name, on_deleted)));
        })
    };

    let page_title = item
        .as_ref()
        .map(|i| i.name.clone())
        .unwrap_or_else(|| "Item".to_string());
    let crumbs = entry_crumbs(
        Crumb::page("nav.collections", Route::Collections),
        &breadcrumbs,
        None,
        |id| Route::CollectionDetail { id },
    );

    html! {
        <AppLayout title={page_title} {crumbs}>
            <div data-testid="item-detail">
                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }

                if *loading {
                    <Skeleton outline={Outline::Item} label="Loading item..." />
                } else if let Some(ref it) = *item {
                    { view_warnings(&warnings) }
                    <IfFeature feature={Feature::Tags}>{ view_warnings(&tag_warnings) }</IfFeature>
                    { render_item_content(it, &data, &tags, &related_items, &lightbox_open, &on_delete) }
                    <ItemLinks
                        neighbours={(*neighbours).clone()}
                        route={|id| Route::ItemDetail { id }}
                    />
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

pub fn delete_item_request(id: &str, name: &str, on_deleted: Callback<()>) -> ConfirmRequest {
    let id = id.to_string();
    ConfirmRequest::delete(
        "item",
        name,
        "Its data, images, files and loans are deleted too.",
        move || {
            let id = id.clone();
            let on_deleted = on_deleted.clone();
            async move {
                api::delete_item(&id).await?;
                on_deleted.emit(());
                Ok(())
            }
        },
    )
}

fn render_item_content(
    it: &ItemDto,
    data: &[DatumDto],
    tags: &[TagDto],
    related_items: &[ItemDto],
    lightbox_open: &UseStateHandle<bool>,
    on_delete: &Callback<MouseEvent>,
) -> Html {
    let item_id = it.id.clone();
    let display_img = it.image_large_thumbnail.as_deref().or(it.image.as_deref());
    let full_img = it.image.clone();

    html! {
        <>
            <div class="page-header">
                <div>
                    <h1 data-testid="item-name">{ &it.name }</h1>
                    { view_visibility(&it.final_visibility) }
                </div>
                <div class="page-actions">
                    <IfFeature feature={Feature::Loans}>
                        <Link<Route>
                            to={Route::ItemLoan { id: item_id.clone() }}
                            classes="btn btn-secondary"
                        >
                            <span data-testid="lend-item-btn">{"Lend Item"}</span>
                        </Link<Route>>
                    </IfFeature>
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
                            <Empty title="No image" />
                        }
                    </div>
                    <div>
                        <p data-testid="item-quantity">
                            <strong>{"Quantity: "}</strong>
                            { it.quantity }
                        </p>
                        if let Some(ref desc) = it.description {
                            <div style="margin-top: 0.75rem;" data-testid="item-description">
                                <strong>{"Description:"}</strong>
                                <Markdown text={desc.clone()} />
                            </div>
                        }
                        <IfFeature feature={Feature::Tags}>
                            if !tags.is_empty() {
                                <div style="margin-top: 1rem;" data-testid="item-tags">
                                    <strong>{"Tags:"}</strong>
                                    <div style="display:flex;flex-wrap:wrap;gap:0.4rem;margin-top:0.4rem;">
                                        { for tags.iter().map(|t| {
                                            let tid = t.id.clone();
                                            html! {
                                                <Link<Route>
                                                    to={Route::TagDetail { id: tid }}
                                                    classes="btn btn-secondary btn-sm"
                                                >
                                                    { &t.label }
                                                </Link<Route>>
                                            }
                                        }) }
                                    </div>
                                </div>
                            }
                        </IfFeature>
                    </div>
                </div>
            </div>

            <DatumDisplayList data={data.to_vec()} />

            if !related_items.is_empty() {
                <div class="card" style="margin-top: 1rem;" data-testid="item-related-items">
                    <h2 style="margin-bottom: 0.75rem;">{"Related Items"}</h2>
                    <div style="display:flex;flex-wrap:wrap;gap:0.5rem;">
                        { for related_items.iter().map(|rel| {
                            let rid = rel.id.clone();
                            html! {
                                <Link<Route>
                                    to={Route::ItemDetail { id: rid }}
                                    classes="btn btn-secondary btn-sm"
                                >
                                    { &rel.name }
                                </Link<Route>>
                            }
                        }) }
                    </div>
                </div>
            }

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
