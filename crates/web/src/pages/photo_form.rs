use koillection_shared::{album_iri, extract_id_from_iri, PhotoCreateRequest, PhotoUpdateRequest};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::layout::AppLayout;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct PhotoFormProps {
    #[prop_or_default]
    pub default_album_id: Option<String>,
    #[prop_or_default]
    pub photo_id: Option<String>,
}

#[function_component(PhotoFormPage)]
pub fn photo_form_page(props: &PhotoFormProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let is_edit = props.photo_id.is_some();

    let title = use_state(String::new);
    let album_id = use_state(|| props.default_album_id.clone().unwrap_or_default());
    let comment = use_state(String::new);
    let place = use_state(String::new);
    let taken_at = use_state(String::new);
    let visibility = use_state(|| "public".to_string());
    let existing_image = use_state(|| None::<String>);
    let selected_file = use_state(|| None::<File>);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    {
        let photo_id = props.photo_id.clone();
        let title = title.clone();
        let album_id = album_id.clone();
        let comment = comment.clone();
        let place = place.clone();
        let taken_at = taken_at.clone();
        let visibility = visibility.clone();
        let existing_image = existing_image.clone();
        let error = error.clone();

        use_effect_with(photo_id, move |edit_id| {
            if let Some(ref pid) = *edit_id {
                let pid = pid.clone();
                spawn_local(async move {
                    match api::fetch_photo(&pid).await {
                        Ok(photo) => {
                            title.set(photo.title);
                            album_id.set(extract_id_from_iri(&photo.album).to_string());
                            comment.set(photo.comment.unwrap_or_default());
                            place.set(photo.place.unwrap_or_default());
                            let date_only = photo
                                .taken_at
                                .as_deref()
                                .and_then(|s| s.get(..10))
                                .unwrap_or("")
                                .to_string();
                            taken_at.set(date_only);
                            visibility.set(photo.visibility);
                            existing_image.set(photo.image);
                        }
                        Err(err) => error.set(Some(err)),
                    }
                });
            }
            || ()
        });
    }

    let on_submit = {
        let edit_id = props.photo_id.clone();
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

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let edit_id = edit_id.clone();
            let title_val = (*title).clone();
            let alb_id = (*album_id).clone();
            let comment_val = (*comment).clone();
            let place_val = (*place).clone();
            let taken_val = (*taken_at).clone();
            let vis_val = (*visibility).clone();
            let file_opt = (*selected_file).clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();

            spawn_local(async move {
                let result = if let Some(pid) = edit_id {
                    let req = PhotoUpdateRequest {
                        title: Some(title_val),
                        album: Some(album_iri(&alb_id)),
                        comment: Some(if comment_val.trim().is_empty() {
                            None
                        } else {
                            Some(comment_val)
                        }),
                        place: Some(if place_val.trim().is_empty() {
                            None
                        } else {
                            Some(place_val)
                        }),
                        taken_at: Some(if taken_val.trim().is_empty() {
                            None
                        } else {
                            Some(taken_val)
                        }),
                        visibility: Some(vis_val),
                    };
                    api::update_photo(&pid, &req).await
                } else {
                    let req = PhotoCreateRequest {
                        title: title_val,
                        album: album_iri(&alb_id),
                        comment: if comment_val.trim().is_empty() {
                            None
                        } else {
                            Some(comment_val)
                        },
                        place: if place_val.trim().is_empty() {
                            None
                        } else {
                            Some(place_val)
                        },
                        taken_at: if taken_val.trim().is_empty() {
                            None
                        } else {
                            Some(taken_val)
                        },
                        visibility: Some(vis_val),
                    };
                    api::create_photo(&req).await
                };

                match result {
                    Ok(saved) => {
                        if let Some(ref f) = file_opt {
                            if let Err(err) = api::upload_photo_image(&saved.id, f).await {
                                error.set(Some(err));
                                submitting.set(false);
                                return;
                            }
                        }
                        let target_album = extract_id_from_iri(&saved.album).to_string();
                        navigator.push(&Route::AlbumDetail { id: target_album });
                    }
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let page_title = if is_edit { "Edit Photo" } else { "Add Photo" };
    let cancel_route = if album_id.is_empty() {
        Route::Albums
    } else {
        Route::AlbumDetail {
            id: (*album_id).clone(),
        }
    };

    html! {
        <AppLayout title={page_title}>
            <div class="form-container">
                <h2>{ page_title }</h2>

                if let Some(ref err) = *error {
                    <div class="alert-error" data-testid="photo-form-error">{ err }</div>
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
                        if let Some(ref img) = *existing_image {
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
        </AppLayout>
    }
}
