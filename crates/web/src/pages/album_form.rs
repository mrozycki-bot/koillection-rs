use koillection_shared::{album_iri, AlbumCreateRequest, AlbumDto, AlbumUpdateRequest};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::form_state::{
    image_error, list_or_warning, unlisted_option, use_load, use_page_open, view_warnings,
    UNLISTED_ENTRY,
};
use crate::components::layout::AppLayout;
use crate::components::states::{Message, MessageKind};
use crate::logic::changes::{changed, changed_color, changed_link, link, linked_id, non_blank};
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct AlbumFormProps {
    #[prop_or_default]
    pub id: Option<String>,
}

/// Everything that the form shows when it opens.
#[derive(Clone, PartialEq, Default)]
struct AlbumFormData {
    saved: Option<AlbumDto>,
    albums: Vec<AlbumDto>,
    warnings: Vec<String>,
}

async fn load_form(id: Option<String>) -> Result<AlbumFormData, String> {
    let mut data = AlbumFormData::default();
    if let Some(id) = id {
        data.saved = Some(api::fetch_album(&id).await?);
    }
    data.albums = list_or_warning(api::fetch_all_albums().await, "albums", &mut data.warnings);
    Ok(data)
}

#[function_component(AlbumFormPage)]
pub fn album_form_page(props: &AlbumFormProps) -> Html {
    let loader = {
        let id = props.id.clone();
        use_load(move || load_form(id.clone()))
    };
    let title = if props.id.is_some() {
        "Edit Album"
    } else {
        "Add Album"
    };

    html! {
        <AppLayout {title}>
            { loader.view(|data| html! { <AlbumForm data={(*data).clone()} /> }) }
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct AlbumFormInnerProps {
    data: AlbumFormData,
}

#[function_component(AlbumForm)]
fn album_form(props: &AlbumFormInnerProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let data = &props.data;
    let initial = |get: fn(&AlbumDto) -> &str, default: &str| {
        data.saved.as_ref().map_or(default, get).to_string()
    };

    // What the server has. A new album gets it with the first successful request.
    let saved = use_state(|| data.saved.clone());
    let title = use_state(|| initial(|saved| &saved.title, ""));
    let parent_id = use_state(|| initial(|saved| linked_id(saved.parent.as_deref()), ""));
    let visibility = use_state(|| initial(|saved| &saved.visibility, "public"));
    let color = use_state(|| initial(|saved| &saved.color, ""));
    let delete_image = use_state(|| false);
    let selected_file = use_state(|| None::<File>);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    let on_submit = {
        let saved = saved.clone();
        let title = title.clone();
        let parent_id = parent_id.clone();
        let visibility = visibility.clone();
        let color = color.clone();
        let delete_image = delete_image.clone();
        let selected_file = selected_file.clone();
        let submitting = submitting.clone();
        let error = error.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let saved = saved.clone();
            let title = title.clone();
            let parent_id = parent_id.clone();
            let visibility = visibility.clone();
            let color = color.clone();
            let delete_image = delete_image.clone();
            let selected_file = selected_file.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();

            spawn_local(async move {
                let save = async {
                    let album = if let Some(ref old) = *saved {
                        let req = AlbumUpdateRequest {
                            title: changed(&old.title, &*title),
                            parent: changed_link(old.parent.as_deref(), &parent_id, album_iri),
                            color: changed_color(&old.color, &color),
                            visibility: changed(&old.visibility, &*visibility),
                            // A new image replaces the old one, which stays if the upload fails
                            delete_image: (*delete_image && selected_file.is_none())
                                .then_some(true),
                        };
                        api::update_album(&old.id, &req).await?
                    } else {
                        let req = AlbumCreateRequest {
                            title: (*title).clone(),
                            parent: link(&parent_id, album_iri),
                            color: non_blank(&color),
                            visibility: Some((*visibility).clone()),
                        };
                        api::create_album(&req).await?
                    };
                    let id = album.id.clone();
                    // A retry after a failed upload must not create the album again
                    saved.set(Some(album));
                    if let Some(ref file) = *selected_file {
                        api::upload_album_image(&id, file)
                            .await
                            .map_err(|err| image_error("album", &err))?;
                    }
                    Ok::<_, String>(id)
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
        "Edit Album"
    } else {
        "Add Album"
    };
    let saved_id = saved.as_ref().map(|saved| saved.id.as_str());
    let existing_image = saved.as_ref().and_then(|saved| saved.image.as_ref());

    html! {
        <>
            { view_warnings(&data.warnings) }
            <div class="form-container">
                <h1>{ heading }</h1>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error} test_id="album-form-error">{ err }</Message>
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
                            { unlisted_option(
                                parent_id.as_str(),
                                data.albums.iter().map(|entry| entry.id.as_str()),
                                UNLISTED_ENTRY,
                            ) }
                            { for data.albums.iter().filter(|a| saved_id != Some(a.id.as_str())).map(|a| {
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
                        if let Some(img) = existing_image {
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
        </>
    }
}
