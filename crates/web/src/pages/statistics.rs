use koillection_shared::StatisticsDto;
use yew::prelude::*;

use crate::api;
use crate::auth::AuthContext;
use crate::components::form_state::use_load;
use crate::components::layout::AppLayout;
use crate::components::page_head::{PageHead, SectionHead};
use crate::components::page_task::spawn_page_task;
use crate::components::shared_layout::SharedLayout;
use crate::components::states::{Empty, Outline, Skeleton};
use crate::logic::charts::{week_from, DEFAULT_FIRST_WEEKDAY, MONTHS};
use crate::logic::format::format_count;
use crate::pages::shared::render_shared_not_found;
use crate::pages::statistics_charts::{
    named, BarChart, Calendar, CollectionBars, Evolution, NumberTables,
};

/// The weekday on which the calendar of the signed-in user starts. 0 is Sunday.
#[hook]
fn use_first_weekday() -> usize {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let first = use_state(|| DEFAULT_FIRST_WEEKDAY);
    {
        let first = first.clone();
        use_effect_with(auth.user.is_some(), move |signed_in| {
            let signed_in = *signed_in;
            spawn_page_task(async move {
                if signed_in {
                    if let Ok(me) = api::fetch_me().await {
                        first.set(usize::try_from(me.first_day_of_week).unwrap_or(0) % 7);
                    }
                }
            })
        });
    }
    *first
}

#[function_component(StatisticsPage)]
pub fn statistics_page() -> Html {
    let loader = use_load(api::fetch_statistics);
    html! {
        <AppLayout title="Statistics">
            <div data-testid="statistics-page">
                <PageHead title="Statistics" />
                { loader.view(|stats| html! { <Dashboard stats={(*stats).clone()} /> }) }
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
pub struct SharedStatisticsProps {
    pub username: String,
}

#[function_component(SharedStatisticsPage)]
pub fn shared_statistics_page(props: &SharedStatisticsProps) -> Html {
    let stats = use_state(|| None::<Result<StatisticsDto, String>>);
    {
        let stats = stats.clone();
        use_effect_with(props.username.clone(), move |username| {
            let username = username.clone();
            spawn_page_task(async move {
                stats.set(Some(api::fetch_shared_statistics(&username).await));
            })
        });
    }

    html! {
        <SharedLayout username={props.username.clone()} title="Statistics">
            <div data-testid="shared-statistics-page">
                <PageHead title="Statistics" />
                { match *stats {
                    Some(Ok(ref stats)) => html! {
                        <Dashboard stats={stats.clone()} username={props.username.clone()} />
                    },
                    Some(Err(ref err)) => render_shared_not_found(err),
                    None => html! {
                        <Skeleton outline={Outline::Grid} label="Loading statistics..." />
                    },
                } }
            </div>
        </SharedLayout>
    }
}

#[derive(Properties, PartialEq)]
struct DashboardProps {
    stats: StatisticsDto,
    /// The owner on a page for visitors.
    #[prop_or_default]
    username: Option<AttrValue>,
}

#[function_component(Dashboard)]
fn dashboard(props: &DashboardProps) -> Html {
    let first_weekday = use_first_weekday();
    let stats = &props.stats;
    let c = &stats.counters;
    let counters = [
        ("items", "item", "items", Some(c.items)),
        (
            "collections",
            "collection",
            "collections",
            Some(c.collections),
        ),
        ("wishlists", "wishlist", "wishlists", c.wishlists),
        ("wishes", "wish", "wishes", c.wishes),
        ("albums", "album", "albums", c.albums),
        ("photos", "photo", "photos", c.photos),
        ("tags", "tag", "tags", c.tags),
        ("signs", "signature", "signatures", c.signs),
    ];
    let scale = |texts: &[&str]| {
        texts
            .iter()
            .map(|text| (*text).to_string())
            .collect::<Vec<_>>()
    };
    let months: Vec<_> = MONTHS
        .iter()
        .zip(&stats.months_chart)
        .map(|(name, bucket)| ((*name).to_string(), bucket.count))
        .collect();
    let weekdays = week_from(first_weekday, &stats.week_days_chart);
    let hours = named(&stats.hours_chart, |hour| format!("{hour}:00"));
    let month_days = named(&stats.month_days_chart, |day| format!("Day {day}"));
    let has_numbers = !(stats.calendar.is_empty() && stats.items_evolution.is_empty());

    html! {
        <>
            <div class="kpi" data-testid="statistics-counters">
                { for counters.iter().filter_map(|(key, one, many, count)| {
                    // Counters of switched-off features are missing
                    let count = (*count)?;
                    Some(html! {
                        <div data-testid={format!("statistics-{key}")}>
                            <b>{ format_count(count as usize) }</b>
                            <span>{ if count == 1 { *one } else { *many } }</span>
                        </div>
                    })
                }) }
            </div>
            if !stats.items_evolution.is_empty() {
                <section data-testid="statistics-evolution">
                    <SectionHead title="Items over time" />
                    <Evolution points={stats.items_evolution.clone()} />
                </section>
            }
            if !stats.tree.children.is_empty() {
                <section data-testid="statistics-tree">
                    <SectionHead title="Items by collection" />
                    <CollectionBars
                        collections={stats.tree.children.clone()}
                        username={props.username.clone()}
                    />
                </section>
            }
            if !stats.calendar.is_empty() {
                <section data-testid="statistics-calendar">
                    <SectionHead title="When items were added" />
                    <Calendar years={stats.calendar.clone()} {first_weekday} />
                </section>
                <section class="g2 charts">
                    <BarChart
                        title="By month"
                        bars={months.clone()}
                        scale={MONTHS.iter().map(|month| month[..1].to_string()).collect::<Vec<_>>()}
                        test_id="statistics-months"
                    />
                    <BarChart
                        title="By day of the week"
                        bars={weekdays.clone()}
                        scale={weekdays.iter().map(|(name, _)| name[..3].to_string()).collect::<Vec<_>>()}
                        test_id="statistics-weekdays"
                    />
                    <BarChart
                        title="By hour"
                        bars={hours.clone()}
                        scale={scale(&["0:00", "12:00", "23:00"])}
                        test_id="statistics-hours"
                    />
                    <BarChart
                        title="By day of the month"
                        bars={month_days.clone()}
                        scale={scale(&["1", "15", "31"])}
                        test_id="statistics-month-days"
                    />
                </section>
            }
            if has_numbers {
                <NumberTables
                    years={stats.calendar.clone()}
                    evolution={stats.items_evolution.clone()}
                    charts={vec![
                        ("Month", months),
                        ("Day of the week", weekdays),
                        ("Hour", hours),
                        ("Day of the month", month_days),
                    ]}
                />
            } else if stats.tree.children.is_empty() {
                <Empty
                    title="No numbers yet"
                    text="Add a few items and come back."
                    test_id="statistics-empty"
                />
            }
        </>
    }
}
