use std::cell::Cell;
use std::rc::Rc;

use koillection_shared::{
    AlbumDto, CollectionDto, ItemDto, SearchResultsDto, SearchSection, TagDto, WishlistDto,
};
use serde::Deserialize;
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::use_preferences;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::display_dialog::ModeSwitch;
use crate::components::entry_grid::{view_collection_grid, view_item_grid};
use crate::components::field::Checkbox;
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::nav_link::NavLink;
use crate::components::page_head::{PageHead, SectionHead};
use crate::components::paged_list::{title_with_count, use_paged_list, UsePagedList};
use crate::components::shared_layout::SharedLayout;
use crate::components::states::{Empty, Message, MessageKind, Outline, Skeleton};
use crate::formats::{use_formats, Formats};
use crate::logic::display_settings::ListOptions;
use crate::logic::format::format_count;
use crate::logic::paging::{Entry, Page};
use crate::pages::collection_detail::render_items_list;
use crate::router::Route;

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
struct SearchUrlQuery {
    #[serde(default)]
    term: String,
    #[serde(default, rename = "searchInData")]
    search_in_data: Option<bool>,
}

#[function_component(SearchPage)]
pub fn search_page() -> Html {
    let query = use_location()
        .and_then(|location| location.query::<SearchUrlQuery>().ok())
        .unwrap_or_default();
    let preferences = use_preferences();
    let formats = use_formats();

    let term = use_state(|| query.term.clone());
    // The settings of the user decide until something else is chosen. They can arrive later.
    let search_in_data = use_state(|| query.search_in_data);
    let chosen_mode = use_state(|| None::<&'static str>);
    let mode = chosen_mode.map_or(preferences.search_results_display_mode, ToString::to_string);
    // Only entries of this kind, or all
    let shown_kind = use_state(|| None::<&'static str>);
    let search = use_search(None);

    {
        let term = term.clone();
        let search_in_data = search_in_data.clone();
        let search = search.clone();
        let shown_kind = shown_kind.clone();
        use_effect_with(query, move |query| {
            if !query.term.trim().is_empty() {
                term.set(query.term.clone());
                search_in_data.set(query.search_in_data);
                shown_kind.set(None);
                search.start(&query.term, query.search_in_data);
            }
        });
    }

    let on_submit = {
        let term = term.clone();
        let search_in_data = search_in_data.clone();
        let search = search.clone();
        let shown_kind = shown_kind.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            shown_kind.set(None);
            search.start(&term, *search_in_data);
        })
    };

    html! {
        <AppLayout title="Search">
            <div data-testid="search-page">
                <PageHead title="Search" />
                <form class="search-line" onsubmit={on_submit}>
                    <label class="find">
                        { Icon::Search }
                        <span class="sr">{"Search"}</span>
                        <input
                            type="search"
                            data-testid="search-term-input"
                            placeholder="Items, collections, tags, albums, wishlists"
                            value={(*term).clone()}
                            oninput={Callback::from(move |e: InputEvent| {
                                term.set(e.target_unchecked_into::<HtmlInputElement>().value());
                            })}
                        />
                    </label>
                    <Button kind={ButtonKind::Main} submit=true test_id="search-submit">
                        {"Search"}
                    </Button>
                    <Checkbox
                        label="Search in custom fields too"
                        checked={search_in_data.unwrap_or(preferences.search_in_data_by_default)}
                        onchange={Callback::from(move |on| search_in_data.set(Some(on)))}
                        test_id="search-in-data-checkbox"
                    />
                </form>

                if let Some(err) = search.error() {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }
                { search.view_own(&shown_kind, &mode, &chosen_mode, preferences.names_in_grid, &formats) }
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
pub struct SharedSearchProps {
    pub username: String,
}

#[function_component(SharedSearchPage)]
pub fn shared_search_page(props: &SharedSearchProps) -> Html {
    let term = use_state(String::new);
    let search_in_data = use_state(|| false);
    let search = use_search(Some(props.username.clone()));

    let on_term_input = {
        let term = term.clone();
        Callback::from(move |e: InputEvent| {
            term.set(e.target_unchecked_into::<HtmlInputElement>().value());
        })
    };

    let on_toggle_data = {
        let search_in_data = search_in_data.clone();
        Callback::from(move |e: Event| {
            search_in_data.set(e.target_unchecked_into::<HtmlInputElement>().checked());
        })
    };

    let on_submit = {
        let term = term.clone();
        let search_in_data = search_in_data.clone();
        let search = search.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            search.start(&term, Some(*search_in_data));
        })
    };

    html! {
        <SharedLayout username={props.username.clone()} title="Search">
            <div class="search-page" data-testid="shared-search-page">
                <div class="page-header">
                    <h1>{"Search"}</h1>
                </div>
                <form class="card search-form" onsubmit={on_submit}>
                    <div class="search-form-row">
                        <input
                            type="text"
                            class="form-input"
                            data-testid="search-term-input"
                            placeholder="Search..."
                            value={(*term).clone()}
                            oninput={on_term_input}
                        />
                        <button type="submit" class="btn btn-primary" data-testid="search-submit">
                            {"Search"}
                        </button>
                    </div>
                    <label class="checkbox-label">
                        <input
                            type="checkbox"
                            checked={*search_in_data}
                            onchange={on_toggle_data}
                        />
                        {" Also search inside custom metadata values"}
                    </label>
                </form>

                if let Some(err) = search.error() {
                    <Message kind={MessageKind::Error} test_id="shared-not-found">{ err }</Message>
                }

                { search.view() }
            </div>
        </SharedLayout>
    }
}

