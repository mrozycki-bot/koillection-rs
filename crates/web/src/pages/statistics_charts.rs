//! The charts of the statistics. Each one shows the value below the pointer as a text, so that a
//! finger can also read it.

use std::collections::{HashMap, HashSet};

use koillection_shared::{
    CalendarYearDto, ChartBucketDto, CollectionDto, CollectionTreeNodeDto, ItemEvolutionPointDto,
};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{Element, HtmlSelectElement};
use yew::prelude::*;

use crate::api;
use crate::components::icon::Icon;
use crate::components::nav_link::NavLink;
use crate::components::page_task::spawn_page_task;
use crate::components::states::{Message, MessageKind};
use crate::formats::{use_formats, Formats};
use crate::i18n::Counted;
use crate::logic::charts::{axis, day_number, heat, years, YearGrid, MONTHS};
use crate::logic::format::format_count;
use crate::router::Route;

/// Names below the line. More of them overlap on a phone.
const YEARS_SHOWN: usize = 6;

fn view_pointed(label: &str, items: &str) -> Html {
    html! {
        <p class="pointed" data-testid="chart-value">{ label }{": "}<b>{ items }</b></p>
    }
}

/// Selects what is below the pointer, by its `data-i`.
fn point_at(pointed: &UseStateHandle<Option<usize>>) -> Callback<PointerEvent> {
    let pointed = pointed.clone();
    Callback::from(move |e: PointerEvent| {
        let index = e
            .target_dyn_into::<Element>()
            .and_then(|target| target.closest("[data-i]").ok().flatten())
            .and_then(|target| target.get_attribute("data-i")?.parse().ok());
        if index.is_some() {
            pointed.set(index);
        }
    })
}

#[derive(Properties, PartialEq)]
pub struct EvolutionProps {
    pub points: Vec<ItemEvolutionPointDto>,
}

/// The number of items over time.
#[function_component(Evolution)]
pub fn evolution(props: &EvolutionProps) -> Html {
    let formats = use_formats();
    let pointed = use_state(|| None::<usize>);
    let points: Vec<_> = props
        .points
        .iter()
        .filter_map(|point| Some((day_number(&point.date)?, point)))
        .collect();
    let (Some((first_day, first)), Some((last_day, last))) = (points.first(), points.last()) else {
        return Html::default();
    };
    let (first_day, last_day) = (*first_day, *last_day);
    let max = points
        .iter()
        .map(|(_, p)| p.total)
        .max()
        .unwrap_or(0)
        .max(1);
    // In percent. A single day is in the middle.
    let x = |day: i64| {
        if first_day == last_day {
            50.0
        } else {
            (day - first_day) as f64 / (last_day - first_day) as f64 * 100.0
        }
    };
    let y = |total: i64| 100.0 - total.max(0) as f64 / max as f64 * 100.0;
    let line = points
        .iter()
        .map(|(day, point)| format!("{:.3} {:.3}", x(*day), y(point.total)))
        .collect::<Vec<_>>()
        .join("L");

    let onpointermove = {
        let pointed = pointed.clone();
        let days: Vec<_> = points.iter().map(|(day, _)| *day).collect();
        Callback::from(move |e: PointerEvent| {
            let Some(chart) = e
                .current_target()
                .and_then(|t| t.dyn_into::<Element>().ok())
            else {
                return;
            };
            let place = chart.get_bounding_client_rect();
            let share = (f64::from(e.client_x()) - place.left()) / place.width().max(1.0);
            let day = first_day as f64 + share * (last_day - first_day) as f64;
            let distance = |i: &usize| (days[*i] as f64 - day).abs();
            pointed.set((0..days.len()).min_by(|a, b| distance(a).total_cmp(&distance(b))));
        })
    };
    let (day, point) = pointed
        .and_then(|i| points.get(i))
        .copied()
        .unwrap_or((last_day, last));
    let description = format!(
        "Number of items from {} to {}, first {}, last {}",
        formats.day(&first.date),
        formats.day(&last.date),
        first.total,
        last.total,
    );
    let year_labels = years(first_day, last_day, YEARS_SHOWN);

    html! {
        <>
            { view_pointed(&formats.day(&point.date), &formats.count(Counted::Items, point.total)) }
            <div class="timeline-box">
            <div class="timeline" onpointerdown={onpointermove.clone()} {onpointermove}>
                <svg
                    viewBox="0 0 100 100"
                    preserveAspectRatio="none"
                    role="img"
                    aria-label={description}
                >
                    { for axis(max).into_iter().map(|total| html! {
                        <path d={format!("M0 {0:.3}H100", y(total))} />
                    }) }
                    <path
                        class="area"
                        d={format!("M{:.3} 100L{line}L{:.3} 100Z", x(first_day), x(last_day))}
                    />
                    <path class="total" d={format!("M{line}")} />
                </svg>
                <div aria-hidden="true">
                    { for axis(max).into_iter().map(|total| html! {
                        <span class="y" style={format!("top: {:.3}%", y(total))}>
                            { format_count(total as usize) }
                        </span>
                    }) }
                    if year_labels.len() < 2 {
                        <span class="x first" style="left: 0">{ formats.day(&first.date) }</span>
                        if first_day != last_day {
                            <span class="x last" style="left: 100%">{ formats.day(&last.date) }</span>
                        }
                    } else {
                        { for year_labels.into_iter().map(|(year, start)| html! {
                            <span class="x" style={format!("left: {:.3}%", x(start))}>{ year }</span>
                        }) }
                    }
                    if pointed.is_some() {
                        <i class="at" style={format!("left: {:.3}%", x(day))} />
                    }
                    <i
                        class="dot"
                        style={format!("left: {:.3}%; top: {:.3}%", x(day), y(point.total))}
                    />
                </div>
            </div>
            </div>
        </>
    }
}

