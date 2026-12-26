use koillection_shared::{TagCategoryCreateRequest, TagCategoryDto, TagCategoryUpdateRequest};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlTextAreaElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::form_state::{use_load, use_page_open};
use crate::components::layout::AppLayout;
use crate::components::states::{Message, MessageKind};
use crate::logic::changes::{changed, changed_color, changed_text, non_blank};
use crate::pages::tag_categories::css_hex_color;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct TagCategoryFormProps {
    #[prop_or_default]
    pub id: Option<String>,
}

#[function_component(TagCategoryFormPage)]
pub fn tag_category_form_page(props: &TagCategoryFormProps) -> Html {
    let loader = {
        let id = props.id.clone();
        use_load(move || {
            let id = id.clone();
            async move {
                Ok(match id {
                    Some(id) => Some(api::fetch_tag_category(&id).await?),
                    None => None,
                })
            }
        })
    };
    let title = if props.id.is_some() {
        "Edit Tag Category"
    } else {
        "Add Tag Category"
    };

    html! {
        <AppLayout {title}>
            { loader.view(|tag_category| html! {
                <TagCategoryForm tag_category={(*tag_category).clone()} />
            }) }
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct TagCategoryFormInnerProps {
    /// `None` for a new tag category.
    tag_category: Option<TagCategoryDto>,
}

#[function_component(TagCategoryForm)]
fn tag_category_form(props: &TagCategoryFormInnerProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let initial = |get: fn(&TagCategoryDto) -> &str, default: &str| {
        props.tag_category.as_ref().map_or(default, get).to_string()
    };

    let saved = use_state(|| props.tag_category.clone());
    let label = use_state(|| initial(|c| &c.label, ""));
    let description = use_state(|| initial(|c| c.description.as_deref().unwrap_or_default(), ""));
    let color = use_state(|| {
        props
            .tag_category
            .as_ref()
            .map_or_else(|| "#3366ff".to_string(), |c| css_hex_color(&c.color))
    });
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    let on_submit = {
        let saved = saved.clone();
        let label = label.clone();
        let description = description.clone();
        let color = color.clone();
        let submitting = submitting.clone();
        let error = error.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let saved = saved.clone();
            let label = label.clone();
            let description = description.clone();
            let color = color.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();

            spawn_local(async move {
                let save = async {
                    let tag_category = if let Some(ref old) = *saved {
                        let req = TagCategoryUpdateRequest {
                            label: changed(&old.label, &*label),
                            description: changed_text(old.description.as_deref(), &description),
                            color: changed_color(&css_hex_color(&old.color), &color),
                        };
                        api::update_tag_category(&old.id, &req).await?
                    } else {
                        let req = TagCategoryCreateRequest {
                            label: (*label).clone(),
                            description: non_blank(&description),
                            color: non_blank(&color),
                        };
                        api::create_tag_category(&req).await?
                    };
                    Ok::<_, String>(tag_category)
                };
                match save.await {
                    Ok(_) if page_open.get() => navigator.push(&Route::TagCategories),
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
        "Edit Tag Category"
    } else {
        "Add Tag Category"
    };

    html! {
        <>
            <div class="card">
                <h1>{ heading }</h1>
                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error} test_id="tag-category-form-error">{ err }</Message>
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
        </>
    }
}
