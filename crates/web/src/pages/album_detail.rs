use koillection_shared::{AlbumDto, BreadcrumbItem, PhotoDto};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::layout::AppLayout;
use crate::components::marks::view_visibility_icon;
use crate::components::page_task::spawn_page_task;
use crate::components::paged_list::use_paged_list;
use crate::components::states::{Empty, Message, MessageKind, Outline, Skeleton};
use crate::formats::use_formats;
use crate::logic::delete_texts::album_impact_text;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct AlbumDetailProps {
    pub id: String,
}

#[function_component(AlbumDetailPage)]
pub fn album_detail_page(props: &AlbumDetailProps) -> Html {
    let formats = use_formats();
    let navigator = use_navigator().expect("Navigator must be available");
    let album = use_state(|| None::<AlbumDto>);
    let children = use_paged_list::<AlbumDto>();
    let photos = use_paged_list::<PhotoDto>();
    let breadcrumbs = use_state(Vec::<BreadcrumbItem>::new);
    let lightbox_photo = use_state(|| None::<PhotoDto>);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let reload_trigger = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);

    {
        let id = props.id.clone();
        let album = album.clone();
        let children = children.clone();
        let photos = photos.clone();
        let breadcrumbs = breadcrumbs.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with((id, *reload_trigger), move |(aid, _)| {
            let aid = aid.clone();
            loading.set(true);
            spawn_page_task(async move {
                match api::fetch_album(&aid).await {
                    Ok(a) => {
                        album.set(Some(a));
                        error.set(None);
                    }
                    Err(err) => {
                        error.set(Some(err));
                        loading.set(false);
                        return;
                    }
                }
                let id = aid.clone();
                children
                    .load(move |page| api::fetch_album_children(&id, page))
                    .await;
                let id = aid.clone();
                photos
                    .load(move |page| api::fetch_album_photos(&id, page))
                    .await;
                if let Ok(bc) = api::fetch_album_breadcrumbs(&aid).await {
                    breadcrumbs.set(bc);
                }
                loading.set(false);
            })
        });
    }

    let on_delete_album = {
        let id = props.id.clone();
        let album = album.clone();
        let navigator = navigator.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let Some(ref found) = *album else {
                return;
            };
            let request = ConfirmRequest::delete(
                "album",
                &found.title,
                "Everything inside it, at every level, is deleted too.",
                {
                    let id = id.clone();
                    let navigator = navigator.clone();
                    move || {
                        let id = id.clone();
                        let navigator = navigator.clone();
                        async move {
                            api::delete_album(&id).await?;
                            navigator.push(&Route::Albums);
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
                        Ok(album_impact_text(
                            &api::fetch_album_delete_impact(&id).await?,
                        ))
                    }
                }
            });
            confirm.set(Some(request));
        })
    };

    let page_title = album
        .as_ref()
        .map(|a| a.title.clone())
        .unwrap_or_else(|| "Album".to_string());

    html! {
        <AppLayout title={page_title.clone()}>
            <div data-testid="album-detail">
                if !breadcrumbs.is_empty() {
                    <nav class="breadcrumbs" data-testid="album-breadcrumbs">
                        <Link<Route> to={Route::Albums}>{"Albums"}</Link<Route>>
                        { for breadcrumbs.iter().map(|bc| {
                            html! {
                                <>
                                    <span>{" / "}</span>
                                    <Link<Route> to={Route::AlbumDetail { id: bc.id.clone() }}>
                                        { &bc.title }
                                    </Link<Route>>
                                </>
                            }
                        }) }
                    </nav>
                }

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error} test_id="album-detail-error">{ err }</Message>
                }

                if *loading {
                    <Skeleton outline={Outline::Grid} label="Loading album..." />
                } else if let Some(ref alb) = *album {
                    <div class="page-header">
                        <h1 data-testid="album-title">{ &alb.title }</h1>
                        <div class="page-actions">
                            <Link<Route> to={Route::PhotoAdd { id: alb.id.clone() }} classes="btn btn-primary">
                                <span data-testid="add-photo-btn">{"Add Photo"}</span>
                            </Link<Route>>
                            <Link<Route> to={Route::AlbumEdit { id: alb.id.clone() }} classes="btn btn-secondary">
                                <span data-testid="edit-album-btn">{"Edit"}</span>
                            </Link<Route>>
                            <button
                                type="button"
                                class="btn btn-danger"
                                data-testid="delete-album-btn"
                                onclick={on_delete_album}
                            >
                                {"Delete"}
                            </button>
                        </div>
                    </div>

                    if !children.list().is_known_empty() {
                        <section class="section">
                            <h2>{"Sub-albums"}</h2>
                            { children.view("sub-albums", Html::default(), |children| html! {
                                <div class="card-grid" data-testid="album-children-grid">
                                    { for children.iter().map(|child| {
                                        let cid = child.id.clone();
                                        let bg = format!("background-color: #{};", child.color);
                                        html! {
                                            <Link<Route> to={Route::AlbumDetail { id: cid }} classes="entity-card">
                                                <div>
                                                    if let Some(ref img) = child.image {
                                                        <img loading="lazy" class="card-thumb" src={format!("/{img}")} alt={child.title.clone()} />
                                                    } else {
                                                        <div class="card-color-banner" style={bg}>
                                                            { child.title.chars().next().unwrap_or('A').to_uppercase().to_string() }
                                                        </div>
                                                    }
                                                    <div class="card-body">
                                                        <div class="card-title">{ &child.title }</div>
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

                    <section class="section">
                        <h2>{"Photos"}</h2>
                        { photos.view(
                            "photos",
                            html! {
                                <Empty
                                    title="No photos in this album yet."
                                    test_id="photos-empty"
                                />
                            },
                            |photos| html! {
                                <div class="card-grid" data-testid="photos-grid">
                                    { for photos.iter().map(|photo| {
                                        let photo_id = photo.id.clone();
                                        let photo_for_lb = photo.clone();
                                        let on_open_lb = {
                                            let lightbox_photo = lightbox_photo.clone();
                                            Callback::from(move |_| lightbox_photo.set(Some(photo_for_lb.clone())))
                                        };
                                        let on_delete_photo = {
                                            let id = photo_id.clone();
                                            let name = photo.title.clone();
                                            let reload_trigger = reload_trigger.clone();
                                            let confirm = confirm.clone();
                                            Callback::from(move |_: MouseEvent| {
                                                let id = id.clone();
                                                let reload_trigger = reload_trigger.clone();
                                                confirm.set(Some(ConfirmRequest::delete(
                                                    "photo",
                                                    &name,
                                                    "The image file is deleted too.",
                                                    move || {
                                                        let id = id.clone();
                                                        let reload_trigger = reload_trigger.clone();
                                                        async move {
                                                            api::delete_photo(&id).await?;
                                                            reload_trigger.set(*reload_trigger + 1);
                                                            Ok(())
                                                        }
                                                    },
                                                )));
                                            })
                                        };

                                        html! {
                                            <div class="entity-card" key={photo_id.clone()} data-testid="photo-card">
                                                if let Some(ref thumb) = photo.image_small_thumbnail {
                                                    <img
                                                        loading="lazy"
                                                        class="card-thumb clickable"
                                                        src={format!("/{thumb}")}
                                                        alt={photo.title.clone()}
                                                        onclick={on_open_lb}
                                                    />
                                                }
                                                <div class="card-body">
                                                    <div class="card-title" data-testid="photo-title">{ &photo.title }</div>
                                                    if let Some(ref place) = photo.place {
                                                        <div class="card-meta">{ place }</div>
                                                    }
                                                    if let Some(ref taken) = photo.taken_at {
                                                        <div class="card-meta">{ formats.day(taken) }</div>
                                                    }
                                                    if let Some(ref comment) = photo.comment {
                                                        <p class="card-meta">{ comment }</p>
                                                    }
                                                    <div class="card-actions">
                                                        <Link<Route> to={Route::PhotoEdit { id: photo_id.clone() }} classes="btn btn-secondary">
                                                            {"Edit"}
                                                        </Link<Route>>
                                                        <button
                                                            type="button"
                                                            class="btn btn-danger"
                                                            data-testid="delete-photo-btn"
                                                            onclick={on_delete_photo}
                                                        >
                                                            {"Delete"}
                                                        </button>
                                                    </div>
                                                </div>
                                            </div>
                                        }
                                    }) }
                                </div>
                            },
                        ) }
                    </section>

                    if let Some(ref lb) = *lightbox_photo {
                        <div
                            class="lightbox-overlay"
                            data-testid="photo-lightbox"
                            onclick={{
                                let lightbox_photo = lightbox_photo.clone();
                                Callback::from(move |_| lightbox_photo.set(None))
                            }}
                        >
                            <div class="lightbox-content">
                                if let Some(ref img) = lb.image {
                                    <img src={format!("/{img}")} alt={lb.title.clone()} />
                                }
                                <div class="lightbox-caption">{ &lb.title }</div>
                            </div>
                        </div>
                    }
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}
