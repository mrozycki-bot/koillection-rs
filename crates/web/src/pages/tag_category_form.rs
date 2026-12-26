use koillection_shared::{TagCategoryCreateRequest, TagCategoryDto, TagCategoryUpdateRequest};
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind};
use crate::components::field::{view_form_buttons, Field, TextField};
use crate::components::form::{Form, SaveError};
use crate::components::form_state::{use_load, use_page_open};
use crate::components::layout::AppLayout;
use crate::components::page_head::PageHead;
use crate::logic::changes::{changed, changed_color, changed_text, non_blank};
use crate::pages::tag_categories::css_hex_color;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct TagCategoryFormPageProps {
    #[prop_or_default]
    pub id: Option<String>,
}

/// The form with an address of its own. The page of all categories shows it in a dialog.
#[function_component(TagCategoryFormPage)]
pub fn tag_category_form_page(props: &TagCategoryFormPageProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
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
        "Edit category"
    } else {
        "Add category"
    };
    let on_done = Callback::from(move |()| {
        if page_open.get() {
            navigator.push(&Route::TagCategories);
        }
    });

    html! {
        <AppLayout {title}>
            { loader.view(|tag_category| html! {
                <>
                    <PageHead {title} />
                    <TagCategoryForm
                        tag_category={(*tag_category).clone()}
                        on_saved={on_done.clone()}
                        on_cancel={on_done}
                    />
                </>
            }) }
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
pub struct TagCategoryFormProps {
    /// `None` for a new tag category.
    pub tag_category: Option<TagCategoryDto>,
    #[prop_or_default]
    pub in_dialog: bool,
    pub on_saved: Callback<()>,
    pub on_cancel: Callback<()>,
}

#[function_component(TagCategoryForm)]
pub fn tag_category_form(props: &TagCategoryFormProps) -> Html {
    let initial = |get: fn(&TagCategoryDto) -> &str, default: &str| {
        props.tag_category.as_ref().map_or(default, get).to_string()
    };
    let label = use_state(|| initial(|c| &c.label, ""));
    let description = use_state(|| initial(|c| c.description.as_deref().unwrap_or_default(), ""));
    let color = use_state(|| css_hex_color(&initial(|c| &c.color, "3366ff")));
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    let on_submit = {
        let saved = props.tag_category.clone();
        let label = label.clone();
        let description = description.clone();
        let color = color.clone();
        let submitting = submitting.clone();
        let error = error.clone();
        let on_saved = props.on_saved.clone();
        Callback::from(move |()| {
            submitting.set(true);
            error.set(None);

            let saved = saved.clone();
            let label = label.clone();
            let description = description.clone();
            let color = color.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let on_saved = on_saved.clone();
            spawn_local(async move {
                let result = if let Some(ref old) = saved {
                    let req = TagCategoryUpdateRequest {
                        label: changed(&old.label, &*label),
                        description: changed_text(old.description.as_deref(), &description),
                        color: changed_color(&css_hex_color(&old.color), &color),
                    };
                    api::update_tag_category(&old.id, &req).await
                } else {
                    let req = TagCategoryCreateRequest {
                        label: (*label).clone(),
                        description: non_blank(&description),
                        color: non_blank(&color),
                    };
                    api::create_tag_category(&req).await
                };
                match result {
                    Ok(_) => on_saved.emit(()),
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };
    let on_color = {
        let color = color.clone();
        Callback::from(move |e: InputEvent| {
            color.set(e.target_unchecked_into::<HtmlInputElement>().value());
        })
    };

    html! {
        <>
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="tag-category-form-error" />
            }
            <Form onsubmit={on_submit} test_id="tag-category-form">
                <TextField
                    id="tag-category-label"
                    label="Label"
                    required=true
                    value={(*label).clone()}
                    oninput={Callback::from(move |text| label.set(text))}
                    test_id="tag-category-label-input"
                />
                <Field id="tag-category-color" label="Color">
                    <div class="with-button">
                        <input
                            id="tag-category-color"
                            type="color"
                            data-testid="tag-category-color-input"
                            value={(*color).clone()}
                            oninput={on_color.clone()}
                        />
                        <input
                            type="text"
                            class="digits"
                            aria-label="Color as hexadecimal digits"
                            data-testid="tag-category-color-text"
                            value={(*color).clone()}
                            placeholder="#3366ff"
                            oninput={on_color}
                        />
                    </div>
                </Field>
                <TextField
                    id="tag-category-description"
                    label="Description"
                    kind="textarea"
                    optional=true
                    value={(*description).clone()}
                    oninput={Callback::from(move |text| description.set(text))}
                    test_id="tag-category-description-input"
                />
                { view_form_buttons(
                    html! {
                        <Button
                            kind={ButtonKind::Main}
                            submit=true
                            busy={*submitting}
                            test_id="tag-category-submit"
                        >
                            { if *submitting { "Saving..." } else { "Save category" } }
                        </Button>
                    },
                    props.on_cancel.reform(|_: MouseEvent| ()),
                    props.in_dialog,
                ) }
            </Form>
        </>
    }
}
