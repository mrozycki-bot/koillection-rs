use std::collections::HashSet;

use koillection_shared::{
    choice_list_iri, extract_id_from_iri, template_iri, ChoiceListDto, DatumType,
    FieldCreateRequest, FieldDto, FieldUpdateRequest, TemplateCreateRequest, TemplateUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::layout::AppLayout;
use crate::router::Route;

#[derive(Clone, PartialEq)]
struct DraftField {
    id: Option<String>,
    name: String,
    field_type: String,
    choice_list_id: String,
    visibility: String,
}

impl DraftField {
    fn from_dto(dto: &FieldDto) -> Self {
        Self {
            id: Some(dto.id.clone()),
            name: dto.name.clone(),
            field_type: dto.field_type.clone(),
            choice_list_id: dto
                .choice_list
                .as_deref()
                .map(extract_id_from_iri)
                .unwrap_or("")
                .to_string(),
            visibility: dto.visibility.clone(),
        }
    }

    fn new_empty() -> Self {
        Self {
            id: None,
            name: String::new(),
            field_type: "text".to_string(),
            choice_list_id: String::new(),
            visibility: "public".to_string(),
        }
    }
}

#[derive(Properties, PartialEq)]
pub struct TemplateFormProps {
    #[prop_or_default]
    pub id: Option<String>,
}

#[function_component(TemplateFormPage)]
pub fn template_form_page(props: &TemplateFormProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let is_edit = props.id.is_some();

    let name = use_state(String::new);
    let fields = use_state(Vec::<DraftField>::new);
    let original_field_ids = use_state(Vec::<String>::new);
    let choice_lists = use_state(Vec::<ChoiceListDto>::new);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    {
        let id = props.id.clone();
        let name = name.clone();
        let fields = fields.clone();
        let original_field_ids = original_field_ids.clone();
        let choice_lists = choice_lists.clone();
        let error = error.clone();

        use_effect_with(id, move |edit_id| {
            let edit_id = edit_id.clone();
            spawn_local(async move {
                if let Ok(cls) = api::fetch_choice_lists().await {
                    choice_lists.set(cls);
                }
                if let Some(ref tid) = edit_id {
                    match api::fetch_template(tid).await {
                        Ok(tpl) => {
                            name.set(tpl.name);
                            if let Ok(existing_fields) = api::fetch_template_fields(tid).await {
                                original_field_ids
                                    .set(existing_fields.iter().map(|f| f.id.clone()).collect());
                                fields.set(
                                    existing_fields.iter().map(DraftField::from_dto).collect(),
                                );
                            }
                        }
                        Err(err) => error.set(Some(err)),
                    }
                }
            });
            || ()
        });
    }

    let on_add_field = {
        let fields = fields.clone();
        Callback::from(move |_| {
            let mut next = (*fields).clone();
            next.push(DraftField::new_empty());
            fields.set(next);
        })
    };

    let on_submit = {
        let edit_id = props.id.clone();
        let name = name.clone();
        let fields = fields.clone();
        let original_field_ids = original_field_ids.clone();
        let submitting = submitting.clone();
        let error = error.clone();
        let navigator = navigator.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let edit_id = edit_id.clone();
            let name_val = (*name).clone();
            let draft_fields = (*fields).clone();
            let orig_ids = (*original_field_ids).clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();

            spawn_local(async move {
                let tpl_result = if let Some(tid) = edit_id {
                    api::update_template(
                        &tid,
                        &TemplateUpdateRequest {
                            name: Some(name_val),
                        },
                    )
                    .await
                } else {
                    api::create_template(&TemplateCreateRequest { name: name_val }).await
                };

                match tpl_result {
                    Ok(saved_tpl) => {
                        let retained: HashSet<&str> = draft_fields
                            .iter()
                            .filter_map(|f| f.id.as_deref())
                            .collect();
                        for old_id in &orig_ids {
                            if !retained.contains(old_id.as_str()) {
                                if let Err(err) = api::delete_field(old_id).await {
                                    error.set(Some(err));
                                    submitting.set(false);
                                    return;
                                }
                            }
                        }

                        for (pos, f) in draft_fields.iter().enumerate() {
                            let cl = if f.choice_list_id.is_empty() {
                                None
                            } else {
                                Some(choice_list_iri(&f.choice_list_id))
                            };
                            let field_res = if let Some(ref fid) = f.id {
                                api::update_field(
                                    fid,
                                    &FieldUpdateRequest {
                                        name: Some(f.name.clone()),
                                        position: Some(pos as i32),
                                        field_type: Some(f.field_type.clone()),
                                        choice_list: Some(cl),
                                        template: Some(template_iri(&saved_tpl.id)),
                                        visibility: Some(f.visibility.clone()),
                                    },
                                )
                                .await
                            } else {
                                api::create_field(&FieldCreateRequest {
                                    name: f.name.clone(),
                                    position: Some(pos as i32),
                                    field_type: f.field_type.clone(),
                                    choice_list: cl,
                                    template: template_iri(&saved_tpl.id),
                                    visibility: Some(f.visibility.clone()),
                                })
                                .await
                            };

                            if let Err(err) = field_res {
                                error.set(Some(err));
                                submitting.set(false);
                                return;
                            }
                        }

                        submitting.set(false);
                        navigator.push(&Route::Templates);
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
        "Edit Template"
    } else {
        "Add Template"
    };

    let total_fields = fields.len();

    html! {
        <AppLayout title={heading}>
            <div class="card">
                <h2>{ heading }</h2>
                if let Some(ref err) = *error {
                    <div class="alert-error" data-testid="template-form-error">{ err }</div>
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
                        <h3>{"Fields"}</h3>
                        <button
                            type="button"
                            class="btn btn-secondary btn-sm"
                            data-testid="add-field-btn"
                            onclick={on_add_field}
                        >
                            {"+ Add Field"}
                        </button>
                    </div>

                    { for fields.iter().enumerate().map(|(idx, f)| {
                        let fields_up = fields.clone();
                        let fields_down = fields.clone();
                        let fields_rm = fields.clone();
                        let fields_name = fields.clone();
                        let fields_type = fields.clone();
                        let fields_vis = fields.clone();
                        let fields_cl = fields.clone();

                        html! {
                            <div class="datum-editor-row" data-testid={format!("template-field-row-{idx}")}>
                                <div class="datum-editor-row-header">
                                    <strong>{ format!("Field #{}", idx + 1) }</strong>
                                    <div class="datum-editor-row-actions">
                                        <button
                                            type="button"
                                            class="btn btn-secondary btn-sm"
                                            disabled={idx == 0}
                                            onclick={Callback::from(move |_| {
                                                let mut next = (*fields_up).clone();
                                                if idx > 0 {
                                                    next.swap(idx - 1, idx);
                                                    fields_up.set(next);
                                                }
                                            })}
                                        >{"↑"}</button>
                                        <button
                                            type="button"
                                            class="btn btn-secondary btn-sm"
                                            disabled={idx + 1 >= total_fields}
                                            onclick={Callback::from(move |_| {
                                                let mut next = (*fields_down).clone();
                                                if idx + 1 < next.len() {
                                                    next.swap(idx, idx + 1);
                                                    fields_down.set(next);
                                                }
                                            })}
                                        >{"↓"}</button>
                                        <button
                                            type="button"
                                            class="btn btn-danger btn-sm"
                                            onclick={Callback::from(move |_| {
                                                let mut next = (*fields_rm).clone();
                                                next.remove(idx);
                                                fields_rm.set(next);
                                            })}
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
                                            oninput={Callback::from(move |e: InputEvent| {
                                                let input: HtmlInputElement = e.target_unchecked_into();
                                                let mut next = (*fields_name).clone();
                                                if let Some(row) = next.get_mut(idx) {
                                                    row.name = input.value();
                                                }
                                                fields_name.set(next);
                                            })}
                                        />
                                    </div>

                                    <div class="form-group">
                                        <label>{"Type"}</label>
                                        <select
                                            data-testid={format!("field-type-select-{idx}")}
                                            value={f.field_type.clone()}
                                            onchange={Callback::from(move |e: Event| {
                                                let sel: HtmlSelectElement = e.target_unchecked_into();
                                                let mut next = (*fields_type).clone();
                                                if let Some(row) = next.get_mut(idx) {
                                                    row.field_type = sel.value();
                                                }
                                                fields_type.set(next);
                                            })}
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
                                            onchange={Callback::from(move |e: Event| {
                                                let sel: HtmlSelectElement = e.target_unchecked_into();
                                                let mut next = (*fields_vis).clone();
                                                if let Some(row) = next.get_mut(idx) {
                                                    row.visibility = sel.value();
                                                }
                                                fields_vis.set(next);
                                            })}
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
                                            onchange={Callback::from(move |e: Event| {
                                                let sel: HtmlSelectElement = e.target_unchecked_into();
                                                let mut next = (*fields_cl).clone();
                                                if let Some(row) = next.get_mut(idx) {
                                                    row.choice_list_id = sel.value();
                                                }
                                                fields_cl.set(next);
                                            })}
                                        >
                                            <option value="" selected={f.choice_list_id.is_empty()}>{"Select a choice list..."}</option>
                                            { for choice_lists.iter().map(|cl| {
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
        </AppLayout>
    }
}
