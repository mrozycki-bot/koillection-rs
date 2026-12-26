use koillection_shared::CollectionDto;
use wasm_bindgen_futures::spawn_local;
use web_sys::File;
use yew::prelude::*;
use yew_router::prelude::*;

use super::StepPage;
use crate::api;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::drop_area::{DropArea, DropKind};
use crate::components::field::{SaveBar, SelectField};
use crate::components::form::{Form, SaveError};
use crate::components::form_state::{unlisted_option, use_load, use_page_open, UNLISTED_ENTRY};
use crate::logic::import_problems::upload_error_text;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct CollectionImportProps {
    pub id: String,
}

/// Step 1: the CSV file and, if there are images, a ZIP file with them.
#[function_component(ImportUploadPage)]
pub fn import_upload_page(props: &CollectionImportProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let collections = use_load(api::fetch_all_collections);
    let chosen = use_state_eq(|| props.id.clone());
    let csv_file = use_state(|| None::<File>);
    let archive_file = use_state(|| None::<File>);
    let uploading = use_state_eq(|| false);
    let error = use_state(|| None::<String>);

    let onsubmit = {
        let chosen = chosen.clone();
        let csv_file = csv_file.clone();
        let archive_file = archive_file.clone();
        let uploading = uploading.clone();
        let error = error.clone();
        Callback::from(move |()| {
            let Some(csv) = (*csv_file).clone() else {
                return;
            };
            if *uploading {
                return;
            }
            let archive = (*archive_file).clone();
            let id = (*chosen).clone();
            let uploading = uploading.clone();
            let error = error.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();
            uploading.set(true);
            error.set(None);
            spawn_local(async move {
                let result = api::upload_import_files(&id, &csv, archive.as_ref()).await;
                if !page_open.get() {
                    return;
                }
                uploading.set(false);
                match result {
                    Ok(draft) => navigator.push(&Route::CollectionImportMapping {
                        id,
                        draft_id: draft.id,
                    }),
                    Err(err) => error.set(Some(upload_error_text(&csv.name(), &err))),
                }
            });
        })
    };

    let collection = collections.ready().and_then(|collections| {
        let collection = collections.iter().find(|c| c.id == *chosen)?;
        Some(AttrValue::from(collection.title.clone()))
    });
    let set_file = |file: &UseStateHandle<Option<File>>| {
        let file = file.clone();
        Callback::from(move |chosen| file.set(chosen))
    };
    let view_collection = |collection: &CollectionDto| {
        html! {
            <option value={collection.id.clone()} selected={collection.id == *chosen}>
                { &collection.title }
            </option>
        }
    };

    html! {
        <StepPage step=0 {collection} test_id="import-upload-page">
            { collections.view(|collections| html! {
                <Form {onsubmit} test_id="import-upload-form">
                    if let Some(ref error) = *error {
                        <SaveError text={error.clone()} test_id="import-upload-error" />
                    }
                    <SelectField
                        id="import-collection"
                        label="Into"
                        value={(*chosen).clone()}
                        onchange={
                            let chosen = chosen.clone();
                            Callback::from(move |id| chosen.set(id))
                        }
                        test_id="import-collection-select"
                    >
                        { unlisted_option(&*chosen, collections.iter().map(|c| &c.id), UNLISTED_ENTRY) }
                        { for collections.iter().map(view_collection) }
                    </SelectField>
                    <DropArea
                        id="import-csv-file"
                        label="CSV file"
                        kind={DropKind::Csv}
                        required=true
                        onfile={set_file(&csv_file)}
                        test_id="import-csv-input"
                    />
                    <DropArea
                        id="import-archive-file"
                        label="Images"
                        optional=true
                        kind={DropKind::Zip}
                        onfile={set_file(&archive_file)}
                        test_id="import-archive-input"
                    />
                    <SaveBar>
                        <Button
                            kind={ButtonKind::Main}
                            submit=true
                            busy={*uploading}
                            test_id="import-upload-submit"
                        >
                            {"Continue"}
                        </Button>
                        <LinkButton to={Route::CollectionDetail { id: props.id.clone() }}>
                            {"Cancel"}
                        </LinkButton>
                    </SaveBar>
                </Form>
            }) }
        </StepPage>
    }
}
