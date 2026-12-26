use gloo_timers::future::TimeoutFuture;
use koillection_shared::LogDto;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::AuthContext;
use crate::components::field::Checkbox;
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::menu::Menu;
use crate::components::name_filter::view_no_match;
use crate::components::nav_link::NavLink;
use crate::components::page_head::PageHead;
use crate::components::page_task::spawn_page_task;
use crate::components::paged_list::use_numbered_list_at;
use crate::components::states::Empty;
use crate::formats::{use_formats, Formats};
use crate::logic::format::short_class_label;
use crate::logic::history_filter::{
    chosen_text, toggle, HistoryFilter, HistoryQuery, CLASSES, TYPES,
};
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
        let onchange = open.reform(move |_: bool| HistoryQuery::new(&changed, 1));
        html! { <Checkbox {label} {checked} {onchange} {test_id} /> }
    };
    let chosen_classes: Vec<_> = CLASSES
        .iter()
        .filter(|class| filter.classes.contains(&class.value))
        .map(|class| class.many)
        .collect();
    let chosen_types: Vec<_> = TYPES
        .iter()
        .filter(|(value, _)| filter.types.contains(value))
        .map(|(_, label)| *label)
        .collect();
    let empty = if filter == HistoryFilter::default() {
        html! {
            <Empty
                title="Nothing has happened yet"
                text="Everything you add or delete is listed here."
                test_id="history-empty"
            />
        }
    } else {
        view_no_match()
    };

    html! {
        <AppLayout title="History">
            <div data-testid="history-page">
                <PageHead title="History">
                    <Menu
                        label={html! { <>{ chosen_text("Everything", &chosen_classes) }{ Icon::Down }</> }}
                        from_left=true
                        stays_open=true
                        test_id="history-classes"
                    >
                        { for CLASSES.iter().filter_map(|class| {
                            let checked = filter.classes.contains(&class.value);
                            // A chosen kind stays visible, because otherwise nobody could remove it
                            let offered = class.feature.is_none_or(|feature| auth.has_feature(feature));
                            if !offered && !checked {
                                return None;
                            }
                            let mut changed = filter.clone();
                            toggle(&mut changed.classes, class.value);
                            let test_id = format!("history-class-{}", class.value);
                            Some(checkbox(class.many, test_id, checked, changed))
                        }) }
                    </Menu>
                    <Menu
                        label={html! { <>{ chosen_text("Added and deleted", &chosen_types) }{ Icon::Down }</> }}
                        from_left=true
                        stays_open=true
                        test_id="history-types"
                    >
                        { for TYPES.iter().map(|(value, label)| {
                            let mut changed = filter.clone();
                            toggle(&mut changed.types, value);
                            let checked = filter.types.contains(value);
                            checkbox(label, format!("history-type-{value}"), checked, changed)
                        }) }
                    </Menu>
                    <label class="find">
                        { Icon::Search }
                        <input
                            type="search"
                            placeholder="Filter by name"
                            aria-label="Filter by name"
                            data-testid="history-term"
                            value={(*typed).clone()}
                            oninput={on_term}
                        />
                    </label>
                </PageHead>
                <section>
                    { logs.view("history", empty, |entries| view_days(entries, &formats, &auth)) }
                </section>
            </div>
        </AppLayout>
    }
}

/// The entries below the day on which they happened, newest first like the entries.
fn view_days(entries: &[LogDto], formats: &Formats, auth: &AuthContext) -> Html {
    let (today, yesterday) = (formats.today(), formats.yesterday());
    let dated: Vec<_> = entries
        .iter()
        .map(|entry| {
            let (day, time) = formats.day_and_time(&entry.logged_at).unwrap_or_default();
            (day, time, entry)
        })
        .collect();
    dated
        .chunk_by(|(day, ..), (other, ..)| day == other)
        .map(|entries| {
            let day = &entries[0].0;
            let shown = formats.day(day);
            let heading = if *day == today {
                format!("Today, {shown}")
            } else if *day == yesterday {
                format!("Yesterday, {shown}")
            } else {
                shown
            };
            html! {
                <div key={day.clone()} data-testid="history-day">
                    <h2 class="day">{ heading }</h2>
                    <ul class="logs">
                        { for entries.iter().map(|(_, time, entry)| {
                            view_entry(entry, time, formats, auth)
                        }) }
                    </ul>
                </div>
            }
        })
        .collect()
}

fn view_entry(entry: &LogDto, time: &str, formats: &Formats, auth: &AuthContext) -> Html {
    let name = short_class_label(&entry.object_class);
    let class = CLASSES.iter().find(|class| class.class == name);
    let kind = class.map_or(name, |class| class.one);
    let is_deletion = entry.log_type.as_deref() == Some("delete");
    let action = if is_deletion { "deleted" } else { "added" };
    let has_page = class.is_some_and(|class| {
        !entry.object_deleted
            && class
                .feature
                .is_none_or(|feature| auth.has_feature(feature))
    });
    let route = has_page
        .then(|| route_of(name, entry.object_id.clone()))
        .flatten();

    html! {
        <li key={entry.id.clone()} class="log" data-testid="history-row">
            <time datetime={entry.logged_at.clone()} title={formats.timestamp(&entry.logged_at)}>
                { time }
            </time>
            <span class={if is_deletion { "gone" } else { "new" }}>
                { Html::from(if is_deletion { Icon::Delete } else { Icon::Plus }) }
            </span>
            <span class="what">
                if let Some(to) = route {
                    <NavLink {to}>{ &entry.object_label }</NavLink>
                } else {
                    { &entry.object_label }
                }
                { " " }
                <small>
                    { action }
                    if entry.object_deleted && !is_deletion {
                        { ", deleted since then" }
                    }
                </small>
            </span>
            <small>{ kind }</small>
        </li>
    }
}

/// The page of an object, `None` for kinds that have none. `class` is its name in Legacy PHP.
fn route_of(class: &str, id: String) -> Option<Route> {
    Some(match class {
        "Collection" => Route::CollectionDetail { id },
        "Item" => Route::ItemDetail { id },
        "Tag" => Route::TagDetail { id },
        "Wishlist" => Route::WishlistDetail { id },
        "Album" => Route::AlbumDetail { id },
        "Inventory" => Route::InventoryDetail { id },
        "Template" => Route::TemplateEdit { id },
        "ChoiceList" => Route::ChoiceListEdit { id },
        _ => return None,
    })
}
