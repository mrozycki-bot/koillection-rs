use koillection_shared::{AutocompleteEntryDto, AutocompleteResultDto};
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use super::icon::Icon;
use crate::api;
use crate::router::Route;

/// The search field of the menu, which suggests entries while the user types.
#[function_component(QuickSearch)]
pub fn quick_search() -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let term = use_state(String::new);
    let found = use_state(|| None::<AutocompleteResultDto>);

    let on_input = {
        let term = term.clone();
        let found = found.clone();
        Callback::from(move |e: InputEvent| {
            let value = e.target_unchecked_into::<HtmlInputElement>().value();
            let trimmed = value.trim().to_string();
            term.set(value);
            if trimmed.len() < 2 {
                found.set(None);
                return;
            }
            let found = found.clone();
            spawn_local(async move {
                found.set(api::fetch_search_autocomplete(&trimmed).await.ok());
            });
        })
    };

    let on_submit = {
        let term = term.clone();
        let found = found.clone();
        let navigator = navigator.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let term = term.trim();
            found.set(None);
            if term.is_empty() {
                navigator.push(&Route::Search);
            } else {
                #[derive(serde::Serialize)]
                struct SearchQuery<'a> {
                    term: &'a str,
                }
                let _ = navigator.push_with_query(&Route::Search, &SearchQuery { term });
            }
        })
    };

    let on_key = {
        let found = found.clone();
        Callback::from(move |e: KeyboardEvent| {
            if e.key() == "Escape" && found.is_some() {
                // Otherwise the browser also empties the field
                e.prevent_default();
                found.set(None);
            }
        })
    };

    let view_suggestion = |entry: &AutocompleteEntryDto| {
        let route = suggestion_route(&entry.kind, entry.id.clone());
        let term = term.clone();
        let found = found.clone();
        let navigator = navigator.clone();
        let onclick = Callback::from(move |_: MouseEvent| {
            term.set(String::new());
            found.set(None);
            navigator.push(&route);
        });
        html! {
            <button type="button" class="autocomplete-item" {onclick}>
                <span class="autocomplete-label">{ &entry.label }</span>
                <span class="badge">{ &entry.kind }</span>
            </button>
        }
    };

    html! {
        <div class="topbar-search" onkeydown={on_key}>
            <form
                role="search"
                class="topbar-search-form"
                data-testid="topbar-search-form"
                onsubmit={on_submit}
            >
                <button type="submit" data-testid="topbar-search-submit">
                    { Icon::Search }
                    <span class="sr">{"Search"}</span>
                </button>
                <input
                    type="search"
                    class="topbar-search-input"
                    data-testid="topbar-search-input"
                    placeholder="Search"
                    aria-label="Search all entries"
                    autocomplete="off"
                    value={(*term).clone()}
                    oninput={on_input}
                />
            </form>
            if let Some(found) = (*found).as_ref().filter(|found| !found.results.is_empty()) {
                <div class="autocomplete-dropdown" data-testid="topbar-autocomplete-dropdown">
                    { for found.results.iter().map(view_suggestion) }
                    <div class="autocomplete-footer">
                        { format!("{} total matches", found.total_results_counter) }
                    </div>
                </div>
            }
        </div>
    }
}

fn suggestion_route(kind: &str, id: String) -> Route {
    match kind {
        "collection" => Route::CollectionDetail { id },
        "item" => Route::ItemDetail { id },
        "tag" => Route::TagDetail { id },
        "album" => Route::AlbumDetail { id },
        "wishlist" => Route::WishlistDetail { id },
        _ => Route::Search,
    }
}