/// The quick search of a page, for the user's own entries or for the shared ones of `username`.
#[derive(Clone)]
struct UseSearch {
    username: Option<String>,
    /// Number of the latest search, because an earlier one may be answered later
    run: Rc<Cell<u32>>,
    state: UseStateHandle<SearchState>,
    items: UsePagedList<ItemDto>,
    collections: UsePagedList<CollectionDto>,
    tags: UsePagedList<TagDto>,
    albums: UsePagedList<AlbumDto>,
    wishlists: UsePagedList<WishlistDto>,
}

enum SearchState {
    Idle,
    Loading,
    Failed(String),
    /// The term that was found, or not
    Done(String),
}

#[hook]
fn use_search(username: Option<String>) -> UseSearch {
    UseSearch {
        username,
        run: use_memo((), |()| Cell::new(0)),
        state: use_state(|| SearchState::Idle),
        items: use_paged_list(),
        collections: use_paged_list(),
        tags: use_paged_list(),
        albums: use_paged_list(),
        wishlists: use_paged_list(),
    }
}

impl UseSearch {
    fn start(&self, term: &str, search_in_data: Option<bool>) {
        let this = self.clone();
        let term = term.trim().to_string();
        let run = self.run.get().wrapping_add(1);
        self.run.set(run);
        self.state.set(SearchState::Loading);
        spawn_local(async move {
            let username = this.username.as_deref();
            let result = api::fetch_quick_search(username, &term, search_in_data, None).await;
            if this.run.get() != run {
                return;
            }
            match result {
                Ok(results) => {
                    this.show(&term, search_in_data, results);
                    this.state.set(SearchState::Done(term));
                }
                Err(err) => this.state.set(SearchState::Failed(err)),
            }
        });
    }

    fn show(&self, term: &str, search_in_data: Option<bool>, results: SearchResultsDto) {
        macro_rules! start_section {
            ($field:ident, $section:expr) => {{
                let username = self.username.clone();
                let term = term.to_string();
                let first = Page {
                    entries: results.$field,
                    total: usize::try_from(results.totals.$field).unwrap_or(usize::MAX),
                };
                self.$field.start_with(first, move |page| {
                    let username = username.clone();
                    let term = term.clone();
                    async move {
                        let section = Some(($section, page));
                        let results = api::fetch_quick_search(
                            username.as_deref(),
                            &term,
                            search_in_data,
                            section,
                        )
                        .await?;
                        Ok(Page {
                            entries: results.$field,
                            total: usize::try_from(results.totals.$field).unwrap_or(usize::MAX),
                        })
                    }
                });
            }};
        }
        start_section!(items, SearchSection::Items);
        start_section!(collections, SearchSection::Collections);
        start_section!(tags, SearchSection::Tags);
        start_section!(albums, SearchSection::Albums);
        start_section!(wishlists, SearchSection::Wishlists);
    }

