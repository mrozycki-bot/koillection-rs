use koillection_shared::{TagCategoryCreateRequest, TagCategoryUpdateRequest};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlTextAreaElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::layout::AppLayout;
use crate::pages::tag_categories::css_hex_color;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct TagCategoryFormProps {
    #[prop_or_default]
    pub id: Option<String>,
}

#[function_component(TagCategoryFormPage)]
pub fn tag_category_form_page(props: &TagCategoryFormProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let is_edit = props.id.is_some();

    let label = use_state(String::new);
    let description = use_state(String::new);
    let color = use_state(|| "#3366ff".to_string());
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    {
        let id = props.id.clone();
        let label = label.clone();
        let description = description.clone();
        let color = color.clone();
        let error = error.clone();

        use_effect_with(id, move |edit_id| {
            if let Some(ref cid) = edit_id {
                let cid = cid.clone();
                spawn_local(async move {
                    match api::fetch_tag_category(&cid).await {
                        Ok(cat) => {
                            label.set(cat.label);
                            description.set(cat.description.unwrap_or_default());
                            color.set(css_hex_color(&cat.color));
                        }
                        Err(err) => error.set(Some(err)),
                    }
                });
            }
            || ()
        });
    }

    let on_submit = {
        let edit_id = props.id.clone();
        let label = label.clone();
        let description = description.clone();
        let color = color.clone();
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
            let color_val = (*color).clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();

            spawn_local(async move {
                let res = if let Some(cid) = edit_id {
                    let req = TagCategoryUpdateRequest {
                        label: Some(label_val),
                        description: Some(if desc_val.trim().is_empty() {
                            None
                        } else {
                            Some(desc_val)
                        }),
                        color: if color_val.trim().is_empty() {
                            None
                        } else {
                            Some(color_val)
                        },
                    };
                    api::update_tag_category(&cid, &req).await
                } else {
                    let req = TagCategoryCreateRequest {
                        label: label_val,
                        description: if desc_val.trim().is_empty() {
                            None
                        } else {
                            Some(desc_val)
                        },
                        color: if color_val.trim().is_empty() {
                            None
                        } else {
                            Some(color_val)
                        },
                    };
                    api::create_tag_category(&req).await
                };

                match res {
                    Ok(_) => {
                        submitting.set(false);
                        navigator.push(&Route::TagCategories);
                    }
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let heading = if is_edit {
        "Edit Tag Category"
    } else {
        "Add Tag Category"
    };

    html! {
        <AppLayout title={heading}>
            <div class="card">
                <h2>{ heading }</h2>
                if let Some(ref err) = *error {
                    <div class="alert-error" data-testid="tag-category-form-error">{ err }</div>
                }
                <form onsubmit={on_submit} data-testid="tag-category-form">
                    <div class="form-group">
                        <label for="tag-category-label">{"Label"}</label>
                        <input
                            id="tag-category-label"
                            type="text"
                            required=true
                            data-testid="tag-category-label-input"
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

                    <div class="form-group">
                        <label for="tag-category-color">{"Color"}</label>
                        <div style="display:flex;align-items:center;gap:0.75rem;">
                            <input
                                id="tag-category-color"
                                type="color"
                                data-testid="tag-category-color-input"
                                value={(*color).clone()}
                                oninput={{
                                    let color = color.clone();
                                    Callback::from(move |e: InputEvent| {
                                        let input: HtmlInputElement = e.target_unchecked_into();
                                        color.set(input.value());
                                    })
                                }}
                                style="width:52px;height:38px;padding:2px;cursor:pointer;"
                            />
                            <input
                                type="text"
                                data-testid="tag-category-color-text"
                                value={(*color).clone()}
                                placeholder="#3366ff"
                                oninput={{
                                    let color = color.clone();
                                    Callback::from(move |e: InputEvent| {
                                        let input: HtmlInputElement = e.target_unchecked_into();
                                        color.set(input.value());
                                    })
                                }}
                                style="max-width:140px;"
                            />
                        </div>
                    </div>

                    <div class="form-group">
                        <label for="tag-category-description">{"Description"}</label>
                        <textarea
                            id="tag-category-description"
                            rows="3"
                            data-testid="tag-category-description-input"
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

                    <div class="form-actions">
                        <button
                            type="submit"
                            class="btn btn-primary"
                            disabled={*submitting}
                            data-testid="tag-category-submit"
                        >
                            { if *submitting { "Saving..." } else { "Save Category" } }
                        </button>
                        <Link<Route> to={Route::TagCategories} classes="btn btn-secondary">
                            {"Cancel"}
                        </Link<Route>>
                    </div>
                </form>
            </div>
        </AppLayout>
    }
}
