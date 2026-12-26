//! The import of items from a CSV file, in four steps with an address each.

use yew::prelude::*;

use crate::api;
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;

mod check;
mod columns;
mod jobs;
mod upload;

pub use check::ImportPreviewPage;
pub use columns::ImportMappingPage;
pub use jobs::ImportsPage;
pub use upload::ImportUploadPage;

/// The last step is the page with all imports.
const STEPS: [&str; 4] = ["File", "Columns", "Check", "Import"];

#[derive(Properties, PartialEq)]
pub struct CollectionImportDraftProps {
    pub id: String,
    pub draft_id: String,
}

#[derive(Properties, PartialEq)]
struct StepPageProps {
    /// Position in [`STEPS`].
    step: usize,
    /// Name of the collection, once it is known.
    collection: Option<AttrValue>,
    test_id: &'static str,
    children: Html,
}

#[function_component(StepPage)]
fn step_page(props: &StepPageProps) -> Html {
    let title = match &props.collection {
        Some(name) => format!("Import into {name}"),
        None => "Import items".to_string(),
    };
    html! {
        <AppLayout title={title.clone()}>
            <div data-testid={props.test_id}>
                <h1>{ title }</h1>
                <ol class="steps" aria-label="Steps">
                    { for STEPS.iter().enumerate().map(|(index, name)| {
                        let done = index < props.step;
                        html! {
                            <li
                                class={classes!(done.then_some("done"))}
                                aria-current={(index == props.step).then_some("step")}
                            >
                                <b>
                                    if done {
                                        { Icon::Check }<span class="sr">{"Done:"}</span>
                                    } else {
                                        { index + 1 }
                                    }
                                </b>
                                { *name }
                            </li>
                        }
                    }) }
                </ol>
                { props.children.clone() }
            </div>
        </AppLayout>
    }
}

/// The page works without the name, so an error is no reason to stop.
async fn fetch_collection_name(id: &str) -> Option<AttrValue> {
    let collection = api::fetch_collection(id).await.ok()?;
    Some(collection.title.into())
}
