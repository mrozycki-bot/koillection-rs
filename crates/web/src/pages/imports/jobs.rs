use gloo_timers::callback::Interval;
use koillection_shared::ImportJobDto;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use crate::api;
use crate::components::add_dialog::CsvImportButton;
use crate::components::layout::AppLayout;
use crate::components::marks::{view_progress, view_status, StatusKind};
use crate::components::name_table::NameTable;
use crate::components::nav_link::NavLink;
use crate::components::page_head::{PageHead, SectionHead};
use crate::components::page_task::spawn_page_task;
use crate::components::states::{Empty, LoadError, Outline, Skeleton};
use crate::formats::{use_formats, Formats};
use crate::logic::format::format_count;
use crate::logic::import_messages::import_messages;
use crate::router::Route;

/// Step 4: imports that are running, with their progress, and the result of earlier ones.
#[function_component(ImportsPage)]
pub fn imports_page() -> Html {
    let formats = use_formats();
    let jobs = use_state(|| None::<Result<Vec<ImportJobDto>, String>>);
    let attempt = use_state_eq(|| 0);

    {
        let jobs = jobs.clone();
        use_effect_with(*attempt, move |_| {
            spawn_page_task(async move {
                jobs.set(Some(api::fetch_imports().await));
            })
        });
    }

    let (running, finished): (Vec<_>, Vec<_>) = match &*jobs {
        Some(Ok(jobs)) => jobs.iter().partition(|job| is_running(job)),
        _ => Default::default(),
    };

    {
        let jobs = jobs.clone();
        use_effect_with(!running.is_empty(), move |&active| {
            let interval = active.then(|| {
                Interval::new(1000, move || {
                    let jobs = jobs.clone();
                    spawn_local(async move {
                        // The next one may work again
                        if let Ok(list) = api::fetch_imports().await {
                            jobs.set(Some(Ok(list)));
                        }
                    });
                })
            });
            move || drop(interval)
        });
    }

    let content = match &*jobs {
        None => html! { <Skeleton outline={Outline::Table} label="Loading imports..." /> },
        Some(Err(err)) => {
            let (jobs, attempt) = (jobs.clone(), attempt.clone());
            let on_retry = Callback::from(move |()| {
                jobs.set(None);
                attempt.set(*attempt + 1);
            });
            html! {
                <LoadError text={format!("The imports could not be loaded: {err}")} {on_retry} />
            }
        }
        Some(Ok(jobs)) if jobs.is_empty() => html! {
            <Empty
                title="No imports yet"
                text="Files you import are listed here with their result."
                test_id="imports-empty"
            />
        },
        Some(Ok(_)) => html! {
            <div data-testid="imports-table">
                { for running.iter().map(|job| view_running(job)) }
                if !finished.is_empty() {
                    <section>
                        <SectionHead title="Earlier imports" />
                        <NameTable
                            name="File"
                            columns={vec![("Collection", ""), ("Result", ""), ("Added", "r"), ("Date", "")]}
                            actions=false
                        >
                            { for finished.iter().map(|job| view_finished(job, &formats)) }
                        </NameTable>
                    </section>
                }
            </div>
        },
    };

    html! {
        <AppLayout title="Imports">
            <div data-testid="imports-page">
                <PageHead title="Imports">
                    <CsvImportButton main=true>{"Import a file"}</CsvImportButton>
                </PageHead>
                { content }
            </div>
        </AppLayout>
    }
}

fn is_running(job: &ImportJobDto) -> bool {
    matches!(job.status.as_str(), "pending" | "processing")
}

fn view_running(job: &ImportJobDto) -> Html {
    let title = match &job.collection_title {
        Some(collection) => format!("{} into {collection}", job.filename),
        None => job.filename.clone(),
    };
    let (done, all) = (job.processed_rows, job.total_rows);
    html! {
        <div class="box" data-testid="import-job-row">
            <div class="row" role="status">
                <b>{ title }</b>
                <span data-testid="import-job-status">
                    { view_status(
                        StatusKind::Waiting,
                        if job.status == "pending" { "Waiting" } else { "Running" },
                    ) }
                </span>
            </div>
            { view_progress("Imported rows", f64::from(done), f64::from(all)) }
            <p class="help">{ format!("{done} of {all} rows. You can leave this page.") }</p>
        </div>
    }
}

fn view_finished(job: &ImportJobDto, formats: &Formats) -> Html {
    let messages = import_messages(&job.errors);
    let added = usize::try_from(job.imported_items).unwrap_or(0);
    let all = usize::try_from(job.total_rows).unwrap_or(0);
    html! {
        <>
            <tr key={job.id.clone()} data-testid="import-job-row">
                <td class="nm">{ &job.filename }</td>
                <td data-label="Collection">
                    if let Some(ref id) = job.collection_id {
                        <NavLink to={Route::CollectionDetail { id: id.clone() }}>
                            { job.collection_title.as_ref().unwrap_or(id) }
                        </NavLink>
                    } else {
                        {"—"}
                    }
                </td>
                <td>
                    <span data-testid="import-job-status">
                        if job.status == "done" {
                            { view_status(StatusKind::Ok, "Finished") }
                        } else {
                            { view_status(StatusKind::Bad, "Stopped") }
                        }
                    </span>
                </td>
                <td class="r" data-label="Added">
                    if added < all {
                        { format!("{} of {}", format_count(added), format_count(all)) }
                    } else {
                        { format_count(added) }
                    }
                </td>
                <td data-label="Date">{ formats.timestamp(&job.created_at) }</td>
            </tr>
            if !messages.is_empty() {
                <tr class="notes" key={format!("{}-notes", job.id)}>
                    <td colspan="5">
                        { for messages.into_iter().map(|message| {
                            let (class, test_id) = if message.warning {
                                ("import-warning", "import-job-warning")
                            } else {
                                ("import-error", "import-job-error")
                            };
                            html! { <div {class} data-testid={test_id}>{ message.text }</div> }
                        }) }
                    </td>
                </tr>
            }
        </>
    }
}
