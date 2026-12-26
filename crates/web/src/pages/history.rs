use gloo_timers::future::TimeoutFuture;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::AuthContext;
use crate::components::layout::AppLayout;
use crate::components::page_task::spawn_page_task;
use crate::components::paged_list::use_numbered_list_at;
use crate::components::states::Empty;
use crate::formats::use_formats;
use crate::logic::format::short_class_label;
use crate::logic::history_filter::{toggle, HistoryFilter, HistoryQuery, CLASSES, TYPES};
use crate::router::Route;

const LOGS_PER_PAGE: usize = 50;
const TYPING_PAUSE_MS: u32 = 300;

#[function_component(HistoryPage)]
pub fn history_page() -> Html {
    let formats = use_formats();
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let navigator = use_navigator().expect("Navigator must be available");
    let query = use_location()
        .and_then(|location| location.query::<HistoryQuery>().ok())
        .unwrap_or_default();
    let filter = query.filter();

    // Failures are impossible, because the query has only texts
    let open = {
        let navigator = navigator.clone();
        Callback::from(move |query: HistoryQuery| {
            let _ = navigator.push_with_query(&Route::History, &query);
        })
    };
    let correct = Callback::from(move |query: HistoryQuery| {
        let _ = navigator.replace_with_query(&Route::History, &query);
    });

    let logs = {
        let filter_of_page = filter.clone();
        let filter_of_last = filter.clone();
        use_numbered_list_at(
            filter.clone(),
            query.page(),
            LOGS_PER_PAGE,
            open.reform(move |page| HistoryQuery::new(&filter_of_page, page)),
            correct.reform(move |page| HistoryQuery::new(&filter_of_last, page)),
            |filter, page| api::fetch_logs(&filter, page, LOGS_PER_PAGE),
        )
    };

    let typed = use_state_eq(|| filter.term.clone());
    {
        // Another address, for example after "Back"
        let typed = typed.clone();
        use_effect_with(filter.term.clone(), move |term| {
            if typed.trim() != term {
                typed.set(term.clone());
            }
        });
    }
    {
        // Also starts again when another filter changes, so that it never brings back the old one
        let changed = HistoryFilter {
            term: typed.trim().to_string(),
            ..filter.clone()
        };
        use_effect_with((changed, filter.clone()), move |(changed, filter)| {
            let changed = (changed != filter).then(|| changed.clone());
            spawn_page_task(async move {
                if let Some(changed) = changed {
                    TimeoutFuture::new(TYPING_PAUSE_MS).await;
                    // Not one entry in the history of the browser for every pause
                    correct.emit(HistoryQuery::new(&changed, 1));
                }
            })
        });
    }
    let on_term = {
        let typed = typed.clone();
        Callback::from(move |e: InputEvent| {
            typed.set(e.target_unchecked_into::<HtmlInputElement>().value());
        })
    };

    let checkbox = |label: &'static str, test_id: String, checked: bool, changed: HistoryFilter| {
        let onchange = open.reform(move |_: Event| HistoryQuery::new(&changed, 1));
        html! {
            <label>
                <input type="checkbox" data-testid={test_id} {checked} {onchange} />
                { label }
            </label>
        }
    };

    html! {
        <AppLayout title="History">
            <div data-testid="history-page">
                <div class="page-header">
                    <h1>{"History"}</h1>
                </div>

                <div class="form-group" style="max-width:360px;">
                    <input
                        type="search"
                        placeholder="Filter by name"
                        aria-label="Filter by name"
                        data-testid="history-term"
                        value={(*typed).clone()}
                        oninput={on_term}
                    />
                </div>
                <fieldset class="list-options">
                    <legend>{"Types"}</legend>
                    { for CLASSES.iter().filter_map(|(value, label, feature)| {
                        let checked = filter.classes.contains(value);
                        // A chosen type stays visible, because otherwise nobody could remove it
                        let offered = feature.is_none_or(|feature| auth.has_feature(feature));
                        if !offered && !checked {
                            return None;
                        }
                        let mut changed = filter.clone();
                        toggle(&mut changed.classes, value);
                        Some(checkbox(label, format!("history-class-{value}"), checked, changed))
                    }) }
                </fieldset>
                <fieldset class="list-options">
                    <legend>{"Actions"}</legend>
                    { for TYPES.iter().map(|(value, label)| {
                        let mut changed = filter.clone();
                        toggle(&mut changed.types, value);
                        let checked = filter.types.contains(value);
                        checkbox(label, format!("history-type-{value}"), checked, changed)
                    }) }
                </fieldset>

                { logs.view(
                    "history",
                    html! {
                        <Empty title="No history entries found." />
                    },
                    |entries| html! {
                        <div class="card">
                            <table class="data-table">
                                <thead>
                                    <tr>
                                        <th>{"Date"}</th>
                                        <th>{"Action"}</th>
                                        <th>{"Type"}</th>
                                        <th>{"Object"}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    { for entries.iter().map(|entry| {
                                        let action = entry.log_type.as_deref().unwrap_or("event");
                                        html! {
                                            <tr data-testid="history-row">
                                                <td>{ formats.timestamp(&entry.logged_at) }</td>
                                                <td>
                                                    <span class="badge">{ action }</span>
                                                </td>
                                                <td>{ short_class_label(&entry.object_class) }</td>
                                                <td>
                                                    { &entry.object_label }
                                                    if entry.object_deleted {
                                                        <span style="opacity:0.6;margin-left:0.4rem;">{"(deleted)"}</span>
                                                    }
                                                </td>
                                            </tr>
                                        }
                                    }) }
                                </tbody>
                            </table>
                        </div>
                    },
                ) }
            </div>
        </AppLayout>
    }
}
