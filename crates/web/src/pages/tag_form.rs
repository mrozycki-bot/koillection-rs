use koillection_shared::{
    extract_id_from_iri, tag_category_iri, TagCategoryDto, TagCreateRequest, TagUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::layout::AppLayout;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct TagFormProps {
    #[prop_or_default]
    pub id: Option<String>,
}

#[function_component(TagFormPage)]
pub fn tag_form_page(props: &TagFormProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let is_edit = props.id.is_some();

    let label = use_state(String::new);
    let description = use_state(String::new);
    let category_id = use_state(String::new);
    let visibility = use_state(|| "public".to_string());
    let existing_image = use_state(|| None::<String>);
    let delete_image = use_state(|| false);
    let selected_file = use_state(|| None::<File>);
    let all_categories = use_state(Vec::<TagCategoryDto>::new);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    {
        let id = props.id.clone();
        let label = label.clone();
        let description = description.clone();
        let category_id = category_id.clone();
        let visibility = visibility.clone();
        let existing_image = existing_image.clone();
        let all_categories = all_categories.clone();
        let error = error.clone();

        use_effect_with(id, move |edit_id| {
            let edit_id = edit_id.clone();
            spawn_local(async move {
                if let Ok(cats) = api::fetch_tag_categories().await {
                    all_categories.set(cats);
                }
                if let Some(ref tid) = edit_id {
                    match api::fetch_tag(tid).await {
                        Ok(t) => {
                            label.set(t.label);
                            description.set(t.description.unwrap_or_default());
                            category_id.set(
                                t.category
                                    .as_deref()
                                    .map(extract_id_from_iri)
                                    .unwrap_or("")
                                    .to_string(),
                            );
                            visibility.set(t.visibility);
                            existing_image.set(t.image);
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
        let label = label.clone();
        let description = description.clone();
        let category_id = category_id.clone();
        let visibility = visibility.clone();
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
            let label_val = (*label).clone();
            let desc_val = (*description).clone();
            let cat_val = (*category_id).clone();
            let vis_val = (*visibility).clone();
            let del_img = *delete_image;
            let file_opt = (*selected_file).clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();

            spawn_local(async move {
                let res = if let Some(tid) = edit_id {
                    let req = TagUpdateRequest {
                        label: Some(label_val),
                        description: Some(if desc_val.trim().is_empty() {
                            None
                        } else {
                            Some(desc_val)
                        }),
                        category: Some(if cat_val.is_empty() {
                            None
                        } else {
                            Some(tag_category_iri(&cat_val))
                        }),
                        visibility: Some(vis_val),
                        delete_image: if del_img { Some(true) } else { None },
                    };
                    api::update_tag(&tid, &req).await
                } else {
                    let req = TagCreateRequest {
                        label: label_val,
                        description: if desc_val.trim().is_empty() {
                            None
                        } else {
                            Some(desc_val)
                        },
                        category: if cat_val.is_empty() {
                            None
                        } else {
                            Some(tag_category_iri(&cat_val))
                        },
                        visibility: Some(vis_val),
                    };
                    api::create_tag(&req).await
                };

                match res {
                    Ok(saved) => {
                        if let Some(ref f) = file_opt {
                            let _ = api::upload_tag_image(&saved.id, f).await;
                        }
                        submitting.set(false);
                        navigator.push(&Route::TagDetail { id: saved.id });
                    }
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let heading = if is_edit { "Edit Tag" } else { "Add Tag" };

    html! {
        <AppLayout title={heading}>
            <div class="card">
                <h2>{ heading }</h2>
                if let Some(ref err) = *error {
                    <div class="alert-error" data-testid="tag-form-error">{ err }</div>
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
                                { for all_categories.iter().map(|c| {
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

                    if let Some(ref img) = *existing_image {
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
        </AppLayout>
    }
}
