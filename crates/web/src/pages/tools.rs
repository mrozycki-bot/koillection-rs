use koillection_shared::{CollectionDto, Feature, PrintableListDto};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::features::IfFeature;
use crate::components::layout::AppLayout;
use crate::components::nav_link::NavLink;
use crate::components::states::{Message, MessageKind, Outline, Skeleton};
use crate::router::Route;

#[function_component(ToolsPage)]
pub fn tools_page() -> Html {
    let collections = use_state(Vec::<CollectionDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| Option::<String>::None);

    {
        let collections = collections.clone();
        let loading = loading.clone();
        let error = error.clone();
        use_effect_with((), move |()| {
            spawn_local(async move {
                match api::fetch_all_collections().await {
                    Ok(cols) => {
                        collections.set(cols);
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

    html! {
        <AppLayout title="Import and export">
            <div data-testid="tools-page">
                <div class="page-header">
                    <h1>{"Import and export"}</h1>
                    <div class="page-actions">
                        <IfFeature feature={Feature::Import}>
                            <NavLink to={Route::Imports} class="btn" test_id="nav-imports">
                                <span data-testid="tools-imports-link">{"Earlier imports"}</span>
                            </NavLink>
                        </IfFeature>
                    </div>
                </div>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }

                <div class="card" style="margin-bottom: 1.5rem;">
                    <h2>{"Exports"}</h2>
                    <p>{"Export your collections, items, and uploaded images."}</p>
                    <div class="page-actions" style="margin-top: 1rem;">
                        <a
                            href="/tools/export/csv"
                            download="koillection-export.csv"
                            class="btn btn-primary"
                            data-testid="export-csv-btn"
                        >
                            {"Export CSV"}
                        </a>
                        <a
                            href="/tools/export/images"
                            download="koillection-images.zip"
                            class="btn btn-secondary"
                            data-testid="export-images-btn"
                        >
                            {"Export Images (ZIP)"}
                        </a>
                        <Link<Route> to={Route::PrintableList} classes="btn btn-secondary">
                            <span data-testid="export-printable-list-btn">{"Printable List"}</span>
                        </Link<Route>>
                        <a
                            href="/tools/export/printable-list"
                            target="_blank"
                            rel="noopener noreferrer"
                            class="btn btn-secondary"
                            data-testid="export-printable-html-btn"
                        >
                            {"Open Printable HTML"}
                        </a>
                        <Link<Route> to={Route::GitHubPagesExport} classes="btn btn-primary">
                            <span data-testid="export-github-pages-btn">{"Export to GitHub Pages"}</span>
                        </Link<Route>>
                    </div>
                </div>

                <IfFeature feature={Feature::Import}>
                    <div class="card">
                        <h2>{"Bulk CSV Imports"}</h2>
                        <p>{"Select a collection to start a 4-step CSV + optional images ZIP import."}</p>
                        if *loading {
                            <Skeleton outline={Outline::Grid} label="Loading collections..." />
                        } else if collections.is_empty() {
                            <p>{"Create a collection first to import items."}</p>
                        } else {
                            <ul class="entity-list" data-testid="tools-import-collections">
                                { for collections.iter().map(|col| {
                                    let id = col.id.clone();
                                    html! {
                                        <li style="display:flex;justify-content:space-between;align-items:center;padding:0.5rem 0;border-bottom:1px solid var(--line);">
                                            <span>{ &col.title }</span>
                                            <Link<Route> to={Route::CollectionImport { id }} classes="btn btn-secondary btn-sm">
                                                {"Import CSV"}
                                            </Link<Route>>
                                        </li>
                                    }
                                }) }
                            </ul>
                        }
                    </div>
                </IfFeature>
            </div>
        </AppLayout>
    }
}

#[function_component(PrintableListPage)]
pub fn printable_list_page() -> Html {
    let data = use_state(|| Option::<PrintableListDto>::None);
    let loading = use_state(|| true);
    let error = use_state(|| Option::<String>::None);

    {
        let data = data.clone();
        let loading = loading.clone();
        let error = error.clone();
        use_effect_with((), move |()| {
            spawn_local(async move {
                match api::fetch_printable_list().await {
                    Ok(list) => {
                        data.set(Some(list));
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

    let on_print = Callback::from(|_: MouseEvent| {
        if let Some(window) = web_sys::window() {
            let _ = window.print();
        }
    });

    html! {
        <AppLayout title="Printable List">
            <div data-testid="printable-list-page">
                <div class="page-header">
                    <h1>{"Printable List"}</h1>
                    <div class="page-actions">
                        <button type="button" class="btn btn-primary" data-testid="print-list-btn" onclick={on_print}>
                            {"Print"}
                        </button>
                        <Link<Route> to={Route::Tools} classes="btn btn-secondary">
                            {"Back to Tools"}
                        </Link<Route>>
                    </div>
                </div>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }

                if *loading {
                    <Skeleton outline={Outline::Table} label="Loading printable list..." />
                } else if let Some(ref list) = *data {
                    <div>
                        <p class="text-muted">
                            { format!("{} collections, {} items", list.total_collections, list.total_items) }
                        </p>
                        { for list.collections.iter().map(|col| {
                            html! {
                                <section class="card" style="margin-bottom: 1rem;">
                                    <h2>{ &col.title }</h2>
                                    if col.items.is_empty() {
                                        <p class="text-muted">{"No items"}</p>
                                    } else {
                                        <ul>
                                            { for col.items.iter().map(|item| {
                                                html! {
                                                    <li>
                                                        <strong>{ &item.name }</strong>
                                                        if item.quantity > 1 {
                                                            { format!(" (x{})", item.quantity) }
                                                        }
                                                        if !item.tags.is_empty() {
                                                            { format!(" — [{}]", item.tags.join(", ")) }
                                                        }
                                                    </li>
                                                }
                                            }) }
                                        </ul>
                                    }
                                </section>
                            }
                        }) }
                    </div>
                }
            </div>
        </AppLayout>
    }
}