/// The title of a collection and the items at all levels below it.
type Numbers = HashMap<String, (String, i64)>;

fn numbers_of(collections: Vec<CollectionDto>) -> impl Iterator<Item = (String, (String, i64))> {
    collections.into_iter().filter_map(|collection| {
        let items = collection.counters?.items;
        Some((collection.id, (collection.title, items)))
    })
}

#[derive(Properties, PartialEq)]
pub struct CollectionBarsProps {
    pub collections: Vec<CollectionTreeNodeDto>,
    /// The owner on a page for visitors.
    pub username: Option<AttrValue>,
}

/// Items by collection as bars, with the subcollections inside of them.
///
/// The hierarchy comes from the statistics. The numbers come from the lists of collections, for
/// visitors those of a level when it is opened.
#[function_component(CollectionBars)]
pub fn collection_bars(props: &CollectionBarsProps) -> Html {
    let numbers = use_state(|| None::<Result<Numbers, String>>);
    let open = use_state(HashSet::<String>::new);
    {
        let numbers = numbers.clone();
        use_effect_with(props.username.clone(), move |username| {
            let username = username.clone();
            spawn_page_task(async move {
                let collections = match username {
                    Some(username) => api::fetch_shared_collections(&username).await,
                    None => api::fetch_counted_collections().await,
                };
                numbers.set(Some(
                    collections.map(|collections| numbers_of(collections).collect()),
                ));
            })
        });
    }
    let more = use_mut_ref(Numbers::new);
    let redraw = use_force_update();
    let on_open = {
        let open = open.clone();
        let more = more.clone();
        let username = props.username.clone();
        Callback::from(move |id: String| {
            let mut now_open = (*open).clone();
            if !now_open.remove(&id) {
                now_open.insert(id.clone());
                if let Some(username) = username.clone() {
                    let more = more.clone();
                    let redraw = redraw.clone();
                    spawn_local(async move {
                        // Without them, the names are still there
                        if let Ok(shared) = api::fetch_shared_collection(&username, &id).await {
                            more.borrow_mut().extend(numbers_of(shared.children));
                            redraw.force_update();
                        }
                    });
                }
            }
            open.set(now_open);
        })
    };

    let mut known = more.borrow().clone();
    if let Some(Ok(ref numbers)) = *numbers {
        known.extend(numbers.clone());
    }
    let max = props
        .collections
        .iter()
        .filter_map(|node| Some(known.get(&node.id)?.1))
        .max()
        .unwrap_or(0)
        .max(1);
    let bars = Bars {
        numbers: known,
        max,
        open: &open,
        on_open,
        username: props.username.as_deref(),
    };
    html! {
        <>
            if let Some(Err(ref err)) = *numbers {
                <Message kind={MessageKind::Error}>
                    { format!("The numbers of the collections could not be loaded: {err}") }
                </Message>
            }
            <ul class="shares">{ bars.view(&props.collections, 0) }</ul>
        </>
    }
}

