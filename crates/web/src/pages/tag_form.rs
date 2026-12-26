use koillection_shared::{
    tag_category_iri, TagCategoryDto, TagCreateRequest, TagDto, TagUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::File;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::drop_area::{DropArea, IMAGE_FORMATS, IMAGE_TYPES};
use crate::components::field::{visibility_options, Checkbox, SaveBar, SelectField, TextField};
use crate::components::form::{Form, SaveError};
use crate::components::form_state::{
    image_error, list_or_warning, unlisted_option, use_load, use_page_open, view_warnings,
    UNLISTED_ENTRY,
};
use crate::components::layout::AppLayout;
use crate::components::page_head::PageHead;
use crate::logic::changes::{changed, changed_link, changed_text, link, linked_id, non_blank};
use crate::navigation::Crumb;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct TagFormProps {
    #[prop_or_default]
    pub id: Option<String>,
}

/// Everything that the form shows when it opens.
#[derive(Clone, PartialEq, Default)]
struct TagFormData {
    saved: Option<TagDto>,
    categories: Vec<TagCategoryDto>,
    warnings: Vec<String>,
}

async fn load_form(id: Option<String>) -> Result<TagFormData, String> {
    let mut data = TagFormData::default();
    if let Some(id) = id {
        data.saved = Some(api::fetch_tag(&id).await?);
    }
    data.categories = list_or_warning(
        api::fetch_all_tag_categories().await,
        "tag categories",
        &mut data.warnings,
    );
    Ok(data)
}

#[function_component(TagFormPage)]
pub fn tag_form_page(props: &TagFormProps) -> Html {
    let loader = {
        let id = props.id.clone();
        use_load(move || load_form(id.clone()))
    };
    let title = if props.id.is_some() {
        "Edit tag"
    } else {
        "Add tag"
    };

    let saved = loader.ready().and_then(|data| data.saved.as_ref());
    let crumbs = saved.map(|tag| {
        let route = Route::TagDetail { id: tag.id.clone() };
        vec![
            Crumb::page("nav.tags", Route::Tags),
            Crumb::entry(tag.label.clone(), route),
        ]
    });

    html! {
        <AppLayout {title} {crumbs}>
            { loader.view(|data| html! { <TagForm data={(*data).clone()} /> }) }
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct TagFormInnerProps {
    data: TagFormData,
}

#[function_component(TagForm)]
fn tag_form(props: &TagFormInnerProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let data = &props.data;
    let initial = |get: fn(&TagDto) -> &str, default: &str| {
        data.saved.as_ref().map_or(default, get).to_string()
    };

    // What the server has. A new tag gets it with the first successful request.
    let saved = use_state(|| data.saved.clone());
    let label = use_state(|| initial(|saved| &saved.label, ""));
    let description =
        use_state(|| initial(|saved| saved.description.as_deref().unwrap_or_default(), ""));
    let category_id = use_state(|| initial(|saved| linked_id(saved.category.as_deref()), ""));
    let visibility = use_state(|| initial(|saved| &saved.visibility, "public"));
    let delete_image = use_state(|| false);
    let selected_file = use_state(|| None::<File>);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    let on_submit = {
        let saved = saved.clone();
        let label = label.clone();
        let description = description.clone();
        let category_id = category_id.clone();
        let visibility = visibility.clone();
        let delete_image = delete_image.clone();
        let selected_file = selected_file.clone();
        let submitting = submitting.clone();
        let error = error.clone();

        Callback::from(move |()| {
            submitting.set(true);
            error.set(None);

            let saved = saved.clone();
            let label = label.clone();
            let description = description.clone();
            let category_id = category_id.clone();
            let visibility = visibility.clone();
            let delete_image = delete_image.clone();
            let selected_file = selected_file.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();

            spawn_local(async move {
                let save = async {
                    let tag = if let Some(ref old) = *saved {
                        let req = TagUpdateRequest {
                            label: changed(&old.label, &*label),
                            description: changed_text(old.description.as_deref(), &description),
                            category: changed_link(
                                old.category.as_deref(),
                                &category_id,
                                tag_category_iri,
                            ),
                            visibility: changed(&old.visibility, &*visibility),
                            // A new image replaces the old one, which stays if the upload fails
                            delete_image: (*delete_image && selected_file.is_none())
                                .then_some(true),
                        };
                        api::update_tag(&old.id, &req).await?
                    } else {
                        let req = TagCreateRequest {
                            label: (*label).clone(),
                            description: non_blank(&description),
                            category: link(&category_id, tag_category_iri),
                            visibility: Some((*visibility).clone()),
                        };
                        api::create_tag(&req).await?
                    };
                    let id = tag.id.clone();
                    // A retry after a failed upload must not create the tag again
                    saved.set(Some(tag));
                    if let Some(ref file) = *selected_file {
                        api::upload_tag_image(&id, file)
                            .await
                            .map_err(|err| image_error("tag", &err))?;
                    }
                    Ok::<_, String>(id)
                };
                match save.await {
                    Ok(id) if page_open.get() => navigator.push(&Route::TagDetail { id }),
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
        "Edit tag"
    } else {
        "Add tag"
    };
    let existing_image = saved.as_ref().and_then(|saved| saved.image.as_ref());

    // Back to where the form was opened
    let cancel_route = match &data.saved {
        Some(saved) => Route::TagDetail {
            id: saved.id.clone(),
        },
        None => Route::Tags,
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
                <SaveError text={err.clone()} test_id="tag-form-error" />
            }
            <Form onsubmit={on_submit} test_id="tag-form">
                <TextField
                    id="tag-label"
                    label="Label"
                    required=true
                    value={(*label).clone()}
                    oninput={set(&label)}
                    test_id="tag-label-input"
                />
                <div class="g2">
                    <SelectField
                        id="tag-category"
                        label="Category"
                        value={(*category_id).clone()}
                        onchange={set(&category_id)}
                        test_id="tag-category-select"
                    >
                        <option value="" selected={category_id.is_empty()}>{"No category"}</option>
                        { unlisted_option(
                            category_id.as_str(),
                            data.categories.iter().map(|entry| entry.id.as_str()),
                            UNLISTED_ENTRY,
                        ) }
                        { for data.categories.iter().map(|entry| html! {
                            <option value={entry.id.clone()} selected={*category_id == entry.id}>
                                { &entry.label }
                            </option>
                        }) }
                    </SelectField>
                    <SelectField
                        id="tag-visibility"
                        label="Visibility"
                        value={(*visibility).clone()}
                        onchange={set(&visibility)}
                        test_id="tag-visibility-select"
                    >
                        { visibility_options(&visibility) }
                    </SelectField>
                </div>
                <TextField
                    id="tag-description"
                    label="Description"
                    kind="textarea"
                    optional=true
                    value={(*description).clone()}
                    oninput={set(&description)}
                    test_id="tag-description-input"
                />
                <DropArea
                    id="tag-image"
                    label="Image"
                    accept={IMAGE_TYPES}
                    formats={IMAGE_FORMATS}
                    current={existing_image.map(|image| format!("/{image}"))}
                    onfile={Callback::from(move |file| selected_file.set(file))}
                    test_id="tag-image-input"
                >
                    if existing_image.is_some() {
                        <Checkbox
                            label="Delete current image"
                            checked={*delete_image}
                            onchange={Callback::from(move |on| delete_image.set(on))}
                            test_id="tag-delete-image"
                        />
                    }
                </DropArea>
                <SaveBar>
                    <Button
                        kind={ButtonKind::Main}
                        submit=true
                        busy={*submitting}
                        test_id="tag-submit"
                    >
                        { if *submitting { "Saving..." } else { "Save tag" } }
                    </Button>
                    <LinkButton to={cancel_route}>{"Cancel"}</LinkButton>
                </SaveBar>
            </Form>
        </>
    }
}
