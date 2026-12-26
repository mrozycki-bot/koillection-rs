use std::collections::HashSet;

use koillection_shared::{ImportExecuteRequest, ImportPreviewDto, ImportPreviewRowDto};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use super::{fetch_collection_name, CollectionImportDraftProps, StepPage};
use crate::api;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::datum_display::view_value;
use crate::components::field::SaveBar;
use crate::components::form::{Form, SaveError};
use crate::components::form_state::{use_edited, use_load, use_page_open};
use crate::components::icon::Icon;
use crate::components::marks::view_visibility;
use crate::components::states::{Message, MessageKind};
use crate::formats::use_formats;
use crate::logic::format::format_count;
use crate::logic::import_problems::{problem_text, problems_title};
use crate::router::Route;

/// Step 3: the rows as they will be saved, or what is wrong with the file.
#[function_component(ImportPreviewPage)]
pub fn import_preview_page(props: &CollectionImportDraftProps) -> Html {
    let loader = {
        let (id, draft_id) = (props.id.clone(), props.draft_id.clone());
        use_load(move || {
            let (id, draft_id) = (id.clone(), draft_id.clone());
            async move {
                let preview = api::fetch_import_preview(&id, &draft_id).await?;
                Ok((preview, fetch_collection_name(&id).await))
            }
        })
    };
    let collection = loader.ready().and_then(|loaded| loaded.1.clone());
    html! {
        <StepPage step=2 {collection} test_id="import-preview-page">
            { loader.view(|loaded| if loaded.0.errors.is_empty() {
                html! { <RowsForm preview={loaded.0.clone()} /> }
            } else {
                view_problems(&loaded.0)
            }) }
        </StepPage>
    }
}

fn view_back(preview: &ImportPreviewDto) -> Html {
    let to = Route::CollectionImportMapping {
        id: preview.collection_id.clone(),
        draft_id: preview.draft_id.clone(),
    };
    html! { <LinkButton {to}>{"Back"}</LinkButton> }
}

fn view_problems(preview: &ImportPreviewDto) -> Html {
    let problems = &preview.errors;
    html! {
        <>
            <Message
                kind={MessageKind::Warning}
                title={problems_title(problems)}
                test_id="import-validation-errors"
            >
                <ul class="plain">
                    { for problems.iter().map(|problem| html! { <li>{ problem_text(problem) }</li> }) }
                </ul>
            </Message>
            <p>
                { format!(
                    "Nothing was imported. Correct {} and choose it again, or go back and change \
                     what the columns become.",
                    preview.filename,
                ) }
            </p>
            <SaveBar>
                <LinkButton
                    to={Route::CollectionImport { id: preview.collection_id.clone() }}
                    kind={ButtonKind::Main}
                >
                    {"Choose the file again"}
                </LinkButton>
                { view_back(preview) }
            </SaveBar>
        </>
    }
}

#[derive(Properties, PartialEq)]
struct RowsFormProps {
    preview: ImportPreviewDto,
}

