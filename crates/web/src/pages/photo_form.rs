use koillection_shared::{
    album_iri, AlbumDto, BreadcrumbItem, PhotoCreateRequest, PhotoDto, PhotoUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::File;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::drop_area::{DropArea, IMAGE_FORMATS, IMAGE_TYPES};
use crate::components::field::{visibility_options, SaveBar, SelectField, TextField};
use crate::components::form::{Form, SaveError};
use crate::components::form_state::{
    image_error, list_or_warning, unlisted_option, use_load, use_page_open, view_warnings,
    UNLISTED_ENTRY,
};
use crate::components::layout::AppLayout;
use crate::components::page_head::PageHead;
use crate::logic::changes::{changed, changed_text, linked_id, non_blank};
use crate::navigation::{entry_crumbs, Crumb};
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

/// Everything that the form shows when it opens.
#[derive(Clone, PartialEq, Default)]
struct PhotoFormData {
    /// `None` for a new photo.
    saved: Option<PhotoDto>,
    album_id: String,
    /// The visibility that the form shows at first.
    visibility: String,
    albums: Vec<AlbumDto>,
    /// The pages above the form.
    trail: Vec<BreadcrumbItem>,
    warnings: Vec<String>,
}

async fn load_form(id: Option<String>, album_id: Option<String>) -> Result<PhotoFormData, String> {
    let mut data = PhotoFormData::default();
    if let Some(id) = id {
        let photo = api::fetch_photo(&id).await?;
        data.album_id = linked_id(Some(&photo.album)).to_string();
        data.visibility = photo.visibility.clone();
        data.saved = Some(photo);
    } else {
        data.album_id = album_id.unwrap_or_default();
        // A new photo starts with the visibility of its album
        data.visibility = api::fetch_album(&data.album_id).await?.visibility;
    }
    // Without the names, there is still the link to all albums
    if let Ok(trail) = api::fetch_album_breadcrumbs(&data.album_id).await {
        data.trail = trail;
    }
    data.albums = list_or_warning(api::fetch_all_albums().await, "albums", &mut data.warnings);
    Ok(data)
}

#[function_component(PhotoFormPage)]
pub fn photo_form_page(props: &PhotoFormProps) -> Html {
    let loader = {
        let id = props.photo_id.clone();
        let album_id = props.default_album_id.clone();
        use_load(move || load_form(id.clone(), album_id.clone()))
    };
    let title = if props.photo_id.is_some() {
        "Edit photo"
    } else {
        "Add photo"
    };
    let crumbs = entry_crumbs(
        Crumb::page("nav.albums", Route::Albums),
        loader.ready().map_or(&[][..], |data| &data.trail),
        None,
        |id| Route::AlbumDetail { id },
    );

    html! {
        <AppLayout {title} {crumbs}>
            { loader.view(|data| html! { <PhotoForm data={(*data).clone()} /> }) }
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct PhotoFormInnerProps {
    data: PhotoFormData,
}

#[function_component(PhotoForm)]
fn photo_form(props: &PhotoFormInnerProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let data = &props.data;
    let initial = |get: fn(&PhotoDto) -> &str, default: &str| {
        data.saved.as_ref().map_or(default, get).to_string()
    };

    // What the server has. A new photo gets it with the first successful request.
    let saved = use_state(|| data.saved.clone());
    let title = use_state(|| initial(|p| &p.title, ""));
    let album_id = use_state(|| data.album_id.clone());
    let comment = use_state(|| initial(|p| p.comment.as_deref().unwrap_or_default(), ""));
    let place = use_state(|| initial(|p| p.place.as_deref().unwrap_or_default(), ""));
    let taken_at = use_state(|| initial(taken_on, ""));
    let visibility = use_state(|| data.visibility.clone());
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

        Callback::from(move |()| {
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
                            album: changed(linked_id(Some(&old.album)), &*album_id)
                                .map(|id| album_iri(&id)),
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
        "Edit photo"
    } else {
        "Add photo"
    };
    let existing_image = saved.as_ref().and_then(|saved| saved.image.as_ref());
    // Back to where the form was opened
    let cancel_route = Route::AlbumDetail {
        id: data.album_id.clone(),
    };
    let set = |state: &UseStateHandle<String>| {
        let state = state.clone();
        Callback::from(move |text: String| state.set(text))
    };

    html! {
        <>
            <PageHead title={heading} />
            { view_warnings(&data.warnings) }
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="photo-form-error" />
            }
            <Form onsubmit={on_submit} test_id="photo-form">
                <DropArea
                    id="photo-image"
                    label="Photo"
                    accept={IMAGE_TYPES}
                    formats={IMAGE_FORMATS}
                    current={existing_image.map(|image| format!("/{image}"))}
                    onfile={Callback::from(move |file| selected_file.set(file))}
                    test_id="photo-image-input"
                />
                <TextField
                    id="photo-title"
                    label="Title"
                    required=true
                    value={(*title).clone()}
                    oninput={set(&title)}
                    test_id="photo-title-input"
                />
                <div class="g2">
                    <TextField
                        id="photo-place"
                        label="Place"
                        optional=true
                        value={(*place).clone()}
                        oninput={set(&place)}
                        test_id="photo-place-input"
                    />
                    <TextField
                        id="photo-taken-at"
                        label="Taken on"
                        kind="date"
                        optional=true
                        value={(*taken_at).clone()}
                        oninput={set(&taken_at)}
                        test_id="photo-taken-at-input"
                    />
                </div>
                <TextField
                    id="photo-comment"
                    label="Comment"
                    kind="textarea"
                    optional=true
                    value={(*comment).clone()}
                    oninput={set(&comment)}
                    test_id="photo-comment-input"
                />
                <div class="g2">
                    <SelectField
                        id="photo-album"
                        label="Album"
                        value={(*album_id).clone()}
                        onchange={set(&album_id)}
                        test_id="photo-album-select"
                    >
                        { unlisted_option(
                            album_id.as_str(),
                            data.albums.iter().map(|entry| entry.id.as_str()),
                            UNLISTED_ENTRY,
                        ) }
                        { for data.albums.iter().map(|entry| html! {
                            <option value={entry.id.clone()} selected={*album_id == entry.id}>
                                { &entry.title }
                            </option>
                        }) }
                    </SelectField>
                    <SelectField
                        id="photo-visibility"
                        label="Visibility"
                        value={(*visibility).clone()}
                        onchange={set(&visibility)}
                        test_id="photo-visibility-select"
                    >
                        { visibility_options(&visibility) }
                    </SelectField>
                </div>
                <SaveBar>
                    <Button
                        kind={ButtonKind::Main}
                        submit=true
                        busy={*submitting}
                        test_id="photo-submit"
                    >
                        { if *submitting { "Saving..." } else { "Save photo" } }
                    </Button>
                    <LinkButton to={cancel_route}>{"Cancel"}</LinkButton>
                </SaveBar>
            </Form>
        </>
    }
}
