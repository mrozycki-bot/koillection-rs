use koillection_shared::{DatumType, ImportDraftDto};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use super::{fetch_collection_name, CollectionImportDraftProps, StepPage};
use crate::api;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::field::SaveBar;
use crate::components::form::{Form, SaveError};
use crate::components::form_rows::{RowInput, RowSelect};
use crate::components::form_state::{use_edited, use_load, use_page_open};
use crate::logic::format::format_count;
use crate::logic::import_columns::{columns, field_help, mapping_request, set_role, Column, Role};
use crate::router::Route;

/// Step 2: what each column of the file becomes.
#[function_component(ImportMappingPage)]
pub fn import_mapping_page(props: &CollectionImportDraftProps) -> Html {
    let loader = {
        let (id, draft_id) = (props.id.clone(), props.draft_id.clone());
        use_load(move || {
            let (id, draft_id) = (id.clone(), draft_id.clone());
            async move {
                let draft = api::fetch_import_draft(&id, &draft_id).await?;
                Ok((draft, fetch_collection_name(&id).await))
            }
        })
    };
    let collection = loader.ready().and_then(|loaded| loaded.1.clone());
    html! {
        <StepPage step=1 {collection} test_id="import-mapping-page">
            { loader.view(|loaded| html! {
                <ColumnsForm id={props.id.clone()} draft={loaded.0.clone()} />
            }) }
        </StepPage>
    }
}

#[derive(Properties, PartialEq)]
struct ColumnsFormProps {
    id: String,
    draft: ImportDraftDto,
}

#[function_component(ColumnsForm)]
fn columns_form(props: &ColumnsFormProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let chosen = {
        let draft = &props.draft;
        use_edited(|| columns(draft))
    };
    let saving = use_state_eq(|| false);
    let error = use_state(|| None::<String>);

    let onsubmit = {
        let chosen = chosen.clone();
        let saving = saving.clone();
        let error = error.clone();
        let (id, draft_id) = (props.id.clone(), props.draft.id.clone());
        Callback::from(move |()| {
            if *saving {
                return;
            }
            let request = mapping_request(&chosen);
            if request.name_index.is_none() {
                error.set(Some("Choose the column with the name of the items.".into()));
                return;
            }
            let saving = saving.clone();
            let error = error.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();
            let (id, draft_id) = (id.clone(), draft_id.clone());
            saving.set(true);
            error.set(None);
            spawn_local(async move {
                let result = api::update_import_mapping(&id, &draft_id, &request).await;
                if !page_open.get() {
                    return;
                }
                saving.set(false);
                match result {
                    Ok(_) => navigator.push(&Route::CollectionImportPreview { id, draft_id }),
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };

    let edit = |index: usize, edit: fn(&mut [Column], usize, String)| {
        let chosen = chosen.clone();
        Callback::from(move |value: String| {
            chosen.edit(move |columns| edit(columns, index, value));
        })
    };
    let view_column = |(index, column): (usize, &Column)| {
        let number = index + 1;
        let name = if column.header.is_empty() {
            format!("Column {number}")
        } else {
            column.header.clone()
        };
        let help = match column.role {
            Role::Field => field_help(&column.field.datum_type),
            role => role.help(),
        };
        html! {
            <li key={index}>
                <code>{ &name }</code>
                <div>
                    <RowSelect
                        id={format!("column-{index}")}
                        label={format!("What {name} becomes")}
                        value={column_value(column.role)}
                        onchange={edit(index, |columns, index, value| {
                            if let Some(role) = Role::from_value(&value) {
                                set_role(columns, index, role);
                            }
                        })}
                        test_id="mapping-role-select"
                    >
                        { for Role::ALL.iter().map(|&(role, value, label)| html! {
                            <option {value} selected={role == column.role}>{ label }</option>
                        }) }
                    </RowSelect>
                    if column.role == Role::Field {
                        <div class="g2 k">
                            <RowInput
                                id={format!("column-{index}-label")}
                                label={format!("Name of the field for {name}")}
                                value={column.field.datum_label.clone()}
                                required=true
                                placeholder="Name of the field"
                                oninput={edit(index, |columns, index, value| {
                                    columns[index].field.datum_label = value;
                                })}
                                test_id="mapping-datum-label-input"
                            />
                            <RowSelect
                                id={format!("column-{index}-type")}
                                label={format!("Type of the field for {name}")}
                                value={column.field.datum_type.clone()}
                                onchange={edit(index, |columns, index, value| {
                                    columns[index].field.datum_type = value;
                                })}
                                test_id="mapping-datum-type-select"
                            >
                                { for DatumType::AVAILABLE_FOR_IMPORT.iter().map(|datum_type| html! {
                                    <option
                                        value={datum_type.as_str()}
                                        selected={datum_type.as_str() == column.field.datum_type}
                                    >
                                        { datum_type.display_label() }
                                    </option>
                                }) }
                            </RowSelect>
                        </div>
                    }
                    if let Some(help) = help {
                        <p class="help">{ help }</p>
                    }
                </div>
            </li>
        }
    };

    let ImportDraftDto {
        filename,
        row_count,
        archive_entries,
        ..
    } = &props.draft;
    html! {
        <Form {onsubmit} test_id="import-mapping-form">
            <p class="facts intro">
                <span>{ filename }</span>
                <span>{ count(*row_count, "1 row", "rows") }</span>
                if !archive_entries.is_empty() {
                    <span>{ count(archive_entries.len(), "1 image", "images") }</span>
                }
            </p>
            <p class="lead intro">
                {"Say what each column of the file is. Known names were matched for you."}
            </p>
            if let Some(ref error) = *error {
                <SaveError text={error.clone()} />
            }
            <ul class="columns">
                { for chosen.iter().enumerate().map(view_column) }
            </ul>
            <SaveBar>
                <Button
                    kind={ButtonKind::Main}
                    submit=true
                    busy={*saving}
                    test_id="import-mapping-submit"
                >
                    {"Check the rows"}
                </Button>
                <LinkButton to={Route::CollectionImport { id: props.id.clone() }}>
                    {"Back"}
                </LinkButton>
            </SaveBar>
        </Form>
    }
}

fn column_value(role: Role) -> &'static str {
    let mut all = Role::ALL.iter();
    all.find(|(own, ..)| *own == role)
        .map_or("", |(_, value, _)| *value)
}

fn count(number: usize, one: &str, many: &str) -> String {
    match number {
        1 => one.to_string(),
        _ => format!("{} {many}", format_count(number)),
    }
}
