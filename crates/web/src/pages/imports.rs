use std::collections::HashSet;

use gloo_timers::callback::Interval;
use koillection_shared::{
    DatumType, ImportColumnMapping, ImportDraftDto, ImportExecuteRequest, ImportJobDto,
    ImportMappingRequest, ImportPreviewDto,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::datum_display::view_field_value;
use crate::components::layout::AppLayout;
use crate::components::marks::{view_status, StatusKind};
use crate::components::states::{Empty, Message, MessageKind, Outline, Skeleton};
use crate::formats::use_formats;
use crate::logic::import_messages::import_messages;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct CollectionImportProps {
    pub id: String,
}

/// Step 1: Upload CSV + optional separate images-only ZIP archive.
#[function_component(ImportUploadPage)]
pub fn import_upload_page(props: &CollectionImportProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let csv_file = use_state(|| Option::<File>::None);
    let archive_file = use_state(|| Option::<File>::None);
    let submitting = use_state(|| false);
    let error = use_state(|| Option::<String>::None);

    let on_csv_change = {
        let csv_file = csv_file.clone();
        Callback::from(move |e: Event| {
            let input: HtmlInputElement = e.target_unchecked_into();
            let file = input.files().and_then(|list| list.get(0));
            csv_file.set(file);
        })
    };

    let on_archive_change = {
        let archive_file = archive_file.clone();
        Callback::from(move |e: Event| {
            let input: HtmlInputElement = e.target_unchecked_into();
            let file = input.files().and_then(|list| list.get(0));
            archive_file.set(file);
        })
    };

    let on_submit = {
        let col_id = props.id.clone();
        let csv_file = csv_file.clone();
        let archive_file = archive_file.clone();
        let submitting = submitting.clone();
        let error = error.clone();
        let navigator = navigator.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let Some(csv) = (*csv_file).clone() else {
                error.set(Some("Please select a CSV file.".to_string()));
                return;
            };
            let archive = (*archive_file).clone();
            let col_id = col_id.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();

            submitting.set(true);
            error.set(None);
            spawn_local(async move {
                match api::upload_import_files(&col_id, &csv, archive.as_ref()).await {
                    Ok(draft) => {
                        submitting.set(false);
                        navigator.push(&Route::CollectionImportMapping {
                            id: col_id,
                            draft_id: draft.id,
                        });
                    }
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    html! {
        <AppLayout title="Import Items — Step 1: Upload">
            <div data-testid="import-upload-page">
                <div class="page-header">
                    <h1>{"Import Items (Step 1 of 4: Upload Files)"}</h1>
                    <Link<Route> to={Route::CollectionDetail { id: props.id.clone() }} classes="btn btn-secondary">
                        {"Back to Collection"}
                    </Link<Route>>
                </div>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error} test_id="import-upload-error">{ err }</Message>
                }

                <form class="card" onsubmit={on_submit} data-testid="import-upload-form">
                    <div class="form-group">
                        <label for="import-csv-file">{"CSV File (required)"}</label>
                        <input
                            id="import-csv-file"
                            type="file"
                            accept=".csv,text/csv"
                            data-testid="import-csv-input"
                            onchange={on_csv_change}
                        />
                    </div>

                    <div class="form-group">
                        <label for="import-archive-file">{"Images ZIP Archive (optional, images only)"}</label>
                        <input
                            id="import-archive-file"
                            type="file"
                            accept=".zip,application/zip"
                            data-testid="import-archive-input"
                            onchange={on_archive_change}
                        />
                    </div>

                    <div class="form-actions">
                        <button
                            type="submit"
                            class="btn btn-primary"
                            data-testid="import-upload-submit"
                            disabled={*submitting}
                        >
                            { if *submitting { "Uploading..." } else { "Next: Map Columns" } }
                        </button>
                    </div>
                </form>
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
pub struct CollectionImportDraftProps {
    pub id: String,
    pub draft_id: String,
}

/// Step 2: Map CSV columns to Item fields and custom Datum fields.
#[function_component(ImportMappingPage)]
pub fn import_mapping_page(props: &CollectionImportDraftProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let draft = use_state(|| Option::<ImportDraftDto>::None);
    let name_index = use_state(|| Option::<usize>::None);
    let quantity_index = use_state(|| Option::<usize>::None);
    let image_index = use_state(|| Option::<usize>::None);
    let tags_index = use_state(|| Option::<usize>::None);
    let visibility_index = use_state(|| Option::<usize>::None);
    let mapping = use_state(Vec::<ImportColumnMapping>::new);
    let loading = use_state(|| true);
    let submitting = use_state(|| false);
    let error = use_state(|| Option::<String>::None);

    {
        let col_id = props.id.clone();
        let draft_id = props.draft_id.clone();
        let draft = draft.clone();
        let name_index = name_index.clone();
        let quantity_index = quantity_index.clone();
        let image_index = image_index.clone();
        let tags_index = tags_index.clone();
        let visibility_index = visibility_index.clone();
        let mapping = mapping.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with((col_id.clone(), draft_id.clone()), move |_| {
            spawn_local(async move {
                match api::fetch_import_draft(&col_id, &draft_id).await {
                    Ok(d) => {
                        name_index.set(d.name_index);
                        quantity_index.set(d.quantity_index);
                        image_index.set(d.image_index);
                        tags_index.set(d.tags_index);
                        visibility_index.set(d.visibility_index);
                        mapping.set(d.mapping.clone());
                        draft.set(Some(d));
                        loading.set(false);
                    }
                    Err(err) => {
                        error.set(Some(err));
                        loading.set(false);
                    }
                }
            });
            || ()
        });
    }

    let on_submit = {
        let col_id = props.id.clone();
        let draft_id = props.draft_id.clone();
        let name_index = name_index.clone();
        let quantity_index = quantity_index.clone();
        let image_index = image_index.clone();
        let tags_index = tags_index.clone();
        let visibility_index = visibility_index.clone();
        let mapping = mapping.clone();
        let submitting = submitting.clone();
        let error = error.clone();
        let navigator = navigator.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let req = ImportMappingRequest {
                name_index: *name_index,
                quantity_index: *quantity_index,
                image_index: *image_index,
                tags_index: *tags_index,
                visibility_index: *visibility_index,
                mapping: (*mapping).clone(),
            };
            let col_id = col_id.clone();
            let draft_id = draft_id.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();

            submitting.set(true);
            error.set(None);
            spawn_local(async move {
                match api::update_import_mapping(&col_id, &draft_id, &req).await {
                    Ok(_) => {
                        submitting.set(false);
                        navigator.push(&Route::CollectionImportPreview {
                            id: col_id,
                            draft_id,
                        });
                    }
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let render_col_select =
        |label: &str,
         test_id: &str,
         headers: &[String],
         current: Option<usize>,
         state_handle: UseStateHandle<Option<usize>>| {
            let onchange = Callback::from(move |e: Event| {
                let select: HtmlSelectElement = e.target_unchecked_into();
                let val = select.value();
                state_handle.set(val.parse::<usize>().ok());
            });
            let selected_str = current.map(|i| i.to_string()).unwrap_or_default();
            html! {
                <div class="form-group">
                    <label>{ label }</label>
                    <select data-testid={test_id.to_string()} onchange={onchange} value={selected_str.clone()}>
                        <option value="" selected={selected_str.is_empty()}>{"— None —"}</option>
                        { for headers.iter().enumerate().map(|(idx, h)| {
                            let idx_str = idx.to_string();
                            html! {
                                <option value={idx_str.clone()} selected={selected_str == idx_str}>
                                    { format!("{h} (col {})", idx + 1) }
                                </option>
                            }
                        }) }
                    </select>
                </div>
            }
        };

    html! {
        <AppLayout title="Import Items — Step 2: Mapping">
            <div data-testid="import-mapping-page">
                <div class="page-header">
                    <h1>{"Import Items (Step 2 of 4: Map Columns)"}</h1>
                </div>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }

                if *loading {
                    <Skeleton outline={Outline::Form} label="Loading draft..." />
                } else if let Some(ref d) = *draft {
                    <form class="card" onsubmit={on_submit} data-testid="import-mapping-form">
                        <p>
                            { format!("File: {} ({} rows, {} images in archive)", d.filename, d.row_count, d.archive_entries.len()) }
                        </p>

                        <h2>{"Standard Item Fields"}</h2>
                        { render_col_select("Name (required)", "mapping-name-select", &d.headers, *name_index, name_index.clone()) }
                        { render_col_select("Quantity", "mapping-quantity-select", &d.headers, *quantity_index, quantity_index.clone()) }
                        { render_col_select("Image", "mapping-image-select", &d.headers, *image_index, image_index.clone()) }
                        { render_col_select("Tags (comma-separated)", "mapping-tags-select", &d.headers, *tags_index, tags_index.clone()) }
                        { render_col_select("Visibility", "mapping-visibility-select", &d.headers, *visibility_index, visibility_index.clone()) }

                        if !mapping.is_empty() {
                            <h2>{"Custom Datum Columns"}</h2>
                            <table class="data-table">
                                <thead>
                                    <tr>
                                        <th>{"CSV Column"}</th>
                                        <th>{"Datum Label"}</th>
                                        <th>{"Datum Type"}</th>
                                        <th>{"Action"}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    { for mapping.iter().enumerate().map(|(idx, col_map)| {
                                        let col_name = d.headers.get(col_map.column_index).cloned().unwrap_or_default();
                                        let on_label_change = {
                                            let mapping = mapping.clone();
                                            Callback::from(move |e: InputEvent| {
                                                let val = e.target_unchecked_into::<HtmlInputElement>().value();
                                                let mut next = (*mapping).clone();
                                                if let Some(item) = next.get_mut(idx) {
                                                    item.datum_label = val;
                                                }
                                                mapping.set(next);
                                            })
                                        };
                                        let on_type_change = {
                                            let mapping = mapping.clone();
                                            Callback::from(move |e: Event| {
                                                let val = e.target_unchecked_into::<HtmlSelectElement>().value();
                                                let mut next = (*mapping).clone();
                                                if let Some(item) = next.get_mut(idx) {
                                                    item.datum_type = val;
                                                }
                                                mapping.set(next);
                                            })
                                        };
                                        let on_remove = {
                                            let mapping = mapping.clone();
                                            Callback::from(move |_| {
                                                let mut next = (*mapping).clone();
                                                if idx < next.len() {
                                                    next.remove(idx);
                                                }
                                                mapping.set(next);
                                            })
                                        };
                                        html! {
                                            <tr>
                                                <td>{ col_name }</td>
                                                <td>
                                                    <input type="text" value={col_map.datum_label.clone()} oninput={on_label_change} />
                                                </td>
                                                <td>
                                                    <select value={col_map.datum_type.clone()} onchange={on_type_change} data-testid="mapping-datum-type-select">
                                                        { for DatumType::AVAILABLE_FOR_IMPORT.iter().map(|t| {
                                                            let t = t.as_str();
                                                            html! {
                                                                <option value={t} selected={col_map.datum_type == t}>{ t }</option>
                                                            }
                                                        }) }
                                                    </select>
                                                    if col_map.datum_type == DatumType::List.as_str() {
                                                        <div>
                                                            <small class="text-muted">
                                                                {"Separate entries with commas. For entries that contain a comma, use a JSON array: [\"Herbert, Frank\", \"Asimov, Isaac\"]"}
                                                            </small>
                                                        </div>
                                                    }
                                                </td>
                                                <td>
                                                    <button type="button" class="btn btn-secondary btn-sm" onclick={on_remove}>{"Remove"}</button>
                                                </td>
                                            </tr>
                                        }
                                    }) }
                                </tbody>
                            </table>
                        }

                        <div class="form-actions" style="margin-top: 1rem;">
                            <button
                                type="submit"
                                class="btn btn-primary"
                                data-testid="import-mapping-submit"
                                disabled={*submitting}
                            >
                                { if *submitting { "Saving..." } else { "Next: Preview" } }
                            </button>
                        </div>
                    </form>
                }
            </div>
        </AppLayout>
    }
}

/// Step 3: Preview & select rows to import (showing validation errors & duplicate warnings).
#[function_component(ImportPreviewPage)]
pub fn import_preview_page(props: &CollectionImportDraftProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let formats = use_formats();
    let preview = use_state(|| Option::<ImportPreviewDto>::None);
    let selected_rows = use_state(HashSet::<usize>::new);
    let loading = use_state(|| true);
    let submitting = use_state(|| false);
    let error = use_state(|| Option::<String>::None);

    {
        let col_id = props.id.clone();
        let draft_id = props.draft_id.clone();
        let preview = preview.clone();
        let selected_rows = selected_rows.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with((col_id.clone(), draft_id.clone()), move |_| {
            spawn_local(async move {
                match api::fetch_import_preview(&col_id, &draft_id).await {
                    Ok(p) => {
                        let initial_selected: HashSet<usize> = p
                            .rows
                            .iter()
                            .filter(|r| !r.is_duplicate)
                            .map(|r| r.row_index)
                            .collect();
                        // If all rows were duplicates, still allow user to toggle; if non-empty, default to non-duplicates
                        let final_selected = if initial_selected.is_empty() {
                            p.rows.iter().map(|r| r.row_index).collect()
                        } else {
                            initial_selected
                        };
                        selected_rows.set(final_selected);
                        preview.set(Some(p));
                        loading.set(false);
                    }
                    Err(err) => {
                        error.set(Some(err));
                        loading.set(false);
                    }
                }
            });
            || ()
        });
    }

    let on_submit = {
        let col_id = props.id.clone();
        let draft_id = props.draft_id.clone();
        let selected_rows = selected_rows.clone();
        let submitting = submitting.clone();
        let error = error.clone();
        let navigator = navigator.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let mut rows: Vec<usize> = selected_rows.iter().copied().collect();
            rows.sort_unstable();
            if rows.is_empty() {
                error.set(Some(
                    "Please select at least one row to import.".to_string(),
                ));
                return;
            }
            let req = ImportExecuteRequest {
                selected_rows: rows,
            };
            let col_id = col_id.clone();
            let draft_id = draft_id.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();

            submitting.set(true);
            error.set(None);
            spawn_local(async move {
                match api::execute_import(&col_id, &draft_id, &req).await {
                    Ok(_) => {
                        submitting.set(false);
                        navigator.push(&Route::Imports);
                    }
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    html! {
        <AppLayout title="Import Items — Step 3: Preview">
            <div data-testid="import-preview-page">
                <div class="page-header">
                    <h1>{"Import Items (Step 3 of 4: Preview & Confirm)"}</h1>
                    <Link<Route>
                        to={Route::CollectionImportMapping {
                            id: props.id.clone(),
                            draft_id: props.draft_id.clone(),
                        }}
                        classes="btn btn-secondary"
                    >
                        {"Back to Mapping"}
                    </Link<Route>>
                </div>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }

                if *loading {
                    <Skeleton outline={Outline::Table} label="Validating and building preview..." />
                } else if let Some(ref p) = *preview {
                    if !p.errors.is_empty() {
                        <div class="card" data-testid="import-validation-errors">
                            <h2>{"Validation Errors"}</h2>
                            <table class="data-table">
                                <thead>
                                    <tr>
                                        <th>{"Line"}</th>
                                        <th>{"Column"}</th>
                                        <th>{"Value"}</th>
                                        <th>{"Error"}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    { for p.errors.iter().map(|err| {
                                        html! {
                                            <tr>
                                                <td>{ err.line }</td>
                                                <td>{ &err.column }</td>
                                                <td>{ &err.value }</td>
                                                <td>{ &err.message }</td>
                                            </tr>
                                        }
                                    }) }
                                </tbody>
                            </table>
                        </div>
                    } else {
                        <form class="card" onsubmit={on_submit} data-testid="import-preview-form">
                            <p>
                                { format!("Ready to import from {} ({} rows, {} duplicates detected)", p.filename, p.rows.len(), p.duplicate_row_indices.len()) }
                            </p>

                            <table class="data-table">
                                <thead>
                                    <tr>
                                        <th>{"Import"}</th>
                                        <th>{"Line"}</th>
                                        <th>{"Name"}</th>
                                        <th>{"Quantity"}</th>
                                        <th>{"Visibility"}</th>
                                        <th>{"Data"}</th>
                                        <th>{"Tags"}</th>
                                        <th>{"Status"}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    { for p.rows.iter().map(|row| {
                                        let row_idx = row.row_index;
                                        let checked = selected_rows.contains(&row_idx);
                                        let on_toggle = {
                                            let selected_rows = selected_rows.clone();
                                            Callback::from(move |_| {
                                                let mut next = (*selected_rows).clone();
                                                if next.contains(&row_idx) {
                                                    next.remove(&row_idx);
                                                } else {
                                                    next.insert(row_idx);
                                                }
                                                selected_rows.set(next);
                                            })
                                        };
                                        html! {
                                            <tr data-testid="import-preview-row">
                                                <td>
                                                    <input
                                                        type="checkbox"
                                                        checked={checked}
                                                        onchange={on_toggle}
                                                    />
                                                </td>
                                                <td>{ row.line }</td>
                                                <td>
                                                    if let Some(ref img_url) = row.image_preview_url {
                                                        <img loading="lazy" src={img_url.clone()} alt={row.name.clone()} style="width:32px;height:32px;object-fit:cover;margin-right:0.5rem;vertical-align:middle;" />
                                                    }
                                                    { &row.name }
                                                </td>
                                                <td>{ row.quantity }</td>
                                                <td>{ &row.visibility }</td>
                                                <td>
                                                    { for row.data.iter().filter(|datum| datum.value.is_some()).map(|datum| html! {
                                                        <div data-testid="import-preview-datum">
                                                            <div class="datum-label">{ &datum.label }</div>
                                                            { view_field_value(&datum.into(), &formats) }
                                                        </div>
                                                    }) }
                                                </td>
                                                <td>{ row.tags.join(", ") }</td>
                                                <td>
                                                    if row.is_duplicate {
                                                        <span class="badge badge-warning">{"Duplicate"}</span>
                                                    } else {
                                                        <span class="badge badge-public">{"New"}</span>
                                                    }
                                                </td>
                                            </tr>
                                        }
                                    }) }
                                </tbody>
                            </table>

                            <div class="form-actions" style="margin-top: 1rem;">
                                <button
                                    type="submit"
                                    class="btn btn-primary"
                                    data-testid="import-execute-submit"
                                    disabled={*submitting}
                                >
                                    { if *submitting { "Starting Import..." } else { "Start Import" } }
                                </button>
                            </div>
                        </form>
                    }
                }
            </div>
        </AppLayout>
    }
}

fn view_job_status(status: &str) -> Html {
    let kind = match status {
        "done" => StatusKind::Ok,
        "failed" => StatusKind::Bad,
        _ => StatusKind::Waiting,
    };
    view_status(kind, status)
}

/// Step 4: Import jobs status tracker with automatic polling while any job is pending/processing.
#[function_component(ImportsPage)]
pub fn imports_page() -> Html {
    let formats = use_formats();
    let jobs = use_state(Vec::<ImportJobDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| Option::<String>::None);

    let has_active_jobs = jobs
        .iter()
        .any(|j| j.status == "pending" || j.status == "processing");

    // Initial load
    {
        let jobs = jobs.clone();
        let loading = loading.clone();
        let error = error.clone();
        use_effect_with((), move |()| {
            spawn_local(async move {
                match api::fetch_imports().await {
                    Ok(list) => {
                        jobs.set(list);
                        loading.set(false);
                    }
                    Err(err) => {
                        error.set(Some(err));
                        loading.set(false);
                    }
                }
            });
            || ()
        });
    }

    // Auto-refresh every 1s while jobs are pending/processing
    {
        let jobs = jobs.clone();
        use_effect_with(has_active_jobs, move |&active| {
            let interval = if active {
                Some(Interval::new(1000, move || {
                    let jobs = jobs.clone();
                    spawn_local(async move {
                        if let Ok(list) = api::fetch_imports().await {
                            jobs.set(list);
                        }
                    });
                }))
            } else {
                None
            };
            move || drop(interval)
        });
    }

    html! {
        <AppLayout title="Imports">
            <div data-testid="imports-page">
                <div class="page-header">
                    <h1>{"Imports"}</h1>
                    <Link<Route> to={Route::Tools} classes="btn btn-secondary">
                        {"Back to Tools"}
                    </Link<Route>>
                </div>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }

                if *loading {
                    <Skeleton outline={Outline::Table} label="Loading imports..." />
                } else if jobs.is_empty() {
                    if error.is_none() {
                        <Empty title="No imports have been run yet." />
                    }
                } else {
                    <table class="data-table" data-testid="imports-table">
                        <thead>
                            <tr>
                                <th>{"File"}</th>
                                <th>{"Collection"}</th>
                                <th>{"Status"}</th>
                                <th>{"Progress"}</th>
                                <th>{"Imported"}</th>
                                <th>{"Created"}</th>
                            </tr>
                        </thead>
                        <tbody>
                            { for jobs.iter().map(|job| {
                                let messages = import_messages(&job.errors);
                                html! {
                                    <>
                                    <tr data-testid="import-job-row">
                                        <td>{ &job.filename }</td>
                                        <td>
                                            if let Some(ref col_id) = job.collection_id {
                                                <Link<Route> to={Route::CollectionDetail { id: col_id.clone() }}>
                                                    { job.collection_title.as_deref().unwrap_or(col_id) }
                                                </Link<Route>>
                                            } else {
                                                {"—"}
                                            }
                                        </td>
                                        <td>
                                            <span data-testid="import-job-status">
                                                { view_job_status(&job.status) }
                                            </span>
                                        </td>
                                        <td>{ format!("{} / {}", job.processed_rows, job.total_rows) }</td>
                                        <td>{ job.imported_items }</td>
                                        <td>{ formats.timestamp(&job.created_at) }</td>
                                    </tr>
                                    if !messages.is_empty() {
                                        <tr>
                                            <td colspan="6">
                                                { for messages.into_iter().map(|message| {
                                                    let (class, test_id) = if message.warning {
                                                        ("import-warning", "import-job-warning")
                                                    } else {
                                                        ("import-error", "import-job-error")
                                                    };
                                                    html! {
                                                        <div class={class} data-testid={test_id}>{ message.text }</div>
                                                    }
                                                }) }
                                            </td>
                                        </tr>
                                    }
                                    </>
                                }
                            }) }
                        </tbody>
                    </table>
                }
            </div>
        </AppLayout>
    }
}
