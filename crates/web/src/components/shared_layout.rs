use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use super::bare_page::Logo;
use super::features::use_shared_features;
use super::icon::Icon;
use super::layout::view_skip_link;
use super::nav_link::{use_current_in_view, NavLink};
use super::page_change::use_page_change;
use crate::auth::AuthContext;
use crate::branding::use_document_title;
use crate::navigation::Crumb;
use crate::router::{Route, SearchQuery};

#[derive(Properties, PartialEq)]
pub struct SharedLayoutProps {
    pub username: AttrValue,
    pub title: AttrValue,
    /// The pages above an entry
    #[prop_or_default]
    pub crumbs: Option<Vec<Crumb>>,
    pub children: Children,
}

/// The pages of a user that visitors can open.
#[derive(Clone, Copy, PartialEq)]
enum SharedSection {
    Collections,
    Tags,
    Wishlists,
    Albums,
    Signatures,
    Statistics,
}

impl SharedSection {
    fn of(route: &Route) -> Option<Self> {
        Some(match route {
            Route::SharedProfile { .. }
            | Route::SharedCollections { .. }
            | Route::SharedCollectionDetail { .. }
            | Route::SharedCollectionItems { .. }
            | Route::SharedItemDetail { .. } => Self::Collections,
            Route::SharedTags { .. }
            | Route::SharedTagDetail { .. }
            | Route::SharedTagItemDetail { .. } => Self::Tags,
            Route::SharedWishlists { .. } | Route::SharedWishlistDetail { .. } => Self::Wishlists,
            Route::SharedAlbums { .. } | Route::SharedAlbumDetail { .. } => Self::Albums,
            Route::SharedSignatures { .. } => Self::Signatures,
            Route::SharedStatistics { .. } => Self::Statistics,
            _ => return None,
        })
    }
}

/// The frame of the public pages of a user.
#[function_component(SharedLayout)]
pub fn shared_layout(props: &SharedLayoutProps) -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let username = props.username.to_string();
    let features = use_shared_features(&username);
    let current = use_route::<Route>().and_then(|route| SharedSection::of(&route));
    let main_ref = use_node_ref();
    use_document_title(&props.title);
    use_page_change(&main_ref);

    let nav_ref = use_node_ref();
    use_current_in_view(&nav_ref, (current, features));

    let home = Route::SharedCollections {
        username: username.clone(),
    };
    let view_link = |section, to, label: &'static str, test_id: &'static str| {
        html! { <NavLink {to} current={current == Some(section)} {test_id}>{ label }</NavLink> }
    };

    html! {
        <div class="shared-shell" data-testid="shared-shell">
            { view_skip_link() }
            <header class="visitor-bar">
                <div>
                    <NavLink to={home.clone()} class="visitor-brand">
                        <Logo />
                        <span>{ format!("Collections of {}", props.username) }</span>
                    </NavLink>
                    <nav aria-label="Main" ref={nav_ref}>
                        { view_link(SharedSection::Collections, home, "Collections", "shared-nav-collections") }
                        if features.tags {
                            { view_link(SharedSection::Tags, Route::SharedTags { username: username.clone() }, "Tags", "shared-nav-tags") }
                        }
                        if features.wishlists {
                            { view_link(SharedSection::Wishlists, Route::SharedWishlists { username: username.clone() }, "Wishlists", "shared-nav-wishlists") }
                        }
                        if features.albums {
                            { view_link(SharedSection::Albums, Route::SharedAlbums { username: username.clone() }, "Albums", "shared-nav-albums") }
                        }
                        if features.signs {
                            { view_link(SharedSection::Signatures, Route::SharedSignatures { username: username.clone() }, "Signatures", "shared-nav-signatures") }
                        }
                        if features.statistics {
                            { view_link(SharedSection::Statistics, Route::SharedStatistics { username: username.clone() }, "Statistics", "shared-nav-statistics") }
                        }
                    </nav>
                    <SharedSearchField {username} />
                    if auth.user.is_some() {
                        <NavLink to={Route::Collections} class="btn sm">{"My collections"}</NavLink>
                    } else {
                        <NavLink to={Route::Login} class="btn sm">{"Sign in"}</NavLink>
                    }
                </div>
            </header>
            <main id="main" class="content" tabindex="-1" ref={main_ref}>
                if let Some(crumbs) = &props.crumbs {
                    { view_crumbs(crumbs, &props.title) }
                }
                { for props.children.iter() }
            </main>
        </div>
    }
}

fn view_crumbs(crumbs: &[Crumb], title: &AttrValue) -> Html {
    html! {
        <nav class="visitor-crumbs" aria-label="Breadcrumb">
            { for crumbs.iter().map(|crumb| html! {
                <>
                    <NavLink to={crumb.route.clone()}>{ crumb.label.text("en") }</NavLink>
                    <span aria-hidden="true">{"/"}</span>
                </>
            }) }
            <span aria-current="page">{ title }</span>
        </nav>
    }
}

#[derive(Properties, PartialEq)]
struct SharedSearchFieldProps {
    username: String,
}

/// The search field of the header. On the page with the results, it has their term.
#[function_component(SharedSearchField)]
fn shared_search_field(props: &SharedSearchFieldProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let query = use_location()
        .and_then(|location| location.query::<SearchQuery>().ok())
        .unwrap_or_default();
    let term = use_state(|| query.term.clone());
    {
        let term = term.clone();
        use_effect_with(query.term.clone(), move |shown| term.set(shown.clone()));
    }
    let oninput = {
        let term = term.clone();
        Callback::from(move |e: InputEvent| {
            term.set(e.target_unchecked_into::<HtmlInputElement>().value());
        })
    };
    let onsubmit = {
        let term = term.clone();
        let username = props.username.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let route = Route::SharedSearch {
                username: username.clone(),
            };
            let query = SearchQuery {
                term: term.trim().to_string(),
                ..query
            };
            let _ = navigator.push_with_query(&route, &query);
        })
    };
    html! {
        <form
            role="search"
            class="topbar-search-form"
            data-testid="shared-nav-search"
            {onsubmit}
        >
            <button type="submit" data-testid="search-submit">
                { Icon::Search }
                <span class="sr">{"Search"}</span>
            </button>
            <input
                type="search"
                class="topbar-search-input"
                data-testid="search-term-input"
                placeholder="Search"
                aria-label={format!("Search what {} shares", props.username)}
                autocomplete="off"
                value={(*term).clone()}
                {oninput}
            />
        </form>
    }
}
