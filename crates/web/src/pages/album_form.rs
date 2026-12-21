use koillection_shared::{
    album_iri, extract_id_from_iri, AlbumCreateRequest, AlbumDto, AlbumUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::layout::AppLayout;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct AlbumFormProps {
    #[prop_or_default]
    pub id: Option<String>,
}

#[function_component(AlbumFormPage)]
pub fn album_form_page(props: &AlbumFormProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let is_edit = props.id.is_some();

    let title = use_state(String::new);
    let parent_id = use_state(String::new);
    let visibility = use_state(|| "public".to_string());
    let color = use_state(String::new);
    let existing_image = use_state(|| None::<String>);
    let delete_image = use_state(|| false);
    let selected_file = use_state(|| None::<File>);
    let all_albums = use_state(Vec::<AlbumDto>::new);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    {
        let id = props.id.clone();
        let title = title.clone();
        let parent_id = parent_id.clone();
        let visibility = visibility.clone();
        let color = color.clone();
        let existing_image = existing_image.clone();
        let all_albums = all_albums.clone();
        let error = error.clone();

        use_effect_with(id, move |edit_id| {
            let edit_id = edit_id.clone();
            spawn_local(async move {
                if let Ok(list) = api::fetch_all_albums().await {
                    all_albums.set(list);
                }
                if let Some(ref aid) = edit_id {
                    match api::fetch_album(aid).await {
                        Ok(album) => {
                            title.set(album.title);
                            parent_id.set(
                                album
                                    .parent
                                    .as_deref()
                                    .map(extract_id_from_iri)
                                    .unwrap_or("")
                                    .to_string(),
                            );
                            visibility.set(album.visibility);
                            color.set(album.color);
                            existing_image.set(album.image);
                        }
                        Err(err) => error.set(Some(err)),
                    }
                }
            });
            || ()
        });
    }

    let on_submit = {
        let edit_id = props.id.clone();
        let title = title.clone();
        let parent_id = parent_id.clone();
        let visibility = visibility.clone();
        let color = color.clone();
        let delete_image = delete_image.clone();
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
            let parent_val = (*parent_id).clone();
            let vis_val = (*visibility).clone();
            let color_val = (*color).clone();
            let del_img = *delete_image;
            let file_opt = (*selected_file).clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();

            spawn_local(async move {
                let result = if let Some(aid) = edit_id {
                    let req = AlbumUpdateRequest {
                        title: Some(title_val),
                        parent: Some(if parent_val.is_empty() {
                            None
                        } else {
                            Some(album_iri(&parent_val))
                        }),
                        color: if color_val.trim().is_empty() {
                            None
                        } else {
                            Some(color_val)
                        },
                        visibility: Some(vis_val),
                        delete_image: if del_img { Some(true) } else { None },
                    };
                    api::update_album(&aid, &req).await
                } else {
                    let req = AlbumCreateRequest {
                        title: title_val,
                        parent: if parent_val.is_empty() {
                            None
                        } else {
                            Some(album_iri(&parent_val))
                        },
                        color: if color_val.trim().is_empty() {
                            None
                        } else {
                            Some(color_val)
                        },
                        visibility: Some(vis_val),
                    };
                    api::create_album(&req).await
                };

                match result {
                    Ok(saved) => {
                        if let Some(ref f) = file_opt {
                            let _ = api::upload_album_image(&saved.id, f).await;
                        }
                        navigator.push(&Route::AlbumDetail { id: saved.id });
                    }
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let page_title = if is_edit { "Edit Album" } else { "Add Album" };

    html! {
        <AppLayout title={page_title}>
            <div class="form-container">
                <h2>{ page_title }</h2>

                if let Some(ref err) = *error {
                    <div class="alert-error" data-testid="album-form-error">{ err }</div>
                }

                <form onsubmit={on_submit} data-testid="album-form">
                    <div class="form-group">
                        <label for="album-title">{"Title"}</label>
                        <input
                            id="album-title"
                            type="text"
                            required=true
                            data-testid="album-title-input"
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

                    <div class="form-group">
                        <label for="album-parent">{"Parent Album"}</label>
                        <select
                            id="album-parent"
                            data-testid="album-parent-select"
                            value={(*parent_id).clone()}
                            onchange={{
                                let parent_id = parent_id.clone();
                                Callback::from(move |e: Event| {
                                    let sel: HtmlSelectElement = e.target_unchecked_into();
                                    parent_id.set(sel.value());
                                })
                            }}
                        >
                            <option value="" selected={parent_id.is_empty()}>{"(None — Root)"}</option>
                            { for all_albums.iter().filter(|a| props.id.as_deref() != Some(a.id.as_str())).map(|a| {
                                html! {
                                    <option value={a.id.clone()} selected={*parent_id == a.id}>
                                        { &a.title }
                                    </option>
                                }
                            }) }
                        </select>
                    </div>

                    <div class="form-group">
                        <label for="album-visibility">{"Visibility"}</label>
                        <select
                            id="album-visibility"
                            data-testid="album-visibility-select"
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
                        <label for="album-color">{"Color (6-char hex, optional)"}</label>
                        <input
                            id="album-color"
                            type="text"
                            placeholder="e.g. 3366ff"
                            data-testid="album-color-input"
                            value={(*color).clone()}
                            oninput={{
                                let color = color.clone();
                                Callback::from(move |e: InputEvent| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    color.set(input.value());
                                })
                            }}
                        />
                    </div>

                    <div class="form-group">
                        <label for="album-image">{"Cover Image"}</label>
                        if let Some(ref img) = *existing_image {
                            <div class="existing-image-preview">
                                <img src={format!("/{img}")} alt="Current cover" class="thumb-preview" />
                                <label class="checkbox-inline">
                                    <input
                                        type="checkbox"
                                        checked={*delete_image}
                                        data-testid="album-delete-image"
                                        onchange={{
                                            let delete_image = delete_image.clone();
                                            Callback::from(move |e: Event| {
                                                let input: HtmlInputElement = e.target_unchecked_into();
                                                delete_image.set(input.checked());
                                            })
                                        }}
                                    />
                                    {" Delete current image"}
                                </label>
                            </div>
                        }
                        <input
                            id="album-image"
                            type="file"
                            accept="image/png,image/jpeg,image/webp,image/avif"
                            data-testid="album-image-input"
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
                            data-testid="album-submit"
                        >
                            { if *submitting { "Saving..." } else { "Save Album" } }
                        </button>
                        <Link<Route> to={Route::Albums} classes="btn btn-secondary">
                            {"Cancel"}
                        </Link<Route>>
                    </div>
                </form>
            </div>
        </AppLayout>
    }
}