    fn error(&self) -> Option<&str> {
        match &*self.state {
            SearchState::Failed(err) => Some(err),
            _ => None,
        }
    }

    /// The results on the user's own page: `shown` limits them to one kind.
    fn view_own(
        &self,
        shown: &UseStateHandle<Option<&'static str>>,
        mode: &str,
        chosen_mode: &UseStateHandle<Option<&'static str>>,
        names_in_grid: bool,
        formats: &Formats,
    ) -> Html {
        let term = match &*self.state {
            SearchState::Idle | SearchState::Failed(_) => return Html::default(),
            SearchState::Loading => {
                return html! { <Skeleton outline={Outline::Grid} label="Searching..." /> }
            }
            SearchState::Done(term) => term,
        };
        let options = ListOptions {
            show_visibility: true,
            show_number_of_items: true,
            show_item_quantities: true,
            ..ListOptions::default()
        };
        let mode_switch = html! {
            <ModeSwitch
                label="Show items as"
                mode={mode.to_string()}
                onchange={{
                    let chosen_mode = chosen_mode.clone();
                    Callback::from(move |mode: &'static str| chosen_mode.set(Some(mode)))
                }}
            />
        };
        let sections = [
            view_own_section("Items", &self.items, mode_switch, |items| {
                if mode == "list" {
                    render_items_list(items, options.clone(), |id| Route::ItemDetail { id }, None)
                } else {
                    view_item_grid(items, &options, names_in_grid, formats)
                }
            }),
            view_own_section("Collections", &self.collections, Html::default(), |found| {
                view_collection_grid(found, &options, formats)
            }),
            view_own_section("Tags", &self.tags, Html::default(), |tags| {
                view_rows(tags, |tag| {
                    let id = tag.id.clone();
                    (Route::TagDetail { id }, tag.label.as_str())
                })
            }),
            view_own_section("Wishlists", &self.wishlists, Html::default(), |wishlists| {
                view_rows(wishlists, |wishlist| {
                    let id = wishlist.id.clone();
                    (Route::WishlistDetail { id }, wishlist.name.as_str())
                })
            }),
            view_own_section("Albums", &self.albums, Html::default(), |albums| {
                view_rows(albums, |album| {
                    let id = album.id.clone();
                    (Route::AlbumDetail { id }, album.title.as_str())
                })
            }),
        ];
        let sections: Vec<OwnSection> = sections.into_iter().flatten().collect();
        let view_kind = |kind: Option<&'static str>, text: String| {
            let onclick = {
                let shown = shown.clone();
                Callback::from(move |_: MouseEvent| shown.set(kind))
            };
            html! {
                <button
                    type="button"
                    class="chip"
                    aria-pressed={if **shown == kind { "true" } else { "false" }}
                    {onclick}
                >
                    { text }
                </button>
            }
        };
        html! {
            <div data-testid="search-results">
                if sections.is_empty() {
                    <Empty
                        title={format!("Nothing found for \u{201c}{term}\u{201d}")}
                        text="Check the spelling, or search in custom fields too."
                    >
                        <LinkButton to={Route::AdvancedSearch}>{"Advanced search"}</LinkButton>
                    </Empty>
                } else {
                    <div class="chips kinds" role="group" aria-label="Show">
                        { view_kind(None, "Everything".to_string()) }
                        { for sections.iter().map(|section| {
                            let count = format_count(section.total);
                            view_kind(Some(section.kind), format!("{} {count}", section.kind))
                        }) }
                    </div>
                    { for sections.iter()
                        .filter(|section| shown.is_none_or(|kind| kind == section.kind))
                        .map(|section| section.view.clone()) }
                    <p class="origin">
                        <NavLink to={Route::AdvancedSearch} class="a">
                            {"Search with exact conditions"}
                        </NavLink>
                    </p>
                }
            </div>
        }
    }

