//! The photos of an album in rows.

use koillection_shared::PhotoDto;
use web_sys::HtmlImageElement;
use yew::prelude::*;

use super::entry_grid::view_cover;
use super::icon::Icon;
use super::marks::view_visibility_icon;
use super::menu::Menu;
use super::nav_link::NavLink;
use super::picture_viewer::{Picture, PictureViewer};
use crate::formats::{use_formats, Formats};
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct PhotoGridProps {
    pub photos: Vec<PhotoDto>,
    /// Asks whether to delete a photo. Without it, the page is for visitors, who see neither marks
    /// nor actions.
    #[prop_or_default]
    pub on_delete: Option<Callback<PhotoDto>>,
}

/// The photos of an album, which can be enlarged.
#[function_component(PhotoGrid)]
pub fn photo_grid(props: &PhotoGridProps) -> Html {
    let formats = use_formats();
    let enlarged = use_state(|| None::<usize>);
    let on_show = {
        let enlarged = enlarged.clone();
        Callback::from(move |index| enlarged.set(index))
    };
    let pictures: Vec<Picture> = props
        .photos
        .iter()
        .filter_map(|photo| photo_picture(photo, &formats))
        .collect();
    let mut with_picture = 0;
    html! {
        <>
            <ul class="photos" data-testid="photos-grid">
                { for props.photos.iter().map(|photo| {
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
                            on_delete={props.on_delete.clone()}
                        />
                    }
                }) }
            </ul>
            <PictureViewer
                {pictures}
                shown={*enlarged}
                {on_show}
                test_id="photo-lightbox"
            />
        </>
    }
}

#[derive(Properties, PartialEq)]
struct PhotoTileProps {
    photo: PhotoDto,
    /// `None` if the photo has no image.
    on_open: Option<Callback<()>>,
    on_delete: Option<Callback<PhotoDto>>,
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
    let image = photo
        .image_small_thumbnail
        .as_ref()
        .or(photo.image.as_ref());
    let text = html! {
        <span class="name">
            <b data-testid="photo-title">{ &photo.title }</b>
            if props.on_delete.is_some() {
                { view_visibility_icon(&photo.final_visibility) }
            }
            { for place_and_day(photo, &formats).map(|text| html! { <small>{ text }</small> }) }
        </span>
    };
    let cover = || view_cover(None, &photo.title, None);
    html! {
        <li style={shape.map(|shape| format!("--shape: {shape:.3}"))} data-testid="photo-card">
            if let Some(image) = image {
                <button type="button" class="open" {onclick}>
                    <img loading="lazy" src={format!("/{image}")} alt="" {onload} />
                    { text }
                </button>
            } else if props.on_delete.is_some() {
                <NavLink to={Route::PhotoEdit { id: photo.id.clone() }} class="open">
                    { cover() }
                    { text }
                </NavLink>
            } else {
                <span class="open">{ cover() }{ text }</span>
            }
            if let Some(on_delete) = &props.on_delete {
                { view_actions(photo, on_delete) }
            }
        </li>
    }
}

fn view_actions(photo: &PhotoDto, on_delete: &Callback<PhotoDto>) -> Html {
    let on_delete = {
        let photo = photo.clone();
        on_delete.reform(move |_: MouseEvent| photo.clone())
    };
    html! {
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
pub fn period(photos: &[PhotoDto], formats: &Formats) -> Option<String> {
    let taken = || photos.iter().filter_map(|photo| photo.taken_at.as_deref());
    let (first, last) = (taken().min()?, taken().max()?);
    let (first, last) = (formats.day(first), formats.day(last));
    Some(if first == last {
        first
    } else {
        format!("{first} – {last}")
    })
}
