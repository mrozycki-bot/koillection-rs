use koillection_shared::AdminErrorDto;
use yew::prelude::*;

use super::AdminPage;
use crate::api;
use crate::components::form_state::use_load;
use crate::components::marks::{view_status, StatusKind};
use crate::components::name_table::NameTable;
use crate::components::nav_link::NavLink;
use crate::components::page_head::PageHead;
use crate::components::paged_list::use_whole_list;
use crate::components::states::Empty;
use crate::formats::use_formats;
use crate::router::Route;

#[function_component(AdminErrorsPage)]
pub fn admin_errors_page() -> Html {
    html! {
        <AdminPage title="Errors" tab={Route::AdminErrors} test_id="admin-errors-page">
            <PageHead title="Errors" />
            <section><Errors /></section>
        </AdminPage>
    }
}

/// Levels below 400 are warnings and notes.
fn view_level(entry: &AdminErrorDto) -> Html {
    let kind = if entry.level >= 400 {
        StatusKind::Bad
    } else {
        StatusKind::Waiting
    };
    view_status(kind, &entry.level_name)
}

#[function_component(Errors)]
fn errors() -> Html {
    let formats = use_formats();
    let errors = use_whole_list(api::fetch_admin_errors);
    let empty = html! {
        <Empty title="No errors" text="Problems of the server are listed here." />
    };
    errors.view("errors", empty, |all| {
        html! {
            <NameTable
                name="Message"
                columns={vec![("Level", ""), ("Times", "r"), ("Last", "")]}
                actions=false
                test_id="admin-errors-table"
            >
                { for all.iter().map(|entry| html! {
                    <tr key={entry.id.clone()}>
                        <td class="nm">
                            <NavLink to={Route::AdminErrorDetail { id: entry.id.clone() }}>
                                <span class="clamped">{ &entry.message }</span>
                            </NavLink>
                        </td>
                        <td>{ view_level(entry) }</td>
                        <td class="r" data-label="Times">{ entry.count }</td>
                        <td class="nowrap" data-label="Last">{ formats.timestamp(&entry.last_occurrence_at) }</td>
                    </tr>
                }) }
            </NameTable>
        }
    })
}

#[derive(Properties, PartialEq)]
pub struct AdminErrorDetailProps {
    pub id: String,
}

#[function_component(AdminErrorDetailPage)]
pub fn admin_error_detail_page(props: &AdminErrorDetailProps) -> Html {
    html! {
        <AdminPage
            title="Error details"
            tab={Route::AdminErrors}
            test_id="admin-error-detail-page"
        >
            <ErrorDetail key={props.id.clone()} id={props.id.clone()} />
        </AdminPage>
    }
}

#[function_component(ErrorDetail)]
fn error_detail(props: &AdminErrorDetailProps) -> Html {
    let formats = use_formats();
    let id = props.id.clone();
    let loader = use_load(move || {
        let id = id.clone();
        async move { api::fetch_admin_error(&id).await }
    });
    loader.view(|entry| {
        html! {
            <>
                <PageHead title="Error details" />
                <p class="message">{ &entry.message }</p>
                <dl class="pairs">
                    <dt>{"Level"}</dt>
                    <dd>{ view_level(&entry) }</dd>
                    <dt>{"Times"}</dt>
                    <dd>{ entry.count }</dd>
                    <dt>{"First"}</dt>
                    <dd>{ formats.timestamp(&entry.created_at) }</dd>
                    <dt>{"Last"}</dt>
                    <dd>{ formats.timestamp(&entry.last_occurrence_at) }</dd>
                </dl>
                <section>
                    <h2>{"Trace"}</h2>
                    <pre class="box" tabindex="0">
                        { serde_json::to_string_pretty(&entry.trace).unwrap_or_default() }
                    </pre>
                </section>
            </>
        }
    })
}
