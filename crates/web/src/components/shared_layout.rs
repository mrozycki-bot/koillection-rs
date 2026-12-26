use yew::prelude::*;
use yew_router::prelude::*;

use super::features::use_shared_features;
use super::icon::view_logo;
use super::layout::view_skip_link;
use super::nav_link::{use_current_in_view, NavLink};
use super::page_change::use_page_change;
use crate::auth::AuthContext;
use crate::branding::use_document_title;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct SharedLayoutProps {
    pub username: AttrValue,
    pub title: AttrValue,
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
    Search,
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
            Route::SharedSearch { .. } => Self::Search,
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
                        { view_logo() }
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
                        { view_link(SharedSection::Search, Route::SharedSearch { username }, "Search", "shared-nav-search") }
                    </nav>
                    if auth.user.is_some() {
                        <NavLink to={Route::Collections} class="btn sm">{"My collections"}</NavLink>
                    } else {
                        <NavLink to={Route::Login} class="btn sm">{"Sign in"}</NavLink>
                    }
                </div>
            </header>
            <main id="main" class="content" tabindex="-1" ref={main_ref}>
                { for props.children.iter() }
            </main>
        </div>
    }
}