struct Bars<'a> {
    numbers: Numbers,
    max: i64,
    open: &'a HashSet<String>,
    on_open: Callback<String>,
    username: Option<&'a str>,
}

impl Bars<'_> {
    /// One level, the longest bar first.
    fn view(&self, nodes: &[CollectionTreeNodeDto], level: usize) -> Html {
        let items = |node: &CollectionTreeNodeDto| self.numbers.get(&node.id).map(|(_, n)| *n);
        let mut nodes: Vec<_> = nodes.iter().collect();
        nodes.sort_by_key(|node| std::cmp::Reverse(items(node)));
        nodes
            .into_iter()
            .map(|node| {
                let is_open = self.open.contains(&node.id);
                // The statistics shorten long titles
                let title = self
                    .numbers
                    .get(&node.id)
                    .map_or(&node.name, |(title, _)| title);
                let route = match self.username {
                    Some(username) => Route::SharedCollectionDetail {
                        username: username.to_string(),
                        id: node.id.clone(),
                    },
                    None => Route::CollectionDetail {
                        id: node.id.clone(),
                    },
                };
                let onclick = {
                    let id = node.id.clone();
                    self.on_open.reform(move |_: MouseEvent| id.clone())
                };
                html! {
                    <li key={node.id.clone()} data-testid="statistics-collection">
                        <div class="shares-row">
                            <NavLink to={route}>
                                <span title={title.clone()}>{ title }</span>
                                if let Some(items) = items(node) {
                                    // One item is still visible next to thousands
                                    <i style={format!(
                                        "width: max({}px, {:.2}%)",
                                        2 * items.min(1),
                                        items as f64 / self.max as f64 * 100.0,
                                    )} />
                                    <span class="n">{ format_count(items as usize) }</span>
                                }
                            </NavLink>
                            if !node.children.is_empty() {
                                <button
                                    type="button"
                                    aria-label={format!("Subcollections of {title}")}
                                    aria-expanded={if is_open { "true" } else { "false" }}
                                    {onclick}
                                >
                                    { Html::from(Icon::Right) }
                                </button>
                            }
                        </div>
                        if is_open {
                            <ul style={format!("--level: {}", level + 1)}>
                                { self.view(&node.children, level + 1) }
                            </ul>
                        }
                    </li>
                }
            })
            .collect()
    }
}

#[derive(Properties, PartialEq)]
pub struct CalendarProps {
    /// Newest first.
    pub years: Vec<CalendarYearDto>,
    pub first_weekday: usize,
}

