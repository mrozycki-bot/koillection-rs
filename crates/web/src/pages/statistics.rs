use koillection_shared::{
    CalendarYearDto, ChartBucketDto, CollectionTreeNodeDto, ItemEvolutionPointDto, StatisticsDto,
};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::layout::AppLayout;
use crate::components::shared_layout::SharedLayout;
use crate::components::states::{Message, MessageKind, Outline, Skeleton};
use crate::formats::{use_formats, Formats};
use crate::pages::shared::render_shared_not_found;
use crate::router::Route;

#[function_component(StatisticsPage)]
pub fn statistics_page() -> Html {
    let formats = use_formats();
    let stats = use_state(|| Option::<StatisticsDto>::None);
    let error = use_state(|| Option::<String>::None);

    {
        let stats = stats.clone();
        let error = error.clone();
        use_effect_with((), move |()| {
            spawn_local(async move {
                match api::fetch_statistics().await {
                    Ok(data) => stats.set(Some(data)),
                    Err(err) => error.set(Some(err)),
                }
            });
            || ()
        });
    }

    html! {
        <AppLayout title="Statistics">
            <div class="statistics-page" data-testid="statistics-page">
                <div class="page-header">
                    <h1>{"Statistics"}</h1>
                </div>
                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                } else if let Some(ref data) = *stats {
                    { render_statistics_dashboard(data, &formats, None) }
                } else {
                    <Skeleton outline={Outline::Grid} label="Loading statistics..." />
                }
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
    let formats = use_formats();
    let stats = use_state(|| Option::<StatisticsDto>::None);
    let error = use_state(|| Option::<String>::None);
    let username = props.username.clone();

    {
        let stats = stats.clone();
        let error = error.clone();
        let username = username.clone();
        use_effect_with(username, move |uname| {
            let uname = uname.clone();
            spawn_local(async move {
                match api::fetch_shared_statistics(&uname).await {
                    Ok(data) => stats.set(Some(data)),
                    Err(err) => error.set(Some(err)),
                }
            });
            || ()
        });
    }

    html! {
        <SharedLayout username={props.username.clone()} title="Statistics">
            <div class="statistics-page" data-testid="shared-statistics-page">
                <div class="page-header">
                    <h1>{"Statistics"}</h1>
                </div>
                if let Some(ref err) = *error {
                    { render_shared_not_found(err) }
                } else if let Some(ref data) = *stats {
                    { render_statistics_dashboard(data, &formats, Some(&props.username)) }
                } else {
                    <Skeleton outline={Outline::Grid} label="Loading statistics..." />
                }
            </div>
        </SharedLayout>
    }
}

fn render_statistics_dashboard(
    stats: &StatisticsDto,
    formats: &Formats,
    shared_username: Option<&str>,
) -> Html {
    let c = &stats.counters;
    let counters = [
        ("collections", "Collections", Some(c.collections)),
        ("items", "Items", Some(c.items)),
        ("tags", "Tags", c.tags),
        ("signs", "Signatures", c.signs),
        ("wishlists", "Wishlists", c.wishlists),
        ("wishes", "Wishes", c.wishes),
        ("albums", "Albums", c.albums),
        ("photos", "Photos", c.photos),
    ];
    html! {
        <>
            <section class="stats-counters" data-testid="statistics-counters">
                { for counters.iter().filter_map(|(key, label, count)| {
                    // Counters of switched-off features are missing
                    let count = (*count)?;
                    Some(html! {
                        <div class="stat-card" data-testid={format!("statistics-{key}")}>
                            <div class="stat-value">{ count }</div>
                            <div class="stat-label">{ *label }</div>
                        </div>
                    })
                }) }
            </section>

            <div class="stats-grid">
                <section class="card stats-panel" data-testid="statistics-evolution">
                    <h2>{"Items Evolution"}</h2>
                    { render_evolution_chart(&stats.items_evolution, formats) }
                </section>

                <section class="card stats-panel" data-testid="statistics-tree">
                    <h2>{"Collection Hierarchy"}</h2>
                    if stats.tree.children.is_empty() {
                        <p class="text-muted">{"No collections yet."}</p>
                    } else {
                        <ul class="collection-tree">
                            { for stats.tree.children.iter().map(|node| render_tree_node(node, shared_username)) }
                        </ul>
                    }
                </section>
            </div>

            <section class="card stats-panel" data-testid="statistics-calendar">
                <h2>{"Item Creation Calendar"}</h2>
                if stats.calendar.is_empty() {
                    <p class="text-muted">{"No item activity yet."}</p>
                } else {
                    { for stats.calendar.iter().map(|year| render_calendar_year(year, formats)) }
                }
            </section>

            <div class="stats-grid">
                <section class="card stats-panel">
                    <h2>{"Activity by Hour"}</h2>
                    { render_bar_chart(&stats.hours_chart) }
                </section>
                <section class="card stats-panel">
                    <h2>{"Activity by Day of Week"}</h2>
                    { render_bar_chart(&stats.week_days_chart) }
                </section>
                <section class="card stats-panel">
                    <h2>{"Activity by Day of Month"}</h2>
                    { render_bar_chart(&stats.month_days_chart) }
                </section>
                <section class="card stats-panel">
                    <h2>{"Activity by Month"}</h2>
                    { render_bar_chart(&stats.months_chart) }
                </section>
            </div>
        </>
    }
}

