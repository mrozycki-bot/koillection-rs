use koillection_shared::{Feature, PrintableCollectionDto};
use yew::prelude::*;

use crate::api;
use crate::components::add_dialog::CsvImportButton;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::features::{use_feature, IfFeature};
use crate::components::form_state::use_load;
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::page_head::{PageHead, SectionHead};
use crate::components::page_task::spawn_page_task;
use crate::formats::use_formats;
use crate::i18n::Counted;
use crate::logic::import_problems::imports_summary;
use crate::router::Route;

#[derive(Properties, PartialEq)]
struct ToolProps {
    icon: Icon,
    title: &'static str,
    text: AttrValue,
    /// The button that opens it.
    children: Html,
}

#[function_component(Tool)]
fn tool(props: &ToolProps) -> Html {
    html! {
        <li>
            { props.icon }
            <div>
                <b>{ props.title }</b>
                <p>{ &props.text }</p>
            </div>
            { props.children.clone() }
        </li>
    }
}

/// The word on a button, and what it stands for without the text next to it.
fn view_action(word: &'static str, full: &'static str) -> Html {
    html! { <><span aria-hidden="true">{ word }</span><span class="sr">{ full }</span></> }
}

#[function_component(ToolsPage)]
pub fn tools_page() -> Html {
    let formats = use_formats();
    let can_import = use_feature(Feature::Import);
    let last_export = use_state(|| None::<String>);
    let imports = use_state(|| None::<String>);

    {
        let last_export = last_export.clone();
        use_effect_with((), move |()| {
            // The page is complete without it
            spawn_page_task(async move {
                if let Ok(config) = api::fetch_github_pages_config().await {
                    last_export.set(config.last_export_at);
                }
            })
        });
    }
    {
        let imports = imports.clone();
        use_effect_with(can_import, move |&can_import| {
            spawn_page_task(async move {
                if !can_import {
                    return;
                }
                if let Ok(jobs) = api::fetch_imports().await {
                    let stopped = jobs.iter().filter(|job| job.status == "failed").count();
                    imports.set(Some(imports_summary(jobs.len(), stopped)));
                }
            })
        });
    }

    let website = match &*last_export {
        Some(time) => format!(
            "Your public collections as a website, on GitHub Pages or any other host. Last export: {}.",
            formats.timestamp(time)
        ),
        None => {
            "Your public collections as a website, on GitHub Pages or any other host.".to_string()
        }
    };

    html! {
        <AppLayout title="Import and export">
            <div class="narrow" data-testid="tools-page">
                <PageHead title="Import and export" />
                <section>
                    <SectionHead title="Publish" />
                    <ul class="tools">
                        <Tool icon={Icon::Branch} title="Website in a git repository" text={website}>
                            <LinkButton
                                to={Route::GitHubPagesExport}
                                test_id="export-github-pages-btn"
                            >
                                { view_action("Open", "Open the website in a git repository") }
                            </LinkButton>
                        </Tool>
                    </ul>
                </section>
                <IfFeature feature={Feature::Import}>
                    <section>
                        <SectionHead title="Import" />
                        <ul class="tools">
                            <Tool
                                icon={Icon::Upload}
                                title="Items from a CSV file"
                                text="With images in a ZIP file, if you have them."
                            >
                                <CsvImportButton>
                                    { view_action("Import", "Import items from a CSV file") }
                                </CsvImportButton>
                            </Tool>
                            <Tool
                                icon={Icon::Clock}
                                title="Earlier imports"
                                text={imports.as_ref().map_or("See how they ended.".into(), |text| {
                                    AttrValue::from(text.clone())
                                })}
                            >
                                <LinkButton to={Route::Imports} test_id="nav-imports">
                                    <span data-testid="tools-imports-link">
                                        { view_action("Show", "Show earlier imports") }
                                    </span>
                                </LinkButton>
                            </Tool>
                        </ul>
                    </section>
                </IfFeature>
                <section>
                    <SectionHead title="Export" />
                    <ul class="tools">
                        <Tool
                            icon={Icon::Download}
                            title="Items as CSV"
                            text="All items with their names and collections."
                        >
                            <a
                                href="/tools/export/csv"
                                download="koillection-export.csv"
                                class="btn"
                                data-testid="export-csv-btn"
                            >
                                { view_action("Download", "Download items as CSV") }
                            </a>
                        </Tool>
                        <Tool
                            icon={Icon::Photo}
                            title="Images as ZIP"
                            text="Everything you have uploaded, also videos and other files."
                        >
                            <a
                                href="/tools/export/images"
                                download="koillection-images.zip"
                                class="btn"
                                data-testid="export-images-btn"
                            >
                                { view_action("Download", "Download images as ZIP") }
                            </a>
                        </Tool>
                        <Tool
                            icon={Icon::Print}
                            title="List for printing"
                            text="All items by collection, on paper or as a PDF."
                        >
                            <LinkButton to={Route::PrintableList}>
                                <span data-testid="export-printable-list-btn">
                                    { view_action("Open", "Open the list for printing") }
                                </span>
                            </LinkButton>
                        </Tool>
                    </ul>
                </section>
            </div>
        </AppLayout>
    }
}

/// The same list as `render_printable_list_html` of the server, inside of the app.
#[function_component(PrintableListPage)]
pub fn printable_list_page() -> Html {
    let formats = use_formats();
    let loader = use_load(api::fetch_printable_list);
    let facts = loader.ready().map(|list| {
        vec![
            html! { { formats.count(Counted::Collections, list.total_collections) } },
            html! { { formats.count(Counted::Items, list.total_items) } },
        ]
    });
    let on_print = Callback::from(|_: MouseEvent| {
        let _ = gloo_utils::window().print();
    });

    html! {
        <AppLayout title="List for printing">
            <div class="narrow" data-testid="printable-list-page">
                <PageHead title="List for printing" facts={facts.unwrap_or_default()}>
                    <Button
                        kind={ButtonKind::Main}
                        icon={Icon::Print}
                        onclick={on_print}
                        test_id="print-list-btn"
                    >
                        {"Print"}
                    </Button>
                    <a
                        href="/tools/export/printable-list"
                        target="_blank"
                        rel="noopener noreferrer"
                        class="btn"
                        data-testid="export-printable-html-btn"
                    >
                        { Icon::Public }{"Open as a page of its own"}
                    </a>
                </PageHead>
                { loader.view(|list| list.collections.iter().map(view_collection).collect()) }
            </div>
        </AppLayout>
    }
}

fn view_collection(collection: &PrintableCollectionDto) -> Html {
    html! {
        <section key={collection.id.clone()}>
            <SectionHead title={collection.title.clone()} />
            if collection.items.is_empty() {
                <p class="mute">{"No items"}</p>
            } else {
                <table class="paper">
                    <thead>
                        <tr>
                            <th>{"Name"}</th>
                            <th>{"Tags"}</th>
                            <th class="r">{"Quantity"}</th>
                        </tr>
                    </thead>
                    <tbody>
                        { for collection.items.iter().map(|item| html! {
                            <tr>
                                <td>{ &item.name }</td>
                                <td>{ item.tags.join(", ") }</td>
                                <td class="r">{ item.quantity }</td>
                            </tr>
                        }) }
                    </tbody>
                </table>
            }
        </section>
    }
}
