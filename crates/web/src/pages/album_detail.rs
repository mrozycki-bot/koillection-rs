use koillection_shared::{AlbumDto, BreadcrumbItem, PhotoDto};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{ButtonKind, LinkButton};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::entry_grid::{view_cover, view_round_grid};
use crate::components::entry_table::EntryRow;
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::marks::view_visibility;
use crate::components::menu::Menu;
use crate::components::name_filter::{use_name_filter, view_no_match};
use crate::components::nav_link::NavLink;
use crate::components::page_head::{PageHead, SectionHead};
use crate::components::page_task::spawn_page_task;
use crate::components::paged_list::use_paged_list;
use crate::components::photo_grid::{period, PhotoGrid};
use crate::components::states::{Empty, LoadError, Outline, Skeleton};
use crate::formats::use_formats;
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

    let view_photos = |photos: &[PhotoDto]| {
        html! { <PhotoGrid photos={photos.to_vec()} on_delete={on_delete_photo.clone()} /> }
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
                                let rows: Vec<_> = children.iter().map(album_row).collect();
                                let grid = "album-children-grid";
                                view_round_grid(&rows, true, grid, "album-card", &formats)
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
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

/// An album on the pages of its owner.
pub fn album_row(album: &AlbumDto) -> EntryRow {
    let id = album.id.clone();
    EntryRow::album(album, Route::AlbumDetail { id })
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
