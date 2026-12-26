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
use crate::components::layout::AppLayout;
use crate::components::paged_list::{title_with_count, use_paged_list, UsePagedList};
use crate::components::shared_layout::SharedLayout;
use crate::components::states::{Empty, Message, MessageKind};
use crate::logic::paging::{Entry, Page};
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
    let location = use_location();
    let initial_query = location
        .as_ref()
        .and_then(|loc| loc.query::<SearchUrlQuery>().ok())
        .unwrap_or_default();

    let term = use_state(|| initial_query.term.clone());
    let search_in_data = use_state(|| initial_query.search_in_data.unwrap_or(false));
    let search = use_search(None);

    {
        let term = term.clone();
        let search_in_data = search_in_data.clone();
        let search = search.clone();
        let query_term = initial_query.term.clone();
        let query_in_data = initial_query.search_in_data;
        use_effect_with((query_term, query_in_data), move |(q_term, q_in_data)| {
            if !q_term.trim().is_empty() {
                term.set(q_term.clone());
                if let Some(flag) = q_in_data {
                    search_in_data.set(*flag);
                }
                search.start(q_term, *q_in_data);
            }
        });
    }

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
        <AppLayout title="Search">
            <div class="search-page" data-testid="search-page">
                <div class="page-header">
                    <h1>{"Quick Search"}</h1>
                    <Link<Route> to={Route::AdvancedSearch} classes="btn btn-secondary btn-sm">
                        {"Advanced Item Search"}
                    </Link<Route>>
                </div>

                <form class="card search-form" onsubmit={on_submit}>
                    <div class="search-form-row">
                        <input
                            type="text"
                            class="form-input"
                            data-testid="search-term-input"
                            placeholder="Search collections, items, tags, albums, wishlists..."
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
                            data-testid="search-in-data-checkbox"
                            checked={*search_in_data}
                            onchange={on_toggle_data}
                        />
                        {" Also search inside custom metadata values"}
                    </label>
                </form>

                if let Some(err) = search.error() {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }

                { search.view() }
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
