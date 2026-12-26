use koillection_shared::{AlbumDto, BreadcrumbItem, PhotoDto};
use web_sys::HtmlImageElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{ButtonKind, LinkButton};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::entry_grid::{view_cover, view_round_grid};
use crate::components::entry_table::EntryRow;
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::marks::{view_visibility, view_visibility_icon};
use crate::components::menu::Menu;
use crate::components::name_filter::{use_name_filter, view_no_match};
use crate::components::nav_link::NavLink;
use crate::components::page_head::{PageHead, SectionHead};
use crate::components::page_task::spawn_page_task;
use crate::components::paged_list::use_paged_list;
use crate::components::picture_viewer::{Picture, PictureViewer};
use crate::components::states::{Empty, LoadError, Outline, Skeleton};
use crate::formats::{use_formats, Formats};
use crate::i18n::Counted;
use crate::logic::delete_texts::album_impact_text;
use crate::logic::paging::filtered_page;
use crate::navigation::{entry_crumbs, Crumb};
use crate::router::{ParentQuery, Route};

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
    let filter = use_name_filter();
    // The filter of the shown photos, and the facts about all photos
    let shown_filter = use_state(String::new);
    let count = use_state(|| None::<usize>);
    let days = use_state(|| None::<String>);
    // The value of `reload_trigger` that the album was loaded for
    let loaded = use_state(|| None::<u32>);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let reload_trigger = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);
    let enlarged = use_state(|| None::<usize>);

    {
        let album = album.clone();
        let children = children.clone();
        let breadcrumbs = breadcrumbs.clone();
        let loaded = loaded.clone();
        let loading = loading.clone();
        let error = error.clone();
        use_effect_with((props.id.clone(), *reload_trigger), move |(id, reload)| {
            let id = id.clone();
            let reload = *reload;
            spawn_page_task(async move {
                match api::fetch_album(&id).await {
                    Ok(found) => {
                        album.set(Some(found));
                        error.set(None);
                    }
                    Err(err) => {
                        error.set(Some(err));
                        album.set(None);
                        loading.set(false);
                        return;
                    }
                }
                if let Ok(crumbs) = api::fetch_album_breadcrumbs(&id).await {
                    breadcrumbs.set(crumbs);
                }
                children
                    .replace(move |page| api::fetch_album_children(&id, page))
                    .await;
                // Starts the loading of the photos
                loaded.set(Some(reload));
            })
        });
    }

    {
        let id = props.id.clone();
        let photos = photos.clone();
        let shown_filter = shown_filter.clone();
        let count = count.clone();
        let days = days.clone();
        let loading = loading.clone();
        let formats = formats.clone();
        let is_loaded = *loaded == Some(*reload_trigger);
        use_effect_with(
            (is_loaded, *reload_trigger, filter.applied().to_string()),
            move |(is_loaded, _, filter)| {
                let filter = filter.clone();
                let task = is_loaded.then(|| {
                    spawn_page_task(async move {
                        let text = filter.clone();
                        photos
                            .replace(move |page| {
                                let id = id.clone();
                                let name: fn(&PhotoDto) -> &str = |photo| &photo.title;
                                filtered_page(text.clone(), page, name, move |page| {
                                    api::fetch_album_photos(&id, page)
                                })
                            })
                            .await;
                        if filter.is_empty() {
                            let list = photos.list();
                            count.set(list.total());
                            let all = (!list.has_more()).then(|| list.entries());
                            days.set(all.and_then(|all| period(all, &formats)));
                        }
                        shown_filter.set(filter);
                        loading.set(false);
                    })
                });
                move || {
                    if let Some(cancel) = task {
                        cancel();
                    }
                }
            },
        );
    }

    let on_reload = {
        let reload_trigger = reload_trigger.clone();
        Callback::from(move |()| reload_trigger.set(*reload_trigger + 1))
    };
    let on_delete = {
        let id = props.id.clone();
        let album = album.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let Some(found) = &*album else { return };
            let navigator = navigator.clone();
            let on_deleted = Callback::from(move |()| navigator.push(&Route::Albums));
            confirm.set(Some(delete_album_request(&id, &found.title, on_deleted)));
        })
    };
    let on_delete_photo = {
        let confirm = confirm.clone();
        let on_reload = on_reload.clone();
        Callback::from(move |photo: PhotoDto| {
            let id = photo.id;
            let on_reload = on_reload.clone();
            confirm.set(Some(ConfirmRequest::delete(
                "photo",
                &photo.title,
                "The image file is deleted too.",
                move || {
                    let id = id.clone();
                    let on_reload = on_reload.clone();
                    async move {
                        api::delete_photo(&id).await?;
                        on_reload.emit(());
                        Ok(())
                    }
                },
            )));
        })
    };

    let title = album
        .as_ref()
        .map_or_else(|| "Album".to_string(), |found| found.title.clone());
    let crumbs = entry_crumbs(
        Crumb::page("nav.albums", Route::Albums),
        &breadcrumbs,
        Some(&props.id),
        |id| Route::AlbumDetail { id },
    );
    let view_add_photo = |test_id: Option<&'static str>| {
        html! {
            <LinkButton
                to={Route::PhotoAdd { id: props.id.clone() }}
                kind={ButtonKind::Main}
                icon={Icon::Plus}
                {test_id}
            >
                {"Add photo"}
            </LinkButton>
        }
    };

    let view_head = |found: &AlbumDto| {
        let photo_count = count.map(|count| formats.count(Counted::Photos, count as i64));
        let mut facts: Vec<Html> = photo_count
            .into_iter()
            .chain((*days).clone())
            .map(|fact| fact.to_html())
            .collect();
        facts.push(view_visibility(&found.final_visibility));
        html! {
            <PageHead
                title={found.title.clone()}
                title_test_id="album-title"
                cover={view_cover(found.image.as_deref(), &found.title, Some(&found.color))}
                {facts}
            >
                { view_add_photo(Some("add-photo-btn")) }
                <Menu
                    label={html! { <>{ Icon::More }<span class="sr">{"More actions"}</span></> }}
                    from_left=true
                    test_id="album-menu"
                >
                    <Link<Route, ParentQuery>
                        to={Route::AlbumAdd}
                        query={Some(ParentQuery { parent: Some(props.id.clone()) })}
                    >
                        { Icon::Plus }
                        <span data-testid="add-subalbum-btn">{"Add album inside"}</span>
                    </Link<Route, ParentQuery>>
                    <NavLink
                        to={Route::AlbumEdit { id: props.id.clone() }}
                        test_id="edit-album-btn"
                    >
                        { Icon::Edit }{"Edit album"}
                    </NavLink>
                    <hr />
                    <button
                        type="button"
                        class="red"
                        onclick={on_delete}
                        data-testid="delete-album-btn"
                    >
                        { Icon::Delete }{"Delete"}
                    </button>
                </Menu>
                if count.is_some_and(|count| count > 1) {
                    { filter.view("Filter photos") }
                }
            </PageHead>
        }
    };

    let on_show = {
        let enlarged = enlarged.clone();
        Callback::from(move |index| enlarged.set(index))
    };
    let pictures: Vec<Picture> = photos
        .list()
        .entries()
        .iter()
        .filter_map(|photo| photo_picture(photo, &formats))
        .collect();
    let view_photos = |photos: &[PhotoDto]| {
        let mut with_picture = 0;
        html! {
            <ul class="photos" data-testid="photos-grid">
                { for photos.iter().map(|photo| {
                    let on_open = photo.image.is_some().then(|| {
                        let index = with_picture;
                        with_picture += 1;
                        on_show.reform(move |()| Some(index))
                    });
                    html! {
                        <PhotoTile
                            key={photo.id.clone()}
                            photo={photo.clone()}
                            {on_open}
                            on_delete={on_delete_photo.clone()}
                        />
                    }
                }) }
            </ul>
        }
    };
    let empty = if shown_filter.is_empty() {
        html! {
            <Empty title="No photos yet" text="Add the first one." test_id="photos-empty">
                { view_add_photo(None) }
            </Empty>
        }
    } else {
        view_no_match()
    };

    html! {
        <AppLayout {title} {crumbs}>
            <div data-testid="album-detail">
                if let Some(ref err) = *error {
                    <LoadError
                        text={format!("The album could not be loaded: {err}")}
                        on_retry={on_reload}
                        test_id="album-detail-error"
                    />
                } else if let Some(found) = (*album).as_ref().filter(|_| !*loading) {
                    { view_head(found) }
                    // The filter is for photos only
                    if shown_filter.is_empty() && !children.list().is_known_empty() {
                        <section>
                            <SectionHead title="Albums inside" />
                            { children.view("sub-albums", Html::default(), |children| {
                                let rows: Vec<_> = children.iter().map(EntryRow::album).collect();
                                view_round_grid(&rows, true, "album-children-grid", "album-card")
                            }) }
                        </section>
                    }
                    <section>
                        <SectionHead title="Photos" />
                        { photos.view("photos", empty, view_photos) }
                    </section>
                } else {
                    <Skeleton outline={Outline::Grid} label="Loading album..." />
                }
                <PictureViewer
                    {pictures}
                    shown={*enlarged}
                    {on_show}
                    test_id="photo-lightbox"
                />
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct PhotoTileProps {
    photo: PhotoDto,
    /// `None` if the photo has no image.
    on_open: Option<Callback<()>>,
    on_delete: Callback<PhotoDto>,
}

/// A photo in a row of the same height. Its width follows the shape of the image, which is known
/// only after the browser has loaded it.
#[function_component(PhotoTile)]
fn photo_tile(props: &PhotoTileProps) -> Html {
    let formats = use_formats();
    let photo = &props.photo;
    let shape = use_state_eq(|| None::<f64>);
    let onload = {
        let shape = shape.clone();
        Callback::from(move |e: Event| {
            let image: HtmlImageElement = e.target_unchecked_into();
            let (width, height) = (image.natural_width(), image.natural_height());
            if width > 0 && height > 0 {
                shape.set(Some(f64::from(width) / f64::from(height)));
            }
        })
    };
    let onclick = props
        .on_open
        .clone()
        .map(|on_open| on_open.reform(|_: MouseEvent| ()));
    let on_delete = {
        let photo = photo.clone();
        props.on_delete.reform(move |_: MouseEvent| photo.clone())
    };
    let image = photo
        .image_small_thumbnail
        .as_ref()
        .or(photo.image.as_ref());
    let text = html! {
        <span class="name">
            <b data-testid="photo-title">{ &photo.title }</b>
            { view_visibility_icon(&photo.final_visibility) }
            { for place_and_day(photo, &formats).map(|text| html! { <small>{ text }</small> }) }
        </span>
    };
    html! {
        <li style={shape.map(|shape| format!("--shape: {shape:.3}"))} data-testid="photo-card">
            if let Some(image) = image {
                <button type="button" class="open" {onclick}>
                    <img loading="lazy" src={format!("/{image}")} alt="" {onload} />
                    { text }
                </button>
            } else {
                <NavLink to={Route::PhotoEdit { id: photo.id.clone() }} class="open">
                    { view_cover(None, &photo.title, None) }
                    { text }
                </NavLink>
            }
            <Menu
                label={html! {
                    <>
                        { Icon::More }
                        <span class="sr">{ format!("Actions for {}", photo.title) }</span>
                    </>
                }}
                plain=true
                test_id="photo-menu"
            >
                <NavLink to={Route::PhotoEdit { id: photo.id.clone() }} test_id="edit-photo-btn">
                    { Icon::Edit }{"Edit"}
                </NavLink>
                <hr />
                <button
                    type="button"
                    class="red"
                    onclick={on_delete}
                    data-testid="delete-photo-btn"
                >
                    { Icon::Delete }{"Delete"}
                </button>
            </Menu>
        </li>
    }
}

fn place_and_day(photo: &PhotoDto, formats: &Formats) -> Option<String> {
    let place = photo.place.clone().filter(|place| !place.trim().is_empty());
    let day = photo.taken_at.as_ref().map(|taken| formats.day(taken));
    let parts: Vec<String> = place.into_iter().chain(day).collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn photo_picture(photo: &PhotoDto, formats: &Formats) -> Option<Picture> {
    let comment = photo
        .comment
        .as_ref()
        .filter(|text| !text.trim().is_empty());
    let place_and_day = place_and_day(photo, formats);
    let about = if comment.is_none() && place_and_day.is_none() {
        Html::default()
    } else {
        html! {
            <>
                { for place_and_day.map(|text| html! { <p>{ text }</p> }) }
                { for comment.map(|text| html! { <p>{ text }</p> }) }
            </>
        }
    };
    Some(Picture {
        field: None,
        title: photo.title.clone().into(),
        path: photo.image.clone()?,
        about,
    })
}

/// The first and the last day on which the photos were taken.
fn period(photos: &[PhotoDto], formats: &Formats) -> Option<String> {
    let taken = || photos.iter().filter_map(|photo| photo.taken_at.as_deref());
    let (first, last) = (taken().min()?, taken().max()?);
    let (first, last) = (formats.day(first), formats.day(last));
    Some(if first == last {
        first
    } else {
        format!("{first} – {last}")
    })
}

pub fn delete_album_request(id: &str, title: &str, on_deleted: Callback<()>) -> ConfirmRequest {
    let id = id.to_string();
    ConfirmRequest::delete(
        "album",
        title,
        "Everything inside it, at every level, is deleted too.",
        {
            let id = id.clone();
            move || {
                let id = id.clone();
                let on_deleted = on_deleted.clone();
                async move {
                    api::delete_album(&id).await?;
                    on_deleted.emit(());
                    Ok(())
                }
            }
        },
    )
    .with_count(move || {
        let id = id.clone();
        async move {
            Ok(album_impact_text(
                &api::fetch_album_delete_impact(&id).await?,
            ))
        }
    })
}
