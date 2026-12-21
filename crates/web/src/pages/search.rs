use koillection_shared::SearchResultsDto;
use serde::Deserialize;
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::layout::{AppLayout, SharedLayout};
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
    let results = use_state(|| Option::<SearchResultsDto>::None);
    let loading = use_state(|| false);
    let error = use_state(|| Option::<String>::None);

    {
        let term = term.clone();
        let search_in_data = search_in_data.clone();
        let results = results.clone();
        let loading = loading.clone();
        let error = error.clone();
        let query_term = initial_query.term.clone();
        let query_in_data = initial_query.search_in_data;
        use_effect_with((query_term, query_in_data), move |(q_term, q_in_data)| {
            if !q_term.trim().is_empty() {
                term.set(q_term.clone());
                if let Some(flag) = q_in_data {
                    search_in_data.set(*flag);
                }
                loading.set(true);
                error.set(None);
                let q_term = q_term.clone();
                let q_in_data = *q_in_data;
                spawn_local(async move {
                    match api::fetch_quick_search(&q_term, q_in_data).await {
                        Ok(data) => {
                            results.set(Some(data));
                            loading.set(false);
                        }
                        Err(err) => {
                            error.set(Some(err));
                            loading.set(false);
                        }
                    }
                });
            }
            || ()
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
        let results = results.clone();
        let loading = loading.clone();
        let error = error.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let t = term.trim().to_string();
            let in_data = *search_in_data;
            loading.set(true);
            error.set(None);
            let results = results.clone();
            let loading = loading.clone();
            let error = error.clone();
            spawn_local(async move {
                match api::fetch_quick_search(&t, Some(in_data)).await {
                    Ok(data) => {
                        results.set(Some(data));
                        loading.set(false);
                    }
                    Err(err) => {
                        error.set(Some(err));
                        loading.set(false);
                    }
                }
            });
        })
    };

    html! {
        <AppLayout title="Search">
            <div class="search-page" data-testid="search-page">
                <div class="page-header">
                    <h2>{"Quick Search"}</h2>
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

                if let Some(ref err) = *error {
                    <div class="alert alert-error">{ err }</div>
                }

                if *loading {
                    <div class="loading-inline">{"Searching..."}</div>
                } else if let Some(ref res) = *results {
                    { render_search_results(res, None) }
                }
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
    let username = props.username.clone();
    let term = use_state(String::new);
    let search_in_data = use_state(|| false);
    let results = use_state(|| Option::<SearchResultsDto>::None);
    let loading = use_state(|| false);
    let error = use_state(|| Option::<String>::None);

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
        let username = username.clone();
        let term = term.clone();
        let search_in_data = search_in_data.clone();
        let results = results.clone();
        let loading = loading.clone();
        let error = error.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let uname = username.clone();
            let t = term.trim().to_string();
            let in_data = *search_in_data;
            loading.set(true);
            error.set(None);
            let results = results.clone();
            let loading = loading.clone();
            let error = error.clone();
            spawn_local(async move {
                match api::fetch_shared_quick_search(&uname, &t, Some(in_data)).await {
                    Ok(data) => {
                        results.set(Some(data));
                        loading.set(false);
                    }
                    Err(err) => {
                        error.set(Some(err));
                        loading.set(false);
                    }
                }
            });
        })
    };

    html! {
        <SharedLayout username={props.username.clone()} title="Search">
            <div class="search-page" data-testid="shared-search-page">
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

                if let Some(ref err) = *error {
                    <div class="alert alert-error" data-testid="shared-not-found">{ err }</div>
                }

                if *loading {
                    <div class="loading-inline">{"Searching..."}</div>
                } else if let Some(ref res) = *results {
                    { render_search_results(res, Some(&props.username)) }
                }
            </div>
        </SharedLayout>
    }
}

fn render_search_results(res: &SearchResultsDto, shared_username: Option<&str>) -> Html {
    let total = res.collections.len()
        + res.items.len()
        + res.tags.len()
        + res.albums.len()
        + res.wishlists.len();

    html! {
        <div class="search-results" data-testid="search-results">
            if total == 0 {
                <div class="empty-state">
                    { format!("No results found for \"{}\".", res.term) }
                </div>
            } else {
                if !res.items.is_empty() {
                    <section class="search-section">
                        <h3>{ format!("Items ({})", res.items.len()) }</h3>
                        <div class="card-grid">
                            { for res.items.iter().map(|item| {
                                let route = match shared_username {
                                    Some(u) => Route::SharedItemDetail { username: u.to_string(), id: item.id.clone() },
                                    None => Route::ItemDetail { id: item.id.clone() },
                                };
                                html! {
                                    <Link<Route> to={route} classes="entity-card">
                                        <div class="entity-card-title">{ &item.name }</div>
                                        <div class="entity-card-meta">{ format!("Qty: {}", item.quantity) }</div>
                                    </Link<Route>>
                                }
                            }) }
                        </div>
                    </section>
                }

                if !res.collections.is_empty() {
                    <section class="search-section">
                        <h3>{ format!("Collections ({})", res.collections.len()) }</h3>
                        <div class="card-grid">
                            { for res.collections.iter().map(|col| {
                                let route = match shared_username {
                                    Some(u) => Route::SharedCollectionDetail { username: u.to_string(), id: col.id.clone() },
                                    None => Route::CollectionDetail { id: col.id.clone() },
                                };
                                html! {
                                    <Link<Route> to={route} classes="entity-card">
                                        <div class="entity-card-title">{ &col.title }</div>
                                    </Link<Route>>
                                }
                            }) }
                        </div>
                    </section>
                }

                if !res.tags.is_empty() {
                    <section class="search-section">
                        <h3>{ format!("Tags ({})", res.tags.len()) }</h3>
                        <div class="card-grid">
                            { for res.tags.iter().map(|tag| {
                                let route = match shared_username {
                                    Some(u) => Route::SharedTagDetail { username: u.to_string(), id: tag.id.clone() },
                                    None => Route::TagDetail { id: tag.id.clone() },
                                };
                                html! {
                                    <Link<Route> to={route} classes="entity-card">
                                        <div class="entity-card-title">{ &tag.label }</div>
                                    </Link<Route>>
                                }
                            }) }
                        </div>
                    </section>
                }

                if !res.albums.is_empty() {
                    <section class="search-section">
                        <h3>{ format!("Albums ({})", res.albums.len()) }</h3>
                        <div class="card-grid">
                            { for res.albums.iter().map(|album| {
                                let route = match shared_username {
                                    Some(u) => Route::SharedAlbumDetail { username: u.to_string(), id: album.id.clone() },
                                    None => Route::AlbumDetail { id: album.id.clone() },
                                };
                                html! {
                                    <Link<Route> to={route} classes="entity-card">
                                        <div class="entity-card-title">{ &album.title }</div>
                                    </Link<Route>>
                                }
                            }) }
                        </div>
                    </section>
                }

                if !res.wishlists.is_empty() {
                    <section class="search-section">
                        <h3>{ format!("Wishlists ({})", res.wishlists.len()) }</h3>
                        <div class="card-grid">
                            { for res.wishlists.iter().map(|wl| {
                                let route = match shared_username {
                                    Some(u) => Route::SharedWishlistDetail { username: u.to_string(), id: wl.id.clone() },
                                    None => Route::WishlistDetail { id: wl.id.clone() },
                                };
                                html! {
                                    <Link<Route> to={route} classes="entity-card">
                                        <div class="entity-card-title">{ &wl.name }</div>
                                    </Link<Route>>
                                }
                            }) }
                        </div>
                    </section>
                }
            }
        </div>
    }
}