/// The days of a year on which items were added.
#[function_component(Calendar)]
pub fn calendar(props: &CalendarProps) -> Html {
    let formats = use_formats();
    let chosen = use_state(|| 0usize);
    let pointed = use_state(|| None::<usize>);
    let Some(year) = props.years.get(*chosen) else {
        return Html::default();
    };
    let counts: HashMap<_, _> = year
        .days
        .iter()
        .map(|d| (d.date.as_str(), d.count))
        .collect();
    let max = counts.values().copied().max().unwrap_or(0);
    let grid = YearGrid::new(year.year, props.first_weekday);
    let count_of = |date: &str| counts.get(date).copied().unwrap_or(0);
    let columns = format!(
        "grid-template-columns: repeat({}, minmax(0, 1fr))",
        grid.weeks
    );
    let onchange = {
        let chosen = chosen.clone();
        let pointed = pointed.clone();
        Callback::from(move |e: Event| {
            let select: HtmlSelectElement = e.target_unchecked_into();
            chosen.set(usize::try_from(select.selected_index()).unwrap_or(0));
            pointed.set(None);
        })
    };
    let total = year.days.iter().map(|day| day.count).sum();

    html! {
        <>
            <div class="heat-box">
                <div>
                    <div class="heat-months" style={columns.clone()} aria-hidden="true">
                        { for MONTHS.iter().zip(grid.months).map(|(month, column)| html! {
                            <span style={format!("grid-column: {}", column + 1)}>
                                { &month[..3] }
                            </span>
                        }) }
                    </div>
                    <div
                        class="heat"
                        style={columns}
                        role="img"
                        aria-label={format!(
                            "Items added on each day of {}, {} in all",
                            year.year,
                            formats.count(Counted::Items, total),
                        )}
                        onpointerover={point_at(&pointed)}
                    >
                        { for grid.days.iter().enumerate().map(|(i, date)| {
                            let count = count_of(date);
                            let row = (i == 0).then(|| format!("grid-row: {}", grid.skipped + 1));
                            html! {
                                <i
                                    class={format!("h{}", heat(count, max))}
                                    style={row}
                                    title={view_day(&formats, date, count)}
                                    data-i={i.to_string()}
                                />
                            }
                        }) }
                    </div>
                </div>
            </div>
            <div class="heat-legend">
                <small>{"Fewer"}</small>
                <span class="heat" aria-hidden="true">
                    { for (0..4).map(|step| html! { <i class={format!("h{step}")} /> }) }
                </span>
                <small>{"More"}</small>
                if let Some(date) = pointed.and_then(|i| grid.days.get(i)) {
                    { view_pointed(
                        &formats.day(date),
                        &formats.count(Counted::Items, count_of(date)),
                    ) }
                } else {
                    { view_pointed(&year.year.to_string(), &formats.count(Counted::Items, total)) }
                }
                <select aria-label="Year" {onchange} data-testid="statistics-year">
                    { for props.years.iter().enumerate().map(|(i, year)| html! {
                        <option selected={i == *chosen}>{ year.year }</option>
                    }) }
                </select>
            </div>
        </>
    }
}

fn view_day(formats: &Formats, date: &str, count: i64) -> String {
    format!(
        "{}: {}",
        formats.day(date),
        formats.count(Counted::Items, count)
    )
}

#[derive(Properties, PartialEq)]
pub struct BarChartProps {
    pub title: &'static str,
    /// Full names with their numbers.
    pub bars: Vec<(String, i64)>,
    /// What is written below: one text for each bar, or a few that are spread evenly.
    pub scale: Vec<String>,
    pub test_id: &'static str,
}

#[function_component(BarChart)]
pub fn bar_chart(props: &BarChartProps) -> Html {
    let formats = use_formats();
    let pointed = use_state(|| None::<usize>);
    let max = props
        .bars
        .iter()
        .map(|(_, count)| *count)
        .max()
        .unwrap_or(0)
        .max(1);
    let items = |count: i64| formats.count(Counted::Items, count);
    let numbers: Vec<_> = props
        .bars
        .iter()
        .map(|(name, count)| format!("{name} {count}"))
        .collect();
    html! {
        <div data-testid={props.test_id}>
            <div class="bars-head">
                <h3>{ props.title }</h3>
                if let Some((name, count)) = pointed.and_then(|i| props.bars.get(i)) {
                    { view_pointed(name, &items(*count)) }
                }
            </div>
            <div
                class="bars"
                role="img"
                aria-label={format!("{}: {}", props.title, numbers.join(", "))}
                onpointerover={point_at(&pointed)}
            >
                { for props.bars.iter().enumerate().map(|(i, (name, count))| html! {
                    <span
                        class={(*pointed == Some(i)).then_some("on")}
                        title={format!("{name}: {}", items(*count))}
                        data-i={i.to_string()}
                    >
                        <i style={format!("height: {:.1}%", *count as f64 / max as f64 * 100.0)} />
                    </span>
                }) }
            </div>
            <div
                class={classes!("scale", (props.scale.len() == props.bars.len()).then_some("each"))}
                aria-hidden="true"
            >
                { for props.scale.iter().map(|text| html! { <span>{ text }</span> }) }
            </div>
        </div>
    }
}

