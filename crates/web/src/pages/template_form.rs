use koillection_shared::{
    ChoiceListDto, DatumType, TemplateCreateRequest, TemplateDto, TemplateUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlSelectElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind};
use crate::components::field::{view_form_buttons, TextField};
use crate::components::form::{Form, SaveError};
use crate::components::form_rows::{
    use_fill_added, view_moves, view_remove, view_row_visibility, Move, RowInput, RowSelect,
};
use crate::components::form_state::{
    list_or_warning, unlisted_option, use_edited, use_load, use_page_open, view_warnings, Edited,
    UNLISTED_ENTRY,
};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::page_head::{PageHead, SectionHead};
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
        "Edit template"
    } else {
        "Add template"
    };

    html! {
        <AppLayout {title}>
            { loader.view(|data| html! {
                <>
                    <PageHead {title} />
                    <TemplateForm data={(*data).clone()} />
                </>
            }) }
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

    let fill_added = use_fill_added(fields.rows.last().map(|row| row.key), name_id);
    let on_add_field = {
        let fields = fields.clone();
        Callback::from(move |_: MouseEvent| {
            fill_added.emit(());
            fields.edit(|list| {
                list.add();
            });
        })
    };

    let on_cancel = {
        let navigator = navigator.clone();
        Callback::from(move |_: MouseEvent| navigator.push(&Route::Templates))
    };

    let on_submit = {
        let saved = saved.clone();
        let name = name.clone();
        let fields = fields.clone();
        let submitting = submitting.clone();
        let error = error.clone();

        Callback::from(move |()| {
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

    html! {
        <>
            { view_warnings(&data.warnings) }
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="template-form-error" />
            }
            <Form onsubmit={on_submit} test_id="template-form">
                <TextField
                    id="template-name"
                    label="Name"
                    required=true
                    value={(*name).clone()}
                    oninput={Callback::from(move |text| name.set(text))}
                    test_id="template-name-input"
                />
                <section>
                    <SectionHead title="Fields" />
                    // Rows keep their elements when they move only in a list without other elements
                    <div>
                        { for fields.rows.iter().enumerate().map(|(idx, row)| {
                            view_row(idx, row, &fields, &data.choice_lists)
                        }) }
                    </div>
                    <div class="act add-fields">
                        <Button icon={Icon::Plus} onclick={on_add_field} test_id="add-field-btn">
                            {"Add field"}
                        </Button>
                    </div>
                </section>
                { view_form_buttons(
                    html! {
                        <Button
                            kind={ButtonKind::Main}
                            submit=true
                            busy={*submitting}
                            test_id="template-submit"
                        >
                            { if *submitting { "Saving..." } else { "Save template" } }
                        </Button>
                    },
                    on_cancel,
                    false,
                ) }
            </Form>
        </>
    }
}

fn name_id(key: u32) -> String {
    format!("field-{key}-name")
}

fn view_row(
    idx: usize,
    row: &DraftField,
    fields: &Edited<DraftFields>,
    choice_lists: &[ChoiceListDto],
) -> Html {
    let on_text = |set: fn(&mut DraftField, String)| {
        let fields = fields.clone();
        Callback::from(move |text: String| edit_row(&fields, idx, move |row| set(row, text)))
    };
    let on_select = |set: fn(&mut DraftField, String)| {
        on_text(set).reform(|e: Event| e.target_unchecked_into::<HtmlSelectElement>().value())
    };
    let on_list = |edit: fn(&mut DraftFields, usize)| {
        let fields = fields.clone();
        Callback::from(move |()| fields.edit(move |list| edit(list, idx)))
    };
    let is_last = idx + 1 == fields.rows.len();
    // For the labels of the controls, which have no visible ones
    let name = match row.name.trim() {
        "" => format!("field {}", idx + 1),
        name => name.to_string(),
    };
    let choice_list_id = format!("field-{}-choice-list", row.key);

    html! {
        <div
            class="fr"
            key={row.key}
            role="group"
            aria-label={format!("Field {}", idx + 1)}
            data-testid={format!("template-field-row-{idx}")}
        >
            { view_moves(
                &name,
                Move {
                    onclick: (idx > 0).then(|| on_list(|list, i| list.rows.swap(i - 1, i))),
                    test_id: format!("field-up-{idx}"),
                },
                Move {
                    onclick: (!is_last).then(|| on_list(|list, i| list.rows.swap(i, i + 1))),
                    test_id: format!("field-down-{idx}"),
                },
            ) }
            <div class="lb">
                <RowInput
                    id={name_id(row.key)}
                    label="Name"
                    // The name of an empty line is not shown anywhere
                    required={row.field_type != "blank-line"}
                    value={row.name.clone()}
                    oninput={on_text(|row, name| row.name = name)}
                    test_id={format!("field-name-input-{idx}")}
                />
            </div>
            <div class="vl">
                <select
                    aria-label={format!("Type of {name}")}
                    data-testid={format!("field-type-select-{idx}")}
                    value={row.field_type.clone()}
                    onchange={on_select(|row, field_type| row.field_type = field_type)}
                >
                    { for DatumType::ALL.iter().map(|t| html! {
                        <option value={t.as_str()} selected={row.field_type == t.as_str()}>
                            { t.display_label() }
                        </option>
                    }) }
                </select>
                if row.field_type == "choice-list" {
                    <RowSelect
                        id={choice_list_id}
                        label={format!("Choice list of {name}")}
                        required=true
                        value={row.choice_list_id.clone()}
                        onchange={on_text(|row, id| row.choice_list_id = id)}
                        test_id={format!("field-choice-list-select-{idx}")}
                    >
                        <option value="" selected={row.choice_list_id.is_empty()}>
                            {"Select a choice list..."}
                        </option>
                        { unlisted_option(
                            row.choice_list_id.as_str(),
                            choice_lists.iter().map(|list| list.id.as_str()),
                            UNLISTED_ENTRY,
                        ) }
                        { for choice_lists.iter().map(|list| html! {
                            <option
                                value={list.id.clone()}
                                selected={row.choice_list_id == list.id}
                            >
                                { &list.name }
                            </option>
                        }) }
                    </RowSelect>
                }
            </div>
            { view_row_visibility(
                &name,
                &row.visibility,
                on_text(|row, visibility| row.visibility = visibility),
                format!("field-visibility-{idx}"),
            ) }
            { view_remove(&name, on_list(DraftFields::remove), format!("field-remove-{idx}")) }
        </div>
    }
}