    /// The results on a shared page.
    fn view(&self) -> Html {
        let term = match &*self.state {
            SearchState::Idle | SearchState::Failed(_) => return Html::default(),
            SearchState::Loading => {
                return html! { <div class="loading-inline">{"Searching..."}</div> }
            }
            SearchState::Done(term) => term,
        };
        let shared = || self.username.clone();
        let sections = [
            view_section("Items", &self.items, |item| {
                let id = item.id.clone();
                let route = match shared() {
                    Some(username) => Route::SharedItemDetail { username, id },
                    None => Route::ItemDetail { id },
                };
                (route, &item.name, Some(format!("Qty: {}", item.quantity)))
            }),
            view_section("Collections", &self.collections, |collection| {
                let id = collection.id.clone();
                let route = match shared() {
                    Some(username) => Route::SharedCollectionDetail { username, id },
                    None => Route::CollectionDetail { id },
                };
                (route, &collection.title, None)
            }),
            view_section("Tags", &self.tags, |tag| {
                let id = tag.id.clone();
                let route = match shared() {
                    Some(username) => Route::SharedTagDetail { username, id },
                    None => Route::TagDetail { id },
                };
                (route, &tag.label, None)
            }),
            view_section("Albums", &self.albums, |album| {
                let id = album.id.clone();
                let route = match shared() {
                    Some(username) => Route::SharedAlbumDetail { username, id },
                    None => Route::AlbumDetail { id },
                };
                (route, &album.title, None)
            }),
            view_section("Wishlists", &self.wishlists, |wishlist| {
                let id = wishlist.id.clone();
                let route = match shared() {
                    Some(username) => Route::SharedWishlistDetail { username, id },
                    None => Route::WishlistDetail { id },
                };
                (route, &wishlist.name, None)
            }),
        ];
        html! {
            <div class="search-results" data-testid="search-results">
                if sections.iter().all(Option::is_none) {
                    <Empty title={format!("No results found for \"{term}\".")} />
                }
                { for sections.into_iter().flatten() }
            </div>
        }
    }
}

struct OwnSection {
    kind: &'static str,
    total: usize,
    view: Html,
}

/// `None` if nothing was found.
fn view_own_section<T: Entry>(
    kind: &'static str,
    list: &UsePagedList<T>,
    controls: Html,
    entries: impl FnOnce(&[T]) -> Html,
) -> Option<OwnSection> {
    if list.list().is_known_empty() {
        return None;
    }
    let total = list.list().total();
    let name = kind.to_lowercase();
    let view = html! {
        <section key={kind} data-testid={format!("search-{name}")}>
            <SectionHead title={title_with_count(kind, total)}>{ controls }</SectionHead>
            { list.view(&name, Html::default(), entries) }
        </section>
    };
    Some(OwnSection {
        kind,
        total: total.unwrap_or_default(),
        view,
    })
}

fn view_rows<T: Entry>(entries: &[T], row: impl Fn(&T) -> (Route, &str)) -> Html {
    html! {
        <div class="rows">
            { for entries.iter().map(|entry| {
                let (to, name) = row(entry);
                html! {
                    <NavLink key={entry.id().to_string()} {to}>
                        <span class="name">{ name }</span>{ Icon::Right }
                    </NavLink>
                }
            }) }
        </div>
    }
}

/// `None` if nothing was found. `card` returns the target, the title and a detail of an entry.
fn view_section<T: Entry>(
    title: &str,
    list: &UsePagedList<T>,
    card: impl Fn(&T) -> (Route, &str, Option<String>),
) -> Option<Html> {
    if list.list().is_known_empty() {
        return None;
    }
    let total = list.list().total();
    let name = title.to_lowercase();
    Some(html! {
        <section class="search-section" data-testid={format!("search-{name}")}>
            <h2>{ title_with_count(title, total) }</h2>
            { list.view(&name, Html::default(), |entries| html! {
                <div class="card-grid">
                    { for entries.iter().map(|entry| {
                        let (route, title, detail) = card(entry);
                        html! {
                            <Link<Route> key={entry.id().to_string()} to={route} classes="entity-card">
                                <div class="entity-card-title">{ title }</div>
                                if let Some(detail) = detail {
                                    <div class="entity-card-meta">{ detail }</div>
                                }
                            </Link<Route>>
                        }
                    }) }
                </div>
            }) }
        </section>
    })
}