/// The hours or the days of a month with full names. Only a few of them are written below.
pub fn named(buckets: &[ChartBucketDto], name: impl Fn(&str) -> String) -> Vec<(String, i64)> {
    buckets
        .iter()
        .map(|bucket| (name(&bucket.abscissa), bucket.count))
        .collect()
}

#[derive(Properties, PartialEq)]
pub struct NumberTablesProps {
    pub years: Vec<CalendarYearDto>,
    pub evolution: Vec<ItemEvolutionPointDto>,
    /// The bar charts with their titles.
    pub charts: Vec<(&'static str, Vec<(String, i64)>)>,
}

/// All charts as tables. They are made when somebody opens them, because years have many days.
#[function_component(NumberTables)]
pub fn number_tables(props: &NumberTablesProps) -> Html {
    let formats = use_formats();
    let is_open = use_state(|| false);
    let ontoggle = {
        let is_open = is_open.clone();
        Callback::from(move |e: Event| {
            let details: Element = e.target_unchecked_into();
            is_open.set(details.has_attribute("open"));
        })
    };
    html! {
        <details class="numbers" {ontoggle} data-testid="statistics-numbers">
            <summary>{"Show the numbers as a table"}</summary>
            if *is_open {
                { view_table(&["Day", "Items added", "Items in all"], days(props, &formats)) }
                { for props.charts.iter().map(|(title, bars)| {
                    let rows = bars
                        .iter()
                        .map(|(name, count)| vec![name.clone(), format_count(*count as usize)]);
                    view_table(&[*title, "Items added"], rows.collect())
                }) }
            }
        </details>
    }
}

/// Every day with a number, newest first.
fn days(props: &NumberTablesProps, formats: &Formats) -> Vec<Vec<String>> {
    let mut days: HashMap<&str, (Option<i64>, Option<i64>)> = HashMap::new();
    for day in props.years.iter().flat_map(|year| &year.days) {
        days.entry(&day.date).or_default().0 = Some(day.count);
    }
    for point in &props.evolution {
        days.entry(&point.date).or_default().1 = Some(point.total);
    }
    let mut days: Vec<_> = days.into_iter().collect();
    days.sort_by(|(a, _), (b, _)| b.cmp(a));
    let shown = |count: Option<i64>| {
        count.map_or(String::new(), |count| format_count(count.max(0) as usize))
    };
    days.into_iter()
        .map(|(day, (added, total))| vec![formats.day(day), shown(added), shown(total)])
        .collect()
}

fn view_table(columns: &[&'static str], rows: Vec<Vec<String>>) -> Html {
    html! {
        // It scrolls with the keyboard only if it can have the focus
        <div tabindex="0" role="region" aria-label={columns[0]}>
            <table>
                <thead>
                    <tr>
                        { for columns.iter().map(|column| html! { <th scope="col">{ *column }</th> }) }
                    </tr>
                </thead>
                <tbody>
                    { for rows.into_iter().map(|cells| html! {
                        <tr>
                            { for cells.into_iter().map(|cell| html! { <td>{ cell }</td> }) }
                        </tr>
                    }) }
                </tbody>
            </table>
        </div>
    }
}
