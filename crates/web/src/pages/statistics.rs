use koillection_shared::{
    CalendarYearDto, ChartBucketDto, CollectionTreeNodeDto, ItemEvolutionPointDto, StatisticsDto,
};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::layout::{AppLayout, SharedLayout};
use crate::router::Route;

#[function_component(StatisticsPage)]
pub fn statistics_page() -> Html {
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
                if let Some(ref err) = *error {
                    <div class="alert alert-error">{ err }</div>
                } else if let Some(ref data) = *stats {
                    { render_statistics_dashboard(data, None) }
                } else {
                    <div class="loading-inline">{"Loading statistics..."}</div>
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
                if let Some(ref err) = *error {
                    <div class="alert alert-error" data-testid="shared-not-found">{ err }</div>
                } else if let Some(ref data) = *stats {
                    { render_statistics_dashboard(data, Some(&props.username)) }
                } else {
                    <div class="loading-inline">{"Loading statistics..."}</div>
                }
            </div>
        </SharedLayout>
    }
}

fn render_statistics_dashboard(stats: &StatisticsDto, shared_username: Option<&str>) -> Html {
    let c = &stats.counters;
    html! {
        <>
            <section class="stats-counters" data-testid="statistics-counters">
                <div class="stat-card">
                    <div class="stat-value">{ c.collections }</div>
                    <div class="stat-label">{"Collections"}</div>
                </div>
                <div class="stat-card">
                    <div class="stat-value">{ c.items }</div>
                    <div class="stat-label">{"Items"}</div>
                </div>
                <div class="stat-card">
                    <div class="stat-value">{ c.tags }</div>
                    <div class="stat-label">{"Tags"}</div>
                </div>
                <div class="stat-card">
                    <div class="stat-value">{ c.signs }</div>
                    <div class="stat-label">{"Signatures"}</div>
                </div>
                <div class="stat-card">
                    <div class="stat-value">{ c.wishlists }</div>
                    <div class="stat-label">{"Wishlists"}</div>
                </div>
                <div class="stat-card">
                    <div class="stat-value">{ c.wishes }</div>
                    <div class="stat-label">{"Wishes"}</div>
                </div>
                <div class="stat-card">
                    <div class="stat-value">{ c.albums }</div>
                    <div class="stat-label">{"Albums"}</div>
                </div>
                <div class="stat-card">
                    <div class="stat-value">{ c.photos }</div>
                    <div class="stat-label">{"Photos"}</div>
                </div>
            </section>

            <div class="stats-grid">
                <section class="card stats-panel" data-testid="statistics-evolution">
                    <h3>{"Items Evolution"}</h3>
                    { render_evolution_chart(&stats.items_evolution) }
                </section>

                <section class="card stats-panel" data-testid="statistics-tree">
                    <h3>{"Collection Hierarchy"}</h3>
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
                <h3>{"Item Creation Calendar"}</h3>
                if stats.calendar.is_empty() {
                    <p class="text-muted">{"No item activity yet."}</p>
                } else {
                    { for stats.calendar.iter().map(render_calendar_year) }
                }
            </section>

            <div class="stats-grid">
                <section class="card stats-panel">
                    <h3>{"Activity by Hour"}</h3>
                    { render_bar_chart(&stats.hours_chart) }
                </section>
                <section class="card stats-panel">
                    <h3>{"Activity by Day of Week"}</h3>
                    { render_bar_chart(&stats.week_days_chart) }
                </section>
                <section class="card stats-panel">
                    <h3>{"Activity by Day of Month"}</h3>
                    { render_bar_chart(&stats.month_days_chart) }
                </section>
                <section class="card stats-panel">
                    <h3>{"Activity by Month"}</h3>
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

fn render_calendar_year(year: &CalendarYearDto) -> Html {
    let max_count = year.days.iter().map(|d| d.count).max().unwrap_or(1).max(1);
    html! {
        <div class="calendar-year">
            <h4>{ year.year }</h4>
            <div class="calendar-cells">
                { for year.days.iter().map(|day| {
                    let level = ((day.count * 4 + max_count - 1) / max_count).clamp(1, 4);
                    html! {
                        <div
                            class={format!("calendar-cell level-{level}")}
                            title={format!("{}: {} item(s)", day.date, day.count)}
                        >
                            <span class="calendar-date">{ &day.date }</span>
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

fn render_evolution_chart(points: &[ItemEvolutionPointDto]) -> Html {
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

    let first_date = points.first().map(|p| p.date.as_str()).unwrap_or("");
    let last_date = points.last().map(|p| p.date.as_str()).unwrap_or("");
    let last_total = points.last().map(|p| p.total).unwrap_or(0);

    html! {
        <div class="evolution-chart">
            <svg viewBox={format!("0 0 {width} {height}")} class="evolution-svg">
                <polyline
                    fill="none"
                    stroke="var(--primary, #2563eb)"
                    stroke-width="2.5"
                    points={polyline_points}
                />
                { for coords.iter().zip(points.iter()).map(|((x, y), p)| {
                    html! {
                        <circle cx={format!("{x:.1}")} cy={format!("{y:.1}")} r="3.5" fill="var(--primary, #2563eb)">
                            <title>{ format!("{}: {} items", p.date, p.total) }</title>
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
