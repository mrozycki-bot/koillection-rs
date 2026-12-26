use koillection_shared::{
    tag_category_iri, TagCategoryDto, TagCreateRequest, TagDto, TagUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::form_state::{
    image_error, list_or_warning, unlisted_option, use_load, use_page_open, view_warnings,
    UNLISTED_ENTRY,
};
use crate::components::layout::AppLayout;
use crate::components::states::{Message, MessageKind};
use crate::logic::changes::{changed, changed_link, changed_text, link, linked_id, non_blank};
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
        "Edit Tag"
    } else {
        "Add Tag"
    };

    html! {
        <AppLayout {title}>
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

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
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
        "Edit Tag"
    } else {
        "Add Tag"
    };
    let existing_image = saved.as_ref().and_then(|saved| saved.image.as_ref());

    html! {
        <>
            { view_warnings(&data.warnings) }
            <div class="card">
                <h1>{ heading }</h1>
                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error} test_id="tag-form-error">{ err }</Message>
                }
                <form onsubmit={on_submit} data-testid="tag-form">
                    <div class="form-group">
                        <label for="tag-label">{"Label"}</label>
                        <input
                            id="tag-label"
                            type="text"
                            required=true
                            data-testid="tag-label-input"
                            value={(*label).clone()}
                            oninput={{
                                let label = label.clone();
                                Callback::from(move |e: InputEvent| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    label.set(input.value());
                                })
                            }}
                        />
                    </div>

                    <div class="form-row">
                        <div class="form-group">
                            <label for="tag-category">{"Category"}</label>
                            <select
                                id="tag-category"
                                data-testid="tag-category-select"
                                value={(*category_id).clone()}
                                onchange={{
                                    let category_id = category_id.clone();
                                    Callback::from(move |e: Event| {
                                        let sel: HtmlSelectElement = e.target_unchecked_into();
                                        category_id.set(sel.value());
                                    })
                                }}
                            >
                                <option value="" selected={category_id.is_empty()}>{"None"}</option>
                                { unlisted_option(
                                    category_id.as_str(),
                                    data.categories.iter().map(|entry| entry.id.as_str()),
                                    UNLISTED_ENTRY,
                                ) }
                                { for data.categories.iter().map(|c| {
                                    let cid = c.id.clone();
                                    let selected = *category_id == cid;
                                    html! {
                                        <option value={cid} selected={selected}>{ &c.label }</option>
                                    }
                                }) }
                            </select>
                        </div>

                        <div class="form-group">
                            <label for="tag-visibility">{"Visibility"}</label>
                            <select
                                id="tag-visibility"
                                data-testid="tag-visibility-select"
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
                    </div>

                    <div class="form-group">
                        <label for="tag-description">{"Description"}</label>
                        <textarea
                            id="tag-description"
                            rows="3"
                            data-testid="tag-description-input"
                            value={(*description).clone()}
                            oninput={{
                                let description = description.clone();
                                Callback::from(move |e: InputEvent| {
                                    let ta: HtmlTextAreaElement = e.target_unchecked_into();
                                    description.set(ta.value());
                                })
                            }}
                        />
                    </div>

                    <div class="form-group">
                        <label for="tag-image">{"Image"}</label>
                        <input
                            id="tag-image"
                            type="file"
                            accept="image/*"
                            data-testid="tag-image-input"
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

                    if let Some(img) = existing_image {
                        <div class="form-group">
                            <img src={format!("/{img}")} alt="Current tag" style="max-width:160px;border-radius:6px;display:block;margin-bottom:0.5rem;" />
                            <label>
                                <input
                                    type="checkbox"
                                    checked={*delete_image}
                                    onchange={{
                                        let delete_image = delete_image.clone();
                                        Callback::from(move |e: Event| {
                                            let input: HtmlInputElement = e.target_unchecked_into();
                                            delete_image.set(input.checked());
                                        })
                                    }}
                                />
                                {"Delete current image"}
                            </label>
                        </div>
                    }

                    <div class="form-actions">
                        <button
                            type="submit"
                            class="btn btn-primary"
                            disabled={*submitting}
                            data-testid="tag-submit"
                        >
                            { if *submitting { "Saving..." } else { "Save Tag" } }
                        </button>
                        <Link<Route> to={Route::Tags} classes="btn btn-secondary">
                            {"Cancel"}
                        </Link<Route>>
                    </div>
                </form>
            </div>
        </>
    }
}