#[function_component(RowsForm)]
fn rows_form(props: &RowsFormProps) -> Html {
    let preview = &props.preview;
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let formats = use_formats();
    let selected = use_edited(|| {
        let new = preview.rows.iter().filter(|row| !row.is_duplicate);
        new.map(|row| row.row_index).collect::<HashSet<_>>()
    });
    let starting = use_state_eq(|| false);
    let error = use_state(|| None::<String>);

    let onsubmit = {
        let selected = selected.clone();
        let starting = starting.clone();
        let error = error.clone();
        let (id, draft_id) = (preview.collection_id.clone(), preview.draft_id.clone());
        Callback::from(move |()| {
            if *starting {
                return;
            }
            let mut selected_rows: Vec<usize> = selected.iter().copied().collect();
            selected_rows.sort_unstable();
            if selected_rows.is_empty() {
                error.set(Some("Choose at least one row to import.".to_string()));
                return;
            }
            let starting = starting.clone();
            let error = error.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();
            let (id, draft_id) = (id.clone(), draft_id.clone());
            starting.set(true);
            error.set(None);
            spawn_local(async move {
                let request = ImportExecuteRequest { selected_rows };
                let result = api::execute_import(&id, &draft_id, &request).await;
                if !page_open.get() {
                    return;
                }
                starting.set(false);
                match result {
                    Ok(_) => navigator.push(&Route::Imports),
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };

    // All rows have the same fields
    let fields = preview.rows.first().map_or(&[][..], |row| &row.data);
    let has_tags = preview.rows.iter().any(|row| !row.tags.is_empty());
    let view_row = |row: &ImportPreviewRowDto| {
        let index = row.row_index;
        let onchange = {
            let selected = selected.clone();
            Callback::from(move |_: Event| {
                selected.edit(move |rows| {
                    if !rows.remove(&index) {
                        rows.insert(index);
                    }
                });
            })
        };
        html! {
            <tr key={index} data-testid="import-preview-row">
                <td class="im">
                    <label class="ck">
                        <input
                            type="checkbox"
                            aria-label={format!("Import row {}, {}", row.line, row.name)}
                            checked={selected.contains(&index)}
                            {onchange}
                        />
                    </label>
                </td>
                <td class="r hx">{ row.line }</td>
                <td class="nm">
                    <span class="dotted">
                        if let Some(ref image) = row.image_preview_url {
                            <span class="cv"><img loading="lazy" src={image.clone()} alt="" /></span>
                        }
                        { &row.name }
                    </span>
                </td>
                <td class="r" data-label="Quantity">{ row.quantity }</td>
                { for row.data.iter().map(|field| html! {
                    if field.value.is_some() {
                        <td data-label={field.label.clone()} data-testid="import-preview-datum">
                            { view_value(&field.into(), &formats) }
                        </td>
                    } else {
                        <td></td>
                    }
                }) }
                if has_tags {
                    <td data-label="Tags">{ row.tags.join(", ") }</td>
                }
                <td data-label="Visibility">{ view_visibility(&row.visibility) }</td>
                <td>
                    if row.is_duplicate {
                        <span class="st wait">{ Icon::Copy }{"Already in the collection"}</span>
                    } else {
                        <span class="st ok">{ Icon::Plus }{"New"}</span>
                    }
                </td>
            </tr>
        }
    };

    let duplicates = preview.duplicate_row_indices.len();
    html! {
        <Form {onsubmit} test_id="import-preview-form">
            <p class="facts intro">
                <span>{ &preview.filename }</span>
                <span>{ rows_text(preview.rows.len()) }</span>
                if duplicates > 0 {
                    <span>{ format!("{} already in the collection", format_count(duplicates)) }</span>
                }
            </p>
            if let Some(ref error) = *error {
                <SaveError text={error.clone()} />
            }
            <div class="scroll">
                <table class="entries checked">
                    <thead>
                        <tr>
                            <th class="im">{"Import"}</th>
                            <th class="r hx">{"Row"}</th>
                            <th class="nm">{"Name"}</th>
                            <th class="r">{"Quantity"}</th>
                            { for fields.iter().map(|field| html! { <th>{ &field.label }</th> }) }
                            if has_tags {
                                <th>{"Tags"}</th>
                            }
                            <th>{"Visibility"}</th>
                            <th>{"Result"}</th>
                        </tr>
                    </thead>
                    <tbody>{ for preview.rows.iter().map(view_row) }</tbody>
                </table>
            </div>
            <SaveBar>
                <Button
                    kind={ButtonKind::Main}
                    submit=true
                    busy={*starting}
                    test_id="import-execute-submit"
                >
                    { format!("Import {}", rows_text(selected.len())) }
                </Button>
                { view_back(preview) }
            </SaveBar>
        </Form>
    }
}

fn rows_text(rows: usize) -> String {
    match rows {
        1 => "1 row".to_string(),
        _ => format!("{} rows", format_count(rows)),
    }
}
