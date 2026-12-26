use koillection_shared::{
    ChoiceListDto, DatumType, TemplateCreateRequest, TemplateDto, TemplateUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::form_state::{
    list_or_warning, unlisted_option, use_edited, use_load, use_page_open, view_warnings, Edited,
    UNLISTED_ENTRY,
};
use crate::components::layout::AppLayout;
use crate::components::states::{Message, MessageKind};
use crate::logic::changes::changed;
use crate::logic::template_changes::{DraftField, DraftFields};
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct TemplateFormProps {
    #[prop_or_default]
    pub id: Option<String>,
}

/// Everything that the form shows when it opens.
#[derive(Clone, PartialEq, Default)]
struct TemplateFormData {
    saved: Option<TemplateDto>,
    fields: DraftFields,
    choice_lists: Vec<ChoiceListDto>,
    warnings: Vec<String>,
}

async fn load_form(id: Option<String>) -> Result<TemplateFormData, String> {
    let mut data = TemplateFormData::default();
    if let Some(id) = id {
        data.saved = Some(api::fetch_template(&id).await?);
        data.fields = DraftFields::from_dtos(api::fetch_template_fields(&id).await?);
    }
    data.choice_lists = list_or_warning(
        api::fetch_choice_lists().await,
        "choice lists",
        &mut data.warnings,
    );
    Ok(data)
}

#[function_component(TemplateFormPage)]
pub fn template_form_page(props: &TemplateFormProps) -> Html {
    let loader = {
        let id = props.id.clone();
        use_load(move || load_form(id.clone()))
    };
    let title = if props.id.is_some() {
        "Edit Template"
    } else {
        "Add Template"
    };

    html! {
        <AppLayout {title}>
            { loader.view(|data| html! { <TemplateForm data={(*data).clone()} /> }) }
        </AppLayout>
    }
}

fn edit_row(
    fields: &Edited<DraftFields>,
    index: usize,
    edit: impl FnOnce(&mut DraftField) + 'static,
) {
    fields.edit(move |list| {
        if let Some(row) = list.rows.get_mut(index) {
            edit(row);
        }
    });
}

/// Saves the changed fields. Every completed step is recorded in `fields`, so that a retry after
/// an error continues instead of creating fields twice.
async fn save_fields(template_id: &str, fields: &Edited<DraftFields>) -> Result<(), String> {
    let list = (**fields).clone();
    for id in &list.removed {
        api::delete_field(id).await?;
        let id = id.clone();
        fields.edit(move |list| list.mark_deleted(&id));
    }
    for (row, position) in list.rows.iter().zip(list.positions()) {
        let result = match row.saved {
            Some(ref saved) => match row.update_request(saved, position) {
                Some(req) => api::update_field(&saved.id, &req).await,
                None => continue,
            },
            None => api::create_field(&row.create_request(template_id, position)).await,
        };
        let saved = result.map_err(|err| format!("Field \"{}\": {err}", row.name))?;
        let key = row.key;
        fields.edit(move |list| list.mark_saved(key, saved));
    }
    Ok(())
}

#[derive(Properties, PartialEq)]
struct TemplateFormInnerProps {
    data: TemplateFormData,
}

#[function_component(TemplateForm)]
fn template_form(props: &TemplateFormInnerProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let data = &props.data;

    // What the server has. A new template gets it with the first successful request.
    let saved = use_state(|| data.saved.clone());
    let name = use_state(|| {
        let saved = data.saved.as_ref();
        saved.map(|t| t.name.clone()).unwrap_or_default()
    });
    let fields = use_edited(|| data.fields.clone());
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    let on_add_field = {
        let fields = fields.clone();
        Callback::from(move |_: MouseEvent| {
            fields.edit(|list| {
                list.add();
            });
        })
    };

    let on_submit = {
        let saved = saved.clone();
        let name = name.clone();
        let fields = fields.clone();
        let submitting = submitting.clone();
        let error = error.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let saved = saved.clone();
            let name = name.clone();
            let fields = fields.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();

            spawn_local(async move {
                let save = async {
                    let template = if let Some(ref old) = *saved {
                        let req = TemplateUpdateRequest {
                            name: changed(&old.name, &*name),
                        };
                        api::update_template(&old.id, &req).await?
                    } else {
                        let req = TemplateCreateRequest {
                            name: (*name).clone(),
                        };
                        api::create_template(&req).await?
                    };
                    let id = template.id.clone();
                    saved.set(Some(template));
                    save_fields(&id, &fields).await.map_err(|err| {
                        format!("The template was saved, but not all of its fields: {err}")
                    })
                };
                match save.await {
                    Ok(()) if page_open.get() => navigator.push(&Route::Templates),
                    Ok(()) => {}
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let heading = if saved.is_some() {
        "Edit Template"
    } else {
        "Add Template"
    };
    let total_fields = fields.rows.len();

    html! {
        <>
            { view_warnings(&data.warnings) }
            <div class="card">
                <h1>{ heading }</h1>
                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error} test_id="template-form-error">{ err }</Message>
                }
                <form onsubmit={on_submit} data-testid="template-form">
                    <div class="form-group">
                        <label for="template-name">{"Template Name"}</label>
                        <input
                            id="template-name"
                            type="text"
                            required=true
                            data-testid="template-name-input"
                            value={(*name).clone()}
                            oninput={{
                                let name = name.clone();
                                Callback::from(move |e: InputEvent| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    name.set(input.value());
                                })
                            }}
                        />
                    </div>

                    <div class="section-header">
                        <h2>{"Fields"}</h2>
                        <button
                            type="button"
                            class="btn btn-secondary btn-sm"
                            data-testid="add-field-btn"
                            onclick={on_add_field}
                        >
                            {"+ Add Field"}
                        </button>
                    </div>

                    { for fields.rows.iter().enumerate().map(|(idx, f)| {
                        let on_text = |set: fn(&mut DraftField, String)| {
                            let fields = fields.clone();
                            Callback::from(move |e: InputEvent| {
                                let text = e.target_unchecked_into::<HtmlInputElement>().value();
                                edit_row(&fields, idx, move |row| set(row, text));
                            })
                        };
                        let on_select = |set: fn(&mut DraftField, String)| {
                            let fields = fields.clone();
                            Callback::from(move |e: Event| {
                                let value = e.target_unchecked_into::<HtmlSelectElement>().value();
                                edit_row(&fields, idx, move |row| set(row, value));
                            })
                        };
                        let on_click = |edit: fn(&mut DraftFields, usize)| {
                            let fields = fields.clone();
                            Callback::from(move |_: MouseEvent| {
                                fields.edit(move |list| edit(list, idx));
                            })
                        };

                        html! {
                            <div class="datum-editor-row" key={f.key} data-testid={format!("template-field-row-{idx}")}>
                                <div class="datum-editor-row-header">
                                    <strong>{ format!("Field #{}", idx + 1) }</strong>
                                    <div class="datum-editor-row-actions">
                                        <button
                                            type="button"
                                            class="btn btn-secondary btn-sm"
                                            disabled={idx == 0}
                                            onclick={on_click(|list, i| {
                                                if i > 0 && i < list.rows.len() {
                                                    list.rows.swap(i - 1, i);
                                                }
                                            })}
                                        >{"↑"}</button>
                                        <button
                                            type="button"
                                            class="btn btn-secondary btn-sm"
                                            disabled={idx + 1 >= total_fields}
                                            onclick={on_click(|list, i| {
                                                if i + 1 < list.rows.len() {
                                                    list.rows.swap(i, i + 1);
                                                }
                                            })}
                                        >{"↓"}</button>
                                        <button
                                            type="button"
                                            class="btn btn-danger btn-sm"
                                            onclick={on_click(DraftFields::remove)}
                                        >{"×"}</button>
                                    </div>
                                </div>

                                <div class="form-row">
                                    <div class="form-group">
                                        <label>{"Field Name"}</label>
                                        <input
                                            type="text"
                                            required={f.field_type != "blank-line"}
                                            data-testid={format!("field-name-input-{idx}")}
                                            value={f.name.clone()}
                                            oninput={on_text(|row, name| row.name = name)}
                                        />
                                    </div>

                                    <div class="form-group">
                                        <label>{"Type"}</label>
                                        <select
                                            data-testid={format!("field-type-select-{idx}")}
                                            value={f.field_type.clone()}
                                            onchange={on_select(|row, field_type| row.field_type = field_type)}
                                        >
                                            { for DatumType::ALL.iter().map(|t| {
                                                let val = t.as_str();
                                                html! {
                                                    <option value={val} selected={f.field_type == val}>
                                                        { t.display_label() }
                                                    </option>
                                                }
                                            }) }
                                        </select>
                                    </div>

                                    <div class="form-group">
                                        <label>{"Visibility"}</label>
                                        <select
                                            value={f.visibility.clone()}
                                            onchange={on_select(|row, visibility| row.visibility = visibility)}
                                        >
                                            <option value="public" selected={f.visibility == "public"}>{"Public"}</option>
                                            <option value="internal" selected={f.visibility == "internal"}>{"Internal"}</option>
                                            <option value="private" selected={f.visibility == "private"}>{"Private"}</option>
                                        </select>
                                    </div>
                                </div>

                                if f.field_type == "choice-list" {
                                    <div class="form-group">
                                        <label>{"Choice List"}</label>
                                        <select
                                            required=true
                                            data-testid={format!("field-choice-list-select-{idx}")}
                                            value={f.choice_list_id.clone()}
                                            onchange={on_select(|row, id| row.choice_list_id = id)}
                                        >
                                            <option value="" selected={f.choice_list_id.is_empty()}>{"Select a choice list..."}</option>
                                            { unlisted_option(
                                                f.choice_list_id.as_str(),
                                                data.choice_lists.iter().map(|cl| cl.id.as_str()),
                                                UNLISTED_ENTRY,
                                            ) }
                                            { for data.choice_lists.iter().map(|cl| {
                                                let cid = cl.id.clone();
                                                html! {
                                                    <option value={cid.clone()} selected={f.choice_list_id == cid}>
                                                        { &cl.name }
                                                    </option>
                                                }
                                            }) }
                                        </select>
                                    </div>
                                }
                            </div>
                        }
                    }) }

                    <div class="form-actions">
                        <button
                            type="submit"
                            class="btn btn-primary"
                            disabled={*submitting}
                            data-testid="template-submit"
                        >
                            { if *submitting { "Saving..." } else { "Save Template" } }
                        </button>
                        <Link<Route> to={Route::Templates} classes="btn btn-secondary">
                            {"Cancel"}
                        </Link<Route>>
                    </div>
                </form>
            </div>
        </>
    }
}