fn render_tree_node(node: &CollectionTreeNodeDto, shared_username: Option<&str>) -> Html {
    let route = match shared_username {
        Some(u) => Route::SharedCollectionDetail {
            username: u.to_string(),
            id: node.id.clone(),
        },
        None => Route::CollectionDetail {
            id: node.id.clone(),
        },
    };
    html! {
        <li>
            <Link<Route> to={route}>{ &node.name }</Link<Route>>
            if !node.children.is_empty() {
                <ul class="collection-tree">
                    { for node.children.iter().map(|child| render_tree_node(child, shared_username)) }
                </ul>
            }
        </li>
    }
}

fn render_calendar_year(year: &CalendarYearDto, formats: &Formats) -> Html {
    let max_count = year.days.iter().map(|d| d.count).max().unwrap_or(1).max(1);
    html! {
        <div class="calendar-year">
            <h3>{ year.year }</h3>
            <div class="calendar-cells">
                { for year.days.iter().map(|day| {
                    let level = ((day.count * 4 + max_count - 1) / max_count).clamp(1, 4);
                    let date = formats.day(&day.date);
                    html! {
                        <div
                            class={format!("calendar-cell level-{level}")}
                            title={format!("{date}: {} item(s)", day.count)}
                        >
                            <span class="calendar-date">{ date }</span>
                            <span class="calendar-count">{ day.count }</span>
                        </div>
                    }
                }) }
            </div>
        </div>
    }
}

fn render_bar_chart(buckets: &[ChartBucketDto]) -> Html {
    let max_val = buckets.iter().map(|b| b.count).max().unwrap_or(0).max(1);
    html! {
        <div class="bar-chart">
            { for buckets.iter().map(|b| {
                let pct = (b.count as f64 / max_val as f64) * 100.0;
                html! {
                    <div class="bar-col" title={format!("{}: {}", b.abscissa, b.count)}>
                        <div class="bar-track">
                            <div class="bar-fill" style={format!("height: {pct:.1}%")} />
                        </div>
                        <div class="bar-label">{ &b.abscissa }</div>
                    </div>
                }
            }) }
        </div>
    }
}

fn render_evolution_chart(points: &[ItemEvolutionPointDto], formats: &Formats) -> Html {
    if points.is_empty() {
        return html! { <p class="text-muted">{"No item evolution data yet."}</p> };
    }

    let width = 480.0_f64;
    let height = 160.0_f64;
    let pad = 20.0_f64;
    let max_total = points.iter().map(|p| p.total).max().unwrap_or(1).max(1) as f64;
    let count = points.len();

    let coords: Vec<(f64, f64)> = points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let x = if count <= 1 {
                width / 2.0
            } else {
                pad + (i as f64 / (count - 1) as f64) * (width - 2.0 * pad)
            };
            let y = height - pad - ((p.total.max(0) as f64) / max_total) * (height - 2.0 * pad);
            (x, y)
        })
        .collect();

    let polyline_points = coords
        .iter()
        .map(|(x, y)| format!("{x:.1},{y:.1}"))
        .collect::<Vec<_>>()
        .join(" ");

    let first_date = points.first().map(|p| formats.day(&p.date));
    let last_date = points.last().map(|p| formats.day(&p.date));
    let last_total = points.last().map(|p| p.total).unwrap_or(0);

    html! {
        <div class="evolution-chart">
            <svg viewBox={format!("0 0 {width} {height}")} class="evolution-svg">
                <polyline
                    fill="none"
                    stroke="var(--accent)"
                    stroke-width="2.5"
                    points={polyline_points}
                />
                { for coords.iter().zip(points.iter()).map(|((x, y), p)| {
                    html! {
                        <circle cx={format!("{x:.1}")} cy={format!("{y:.1}")} r="3.5" fill="var(--accent)">
                            <title>{ format!("{}: {} items", formats.day(&p.date), p.total) }</title>
                        </circle>
                    }
                }) }
            </svg>
            <div class="evolution-caption">
                <span>{ first_date }</span>
                <span>{ format!("Current total: {last_total}") }</span>
                <span>{ last_date }</span>
            </div>
        </div>
    }
}
