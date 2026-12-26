use std::cell::Cell;
use std::rc::Rc;

use koillection_shared::{
    AlbumDto, CollectionDto, ItemDto, SearchResultsDto, SearchSection, TagDto, WishlistDto,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::use_preferences;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::display_dialog::ModeSwitch;
use crate::components::entry_grid::{view_collection_grid, view_item_grid, view_round_grid};
use crate::components::entry_table::EntryRow;
use crate::components::field::Checkbox;
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::nav_link::NavLink;
use crate::components::page_head::{PageHead, SectionHead};
use crate::components::paged_list::{title_with_count, use_paged_list, UsePagedList};
use crate::components::shared_layout::SharedLayout;
use crate::components::states::{Empty, LoadError, Outline, Skeleton};
use crate::formats::{use_formats, Formats};
use crate::logic::display_settings::ListOptions;
use crate::logic::format::format_count;
use crate::logic::paging::{Entry, Page};
use crate::pages::collection_detail::render_items_list;
use crate::pages::shared::view_shared_not_found;
use crate::router::{Route, SearchQuery};

#[function_component(SearchPage)]
pub fn search_page() -> Html {
    let query = use_location()
        .and_then(|location| location.query::<SearchQuery>().ok())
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
    let on_retry = {
        let term = term.clone();
        let search_in_data = search_in_data.clone();
        let search = search.clone();
        Callback::from(move |()| search.start(&term, *search_in_data))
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
                    <LoadError text={format!("The search failed: {err}")} {on_retry} />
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
    let formats = use_formats();
    let navigator = use_navigator().expect("Navigator must be available");
    // The field for the term is in the header, and leads to the address with the query
    let query = use_location()
        .and_then(|location| location.query::<SearchQuery>().ok())
        .unwrap_or_default();
    let term = query.term.trim().to_string();
    let search_in_data = query.search_in_data.unwrap_or(false);
    let search = use_search(Some(props.username.clone()));
    {
        let search = search.clone();
        use_effect_with((term.clone(), search_in_data), move |(term, in_data)| {
            if !term.is_empty() {
                search.start(term, Some(*in_data));
            }
        });
    }

    let on_toggle_data = {
        let username = props.username.clone();
        Callback::from(move |on: bool| {
            let route = Route::SharedSearch {
                username: username.clone(),
            };
            let query = SearchQuery {
                term: query.term.clone(),
                search_in_data: on.then_some(true),
            };
            let _ = navigator.replace_with_query(&route, &query);
        })
    };
    let title = if term.is_empty() {
        "Search".to_string()
    } else {
        format!("Results for \u{201c}{term}\u{201d}")
    };

    html! {
        <SharedLayout username={props.username.clone()} title={title.clone()}>
            <div data-testid="shared-search-page">
                if search.error() == Some("Not Found") {
                    { view_shared_not_found(&props.username) }
                } else {
                    <PageHead {title} />
                    if term.is_empty() {
                        <section>
                            <Empty
                                title="What are you looking for?"
                                text="Type it into the search field at the top."
                            />
                        </section>
                    } else {
                        <div class="search-line">
                            <Checkbox
                                label="Search in custom fields too"
                                checked={search_in_data}
                                onchange={on_toggle_data}
                                test_id="search-in-data-checkbox"
                            />
                        </div>
                        if let Some(err) = search.error() {
                            <LoadError
                                text={format!("The search failed: {err}")}
                                on_retry={{
                                    let search = search.clone();
                                    let term = term.clone();
                                    Callback::from(move |()| search.start(&term, Some(search_in_data)))
                                }}
                            />
                        }
                        { search.view_shared(&formats) }
                    }
                }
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
        let sections = self.view_sections(
            mode_switch,
            |items| {
                let route = |id| Route::ItemDetail { id };
                if mode == "list" {
                    render_items_list(items, options.clone(), route, None)
                } else {
                    view_item_grid(items, &options, names_in_grid, route, formats)
                }
            },
            |found| view_collection_grid(found, &options, formats),
        );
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

    /// The results on a page for visitors.
    fn view_shared(&self, formats: &Formats) -> Html {
        let term = match &*self.state {
            SearchState::Idle | SearchState::Failed(_) => return Html::default(),
            SearchState::Loading => {
                return html! { <Skeleton outline={Outline::Grid} label="Searching..." /> }
            }
            SearchState::Done(term) => term,
        };
        let options = ListOptions {
            show_item_quantities: true,
            ..ListOptions::default()
        };
        let sections = self.view_sections(
            Html::default(),
            |items| {
                let route = |id| self.route(SearchSection::Items, id);
                view_item_grid(items, &options, true, route, formats)
            },
            |collections| {
                let row = |collection: &CollectionDto| {
                    let id = collection.id.clone();
                    let route = self.route(SearchSection::Collections, id);
                    EntryRow {
                        counters: None,
                        ..EntryRow::collection(collection, route)
                    }
                };
                let rows: Vec<EntryRow> = collections.iter().map(row).collect();
                view_round_grid(&rows, false, "collections-grid", "collection-card", formats)
            },
        );
        html! {
            <div data-testid="search-results">
                if sections.is_empty() {
                    <section>
                        <Empty
                            title={format!("Nothing found for \u{201c}{term}\u{201d}")}
                            text="Only what the owner shares is searched."
                        />
                    </section>
                }
                { for sections.into_iter().map(|section| section.view) }
            </div>
        }
    }

    /// The page of an entry, for its owner or for visitors.
    fn route(&self, section: SearchSection, id: String) -> Route {
        let Some(username) = self.username.clone() else {
            return match section {
                SearchSection::Items => Route::ItemDetail { id },
                SearchSection::Collections => Route::CollectionDetail { id },
                SearchSection::Tags => Route::TagDetail { id },
                SearchSection::Albums => Route::AlbumDetail { id },
                SearchSection::Wishlists => Route::WishlistDetail { id },
            };
        };
        match section {
            SearchSection::Items => Route::SharedItemDetail { username, id },
            SearchSection::Collections => Route::SharedCollectionDetail { username, id },
            SearchSection::Tags => Route::SharedTagDetail { username, id },
            SearchSection::Albums => Route::SharedAlbumDetail { username, id },
            SearchSection::Wishlists => Route::SharedWishlistDetail { username, id },
        }
    }

    /// A section for each kind of entries that was found.
    fn view_sections(
        &self,
        item_controls: Html,
        view_items: impl FnOnce(&[ItemDto]) -> Html,
        view_collections: impl FnOnce(&[CollectionDto]) -> Html,
    ) -> Vec<ResultSection> {
        let sections = [
            view_section("Items", &self.items, item_controls, view_items),
            view_section(
                "Collections",
                &self.collections,
                Html::default(),
                view_collections,
            ),
            view_section("Tags", &self.tags, Html::default(), |tags| {
                view_rows(tags, |tag| {
                    let route = self.route(SearchSection::Tags, tag.id.clone());
                    (route, tag.label.as_str())
                })
            }),
            view_section("Wishlists", &self.wishlists, Html::default(), |wishlists| {
                view_rows(wishlists, |wishlist| {
                    let route = self.route(SearchSection::Wishlists, wishlist.id.clone());
                    (route, wishlist.name.as_str())
                })
            }),
            view_section("Albums", &self.albums, Html::default(), |albums| {
                view_rows(albums, |album| {
                    let route = self.route(SearchSection::Albums, album.id.clone());
                    (route, album.title.as_str())
                })
            }),
        ];
        sections.into_iter().flatten().collect()
    }
}

struct ResultSection {
    kind: &'static str,
    total: usize,
    view: Html,
}

/// `None` if nothing was found.
fn view_section<T: Entry>(
    kind: &'static str,
    list: &UsePagedList<T>,
    controls: Html,
    entries: impl FnOnce(&[T]) -> Html,
) -> Option<ResultSection> {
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
    Some(ResultSection {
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
