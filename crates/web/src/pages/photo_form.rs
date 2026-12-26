use koillection_shared::{album_iri, PhotoCreateRequest, PhotoDto, PhotoUpdateRequest};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::form_state::{image_error, use_load, use_page_open};
use crate::components::layout::AppLayout;
use crate::components::states::{Message, MessageKind};
use crate::logic::changes::{changed, changed_text, linked_id, non_blank};
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct PhotoFormProps {
    #[prop_or_default]
    pub default_album_id: Option<String>,
    #[prop_or_default]
    pub photo_id: Option<String>,
}

/// The part of the date that the form shows. The time is kept unless the date changes.
fn taken_on(photo: &PhotoDto) -> &str {
    let taken_at = photo.taken_at.as_deref();
    taken_at.and_then(|date| date.get(..10)).unwrap_or_default()
}

#[function_component(PhotoFormPage)]
pub fn photo_form_page(props: &PhotoFormProps) -> Html {
    let loader = {
        let id = props.photo_id.clone();
        let album_id = props.default_album_id.clone().unwrap_or_default();
        use_load(move || {
            let id = id.clone();
            let album_id = album_id.clone();
            async move {
                // A new photo starts with the visibility of its album
                Ok(match id {
                    Some(id) => {
                        let photo = api::fetch_photo(&id).await?;
                        (photo.visibility.clone(), Some(photo))
                    }
                    None => (api::fetch_album(&album_id).await?.visibility, None),
                })
            }
        })
    };
    let title = if props.photo_id.is_some() {
        "Edit Photo"
    } else {
        "Add Photo"
    };

    html! {
        <AppLayout {title}>
            { loader.view(|data| {
                let (visibility, photo) = (*data).clone();
                let album_id = props.default_album_id.clone().unwrap_or_default();
                html! { <PhotoForm {photo} {album_id} {visibility} /> }
            }) }
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct PhotoFormInnerProps {
    /// `None` for a new photo.
    photo: Option<PhotoDto>,
    album_id: String,
    /// The visibility that the form shows at first.
    visibility: String,
}

#[function_component(PhotoForm)]
fn photo_form(props: &PhotoFormInnerProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let initial = |get: fn(&PhotoDto) -> &str, default: &str| {
        props.photo.as_ref().map_or(default, get).to_string()
    };

    // What the server has. A new photo gets it with the first successful request.
    let saved = use_state(|| props.photo.clone());
    let title = use_state(|| initial(|p| &p.title, ""));
    let album_id = use_state(|| initial(|p| linked_id(Some(&p.album)), &props.album_id));
    let comment = use_state(|| initial(|p| p.comment.as_deref().unwrap_or_default(), ""));
    let place = use_state(|| initial(|p| p.place.as_deref().unwrap_or_default(), ""));
    let taken_at = use_state(|| initial(taken_on, ""));
    let visibility = use_state(|| props.visibility.clone());
    let selected_file = use_state(|| None::<File>);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    let on_submit = {
        let saved = saved.clone();
        let title = title.clone();
        let album_id = album_id.clone();
        let comment = comment.clone();
        let place = place.clone();
        let taken_at = taken_at.clone();
        let visibility = visibility.clone();
        let selected_file = selected_file.clone();
        let submitting = submitting.clone();
        let error = error.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let saved = saved.clone();
            let title = title.clone();
            let album_id = album_id.clone();
            let comment = comment.clone();
            let place = place.clone();
            let taken_at = taken_at.clone();
            let visibility = visibility.clone();
            let selected_file = selected_file.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();

            spawn_local(async move {
                let save = async {
                    let photo = if let Some(ref old) = *saved {
                        let req = PhotoUpdateRequest {
                            title: changed(&old.title, &*title),
                            // The form cannot move a photo to another album
                            album: None,
                            comment: changed_text(old.comment.as_deref(), &comment),
                            place: changed_text(old.place.as_deref(), &place),
                            taken_at: changed_text(Some(taken_on(old)), &taken_at),
                            visibility: changed(&old.visibility, &*visibility),
                        };
                        api::update_photo(&old.id, &req).await?
                    } else {
                        let req = PhotoCreateRequest {
                            title: (*title).clone(),
                            album: album_iri(&album_id),
                            comment: non_blank(&comment),
                            place: non_blank(&place),
                            taken_at: non_blank(&taken_at),
                            visibility: Some((*visibility).clone()),
                        };
                        api::create_photo(&req).await?
                    };
                    let album_id = linked_id(Some(&photo.album)).to_string();
                    let id = photo.id.clone();
                    // A retry after a failed upload must not create the photo again
                    saved.set(Some(photo));
                    if let Some(ref file) = *selected_file {
                        api::upload_photo_image(&id, file)
                            .await
                            .map_err(|err| image_error("photo", &err))?;
                    }
                    Ok::<_, String>(album_id)
                };
                match save.await {
                    Ok(id) if page_open.get() => navigator.push(&Route::AlbumDetail { id }),
                    Ok(_) => {}
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let heading = if saved.is_some() {
        "Edit Photo"
    } else {
        "Add Photo"
    };
    let existing_image = saved.as_ref().and_then(|saved| saved.image.as_ref());
    let cancel_route = if album_id.is_empty() {
        Route::Albums
    } else {
        Route::AlbumDetail {
            id: (*album_id).clone(),
        }
    };

    html! {
        <>
            <div class="form-container">
                <h1>{ heading }</h1>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error} test_id="photo-form-error">{ err }</Message>
                }

                <form onsubmit={on_submit} data-testid="photo-form">
                    <div class="form-group">
                        <label for="photo-title">{"Title"}</label>
                        <input
                            id="photo-title"
                            type="text"
                            required=true
                            data-testid="photo-title-input"
                            value={(*title).clone()}
                            oninput={{
                                let title = title.clone();
                                Callback::from(move |e: InputEvent| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    title.set(input.value());
                                })
                            }}
                        />
                    </div>

                    <div class="form-row">
                        <div class="form-group">
                            <label for="photo-place">{"Place"}</label>
                            <input
                                id="photo-place"
                                type="text"
                                data-testid="photo-place-input"
                                value={(*place).clone()}
                                oninput={{
                                    let place = place.clone();
                                    Callback::from(move |e: InputEvent| {
                                        let input: HtmlInputElement = e.target_unchecked_into();
                                        place.set(input.value());
                                    })
                                }}
                            />
                        </div>
                        <div class="form-group">
                            <label for="photo-taken-at">{"Taken At"}</label>
                            <input
                                id="photo-taken-at"
                                type="date"
                                data-testid="photo-taken-at-input"
                                value={(*taken_at).clone()}
                                oninput={{
                                    let taken_at = taken_at.clone();
                                    Callback::from(move |e: InputEvent| {
                                        let input: HtmlInputElement = e.target_unchecked_into();
                                        taken_at.set(input.value());
                                    })
                                }}
                            />
                        </div>
                    </div>

                    <div class="form-group">
                        <label for="photo-comment">{"Comment"}</label>
                        <textarea
                            id="photo-comment"
                            rows="3"
                            data-testid="photo-comment-input"
                            value={(*comment).clone()}
                            oninput={{
                                let comment = comment.clone();
                                Callback::from(move |e: InputEvent| {
                                    let ta: HtmlTextAreaElement = e.target_unchecked_into();
                                    comment.set(ta.value());
                                })
                            }}
                        />
                    </div>

                    <div class="form-group">
                        <label for="photo-visibility">{"Visibility"}</label>
                        <select
                            id="photo-visibility"
                            data-testid="photo-visibility-select"
                            value={(*visibility).clone()}
                            onchange={{
                                let visibility = visibility.clone();
                                Callback::from(move |e: Event| {
                                    let sel: HtmlSelectElement = e.target_unchecked_into();
                                    visibility.set(sel.value());
                                })
                            }}
                        >
                            <option value="public" selected={*visibility == "public"}>{"Public"}</option>
                            <option value="internal" selected={*visibility == "internal"}>{"Internal"}</option>
                            <option value="private" selected={*visibility == "private"}>{"Private"}</option>
                        </select>
                    </div>

                    <div class="form-group">
                        <label for="photo-image">{"Photo File"}</label>
                        if let Some(img) = existing_image {
                            <div class="existing-image-preview">
                                <img src={format!("/{img}")} alt="Current photo" class="thumb-preview" />
                            </div>
                        }
                        <input
                            id="photo-image"
                            type="file"
                            accept="image/png,image/jpeg,image/webp,image/avif"
                            data-testid="photo-image-input"
                            onchange={{
                                let selected_file = selected_file.clone();
                                Callback::from(move |e: Event| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    let file = input.files().and_then(|fl| fl.get(0));
                                    selected_file.set(file);
                                })
                            }}
                        />
                    </div>

                    <div class="form-actions">
                        <button
                            type="submit"
                            class="btn btn-primary"
                            disabled={*submitting}
                            data-testid="photo-submit"
                        >
                            { if *submitting { "Saving..." } else { "Save Photo" } }
                        </button>
                        <Link<Route> to={cancel_route} classes="btn btn-secondary">
                            {"Cancel"}
                        </Link<Route>>
                    </div>
                </form>
            </div>
        </>
    }
}
