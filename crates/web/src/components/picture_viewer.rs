use gloo_events::EventListener;
use koillection_shared::DatumDto;
use wasm_bindgen::JsCast;
use web_sys::KeyboardEvent;
use yew::prelude::*;

use super::button::Button;
use super::dialog::Dialog;
use super::field_list::FieldList;
use super::icon::Icon;

/// A shorter movement of a finger is not a swipe.
const SWIPE_PX: i32 = 50;

#[derive(Clone, PartialEq)]
pub struct Picture {
    /// The field that it belongs to, or `None` for the picture of the whole entry.
    pub field: Option<String>,
    pub title: AttrValue,
    pub path: String,
    /// More about the picture, below it.
    pub about: Html,
}

/// All pictures among the fields.
pub fn field_pictures(fields: &[DatumDto]) -> impl Iterator<Item = Picture> + '_ {
    fields.iter().filter_map(|field| {
        let is_picture = matches!(field.datum_type.as_str(), "image" | "sign");
        Some(Picture {
            field: Some(field.id.clone()),
            title: field.label.clone().unwrap_or_default().into(),
            path: field.image.clone().filter(|_| is_picture)?,
            about: Html::default(),
        })
    })
}

/// The picture `step` places after `current`. After the last one comes the first.
fn neighbour(current: usize, step: isize, count: usize) -> usize {
    current
        .checked_add_signed(step)
        .map_or(
            count.saturating_sub(1),
            |next| {
                if next < count {
                    next
                } else {
                    0
                }
            },
        )
}

#[derive(Properties, PartialEq)]
pub struct PictureViewerProps {
    pub pictures: Vec<Picture>,
    /// Index of the picture to show, or `None` while the viewer is closed.
    pub shown: Option<usize>,
    pub on_show: Callback<Option<usize>>,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

/// Shows one of the pictures as large as possible, with a way to the others.
#[function_component(PictureViewer)]
pub fn picture_viewer(props: &PictureViewerProps) -> Html {
    let count = props.pictures.len();
    let index = props.shown.filter(|index| *index < count);
    let step = {
        let on_show = props.on_show.clone();
        Callback::from(move |step: isize| {
            if let Some(index) = index.filter(|_| count > 1) {
                on_show.emit(Some(neighbour(index, step, count)));
            }
        })
    };

    // On the document, because a click on the picture takes the focus out of the dialog
    use_effect_with((index, step.clone()), |(index, step)| {
        let step = step.clone();
        let listener = index.map(|_| {
            EventListener::new(&gloo_utils::document(), "keydown", move |event| {
                let key = event.dyn_ref::<KeyboardEvent>().map(KeyboardEvent::key);
                match key.as_deref() {
                    Some("ArrowLeft") => step.emit(-1),
                    Some("ArrowRight") => step.emit(1),
                    _ => {}
                }
            })
        });
        move || drop(listener)
    });

    let swipe_start = use_mut_ref(|| None::<i32>);
    let onpointerdown = {
        let swipe_start = swipe_start.clone();
        Callback::from(move |e: PointerEvent| {
            swipe_start.replace(e.is_primary().then(|| e.client_x()));
        })
    };
    let onpointerup = {
        let step = step.clone();
        Callback::from(move |e: PointerEvent| {
            let Some(start) = swipe_start.take() else {
                return;
            };
            let moved = e.client_x() - start;
            if moved.abs() >= SWIPE_PX {
                step.emit(if moved > 0 { -1 } else { 1 });
            }
        })
    };

    let picture = index.and_then(|index| props.pictures.get(index));
    let close = props.on_show.reform(|_: MouseEvent| None);
    html! {
        <Dialog
            id="picture"
            class="viewer"
            open={picture.is_some()}
            title={picture.map(|picture| picture.title.clone()).unwrap_or_default()}
            on_close={props.on_show.reform(|()| None)}
            test_id={props.test_id.clone()}
        >
            <Button icon={Icon::Close} icon_only=true onclick={close}>{"Close"}</Button>
            if let Some(picture) = picture {
                // A new element, so that the picture before does not stay until this one is loaded
                <img
                    key={picture.path.clone()}
                    src={format!("/{}", picture.path)}
                    alt={picture.title.clone()}
                    draggable="false"
                    {onpointerdown}
                    {onpointerup}
                />
            }
            if let Some(picture) = picture.filter(|picture| picture.about != Html::default()) {
                <div class="viewer-about">{ picture.about.clone() }</div>
            }
            if let Some(index) = index.filter(|_| count > 1) {
                <div class="viewer-nav">
                    <Button
                        small=true
                        icon={Icon::Left}
                        onclick={step.reform(|_: MouseEvent| -1)}
                    >
                        {"Previous"}
                    </Button>
                    <span aria-live="polite">{ format!("{} of {count}", index + 1) }</span>
                    <Button small=true onclick={step.reform(|_: MouseEvent| 1)}>
                        {"Next"}{ Icon::Right }
                    </Button>
                </div>
            }
        </Dialog>
    }
}

#[derive(Properties, PartialEq)]
pub struct FieldsWithPicturesProps {
    pub data: Vec<DatumDto>,
}

/// Fields whose pictures can be enlarged.
#[function_component(FieldsWithPictures)]
pub fn fields_with_pictures(props: &FieldsWithPicturesProps) -> Html {
    let shown = use_state(|| None::<usize>);
    let pictures: Vec<Picture> = field_pictures(&props.data).collect();
    let on_show = {
        let shown = shown.clone();
        Callback::from(move |index| shown.set(index))
    };
    html! {
        <>
            <FieldList
                data={props.data.clone()}
                on_picture={show_field_picture(&pictures, &on_show)}
            />
            <PictureViewer {pictures} shown={*shown} {on_show} test_id="datum-lightbox" />
        </>
    }
}

/// For [`FieldList`]: opens the viewer with the picture of a field.
pub fn show_field_picture(
    pictures: &[Picture],
    on_show: &Callback<Option<usize>>,
) -> Callback<String> {
    let pictures = pictures.to_vec();
    on_show.reform(move |id: String| {
        pictures
            .iter()
            .position(|picture| picture.field.as_ref() == Some(&id))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_go_round() {
        assert_eq!(neighbour(0, 1, 3), 1);
        assert_eq!(neighbour(2, 1, 3), 0);
        assert_eq!(neighbour(0, -1, 3), 2);
        assert_eq!(neighbour(1, -1, 3), 0);
    }
}
