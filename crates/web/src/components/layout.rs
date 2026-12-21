use yew::prelude::*;
use yew_router::prelude::*;

use crate::auth::{AuthAction, AuthContext};
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct LayoutProps {
    pub title: AttrValue,
    pub children: Children,
}

#[function_component(AppLayout)]
pub fn app_layout(props: &LayoutProps) -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let navigator = use_navigator().expect("Navigator must be available");

    if auth.loading {
        return html! { <div class="loading-screen">{"Loading Koillection..."}</div> };
    }
    if !auth.has_users {
        return html! { <Redirect<Route> to={Route::FirstConnection} /> };
    }
    let Some(ref user) = auth.user else {
        return html! { <Redirect<Route> to={Route::Login} /> };
    };

    let on_logout = {
        let auth = auth.clone();
        let navigator = navigator.clone();
        Callback::from(move |_| {
            auth.dispatch(AuthAction::Logout);
            navigator.push(&Route::Login);
        })
    };

    let current_route = use_route::<Route>();
    let is_collections = matches!(
        current_route,
        Some(
            Route::Collections
                | Route::CollectionAdd
                | Route::CollectionDetail { .. }
                | Route::CollectionEdit { .. }
                | Route::CollectionBatchTagging { .. }
                | Route::ItemAdd { .. }
                | Route::ItemDetail { .. }
                | Route::ItemEdit { .. }
        )
    );
    let is_tags = matches!(
        current_route,
        Some(Route::Tags | Route::TagAdd | Route::TagDetail { .. } | Route::TagEdit { .. })
    );
    let is_tag_categories = matches!(
        current_route,
        Some(Route::TagCategories | Route::TagCategoryAdd | Route::TagCategoryEdit { .. })
    );
    let is_templates = matches!(
        current_route,
        Some(Route::Templates | Route::TemplateAdd | Route::TemplateEdit { .. })
    );
    let is_choice_lists = matches!(
        current_route,
        Some(Route::ChoiceLists | Route::ChoiceListAdd | Route::ChoiceListEdit { .. })
    );
    let is_signatures = matches!(current_route, Some(Route::Signatures));
    let is_wishlists = matches!(
        current_route,
        Some(
            Route::Wishlists
                | Route::WishlistAdd
                | Route::WishlistDetail { .. }
                | Route::WishlistEdit { .. }
                | Route::WishAdd { .. }
                | Route::WishEdit { .. }
        )
    );
    let is_albums = matches!(
        current_route,
        Some(
            Route::Albums
                | Route::AlbumAdd
                | Route::AlbumDetail { .. }
                | Route::AlbumEdit { .. }
                | Route::PhotoAdd { .. }
                | Route::PhotoEdit { .. }
        )
    );
    let is_loans = matches!(current_route, Some(Route::Loans | Route::ItemLoan { .. }));
    let is_inventories = matches!(
        current_route,
        Some(Route::Inventories | Route::InventoryAdd | Route::InventoryDetail { .. })
    );
    let is_history = matches!(current_route, Some(Route::History));

    html! {
        <div class="app-shell" data-testid="app-shell">
            <aside class="sidebar">
                <div class="sidebar-brand">{"Koillection"}</div>
                <ul class="sidebar-nav">
                    <li>
                        <Link<Route> to={Route::Collections} classes={if is_collections { "active" } else { "" }}>
                            <span data-testid="nav-collections">{"Collections"}</span>
                        </Link<Route>>
                    </li>
                    <li>
                        <Link<Route> to={Route::Tags} classes={if is_tags { "active" } else { "" }}>
                            <span data-testid="nav-tags">{"Tags"}</span>
                        </Link<Route>>
                    </li>
                    <li>
                        <Link<Route> to={Route::TagCategories} classes={if is_tag_categories { "active" } else { "" }}>
                            <span data-testid="nav-tag-categories">{"Tag Categories"}</span>
                        </Link<Route>>
                    </li>
                    <li>
                        <Link<Route> to={Route::Templates} classes={if is_templates { "active" } else { "" }}>
                            <span data-testid="nav-templates">{"Templates"}</span>
                        </Link<Route>>
                    </li>
                    <li>
                        <Link<Route> to={Route::ChoiceLists} classes={if is_choice_lists { "active" } else { "" }}>
                            <span data-testid="nav-choice-lists">{"Choice Lists"}</span>
                        </Link<Route>>
                    </li>
                    <li>
                        <Link<Route> to={Route::Signatures} classes={if is_signatures { "active" } else { "" }}>
                            <span data-testid="nav-signatures">{"Signatures"}</span>
                        </Link<Route>>
                    </li>
                    <li>
                        <Link<Route> to={Route::Wishlists} classes={if is_wishlists { "active" } else { "" }}>
                            <span data-testid="nav-wishlists">{"Wishlists"}</span>
                        </Link<Route>>
                    </li>
                    <li>
                        <Link<Route> to={Route::Albums} classes={if is_albums { "active" } else { "" }}>
                            <span data-testid="nav-albums">{"Albums"}</span>
                        </Link<Route>>
                    </li>
                    <li>
                        <Link<Route> to={Route::Loans} classes={if is_loans { "active" } else { "" }}>
                            <span data-testid="nav-loans">{"Loans"}</span>
                        </Link<Route>>
                    </li>
                    <li>
                        <Link<Route> to={Route::Inventories} classes={if is_inventories { "active" } else { "" }}>
                            <span data-testid="nav-inventories">{"Inventories"}</span>
                        </Link<Route>>
                    </li>
                    <li>
                        <Link<Route> to={Route::History} classes={if is_history { "active" } else { "" }}>
                            <span data-testid="nav-history">{"History"}</span>
                        </Link<Route>>
                    </li>
                </ul>
            </aside>
            <div class="main-area">
                <header class="topbar">
                    <div class="topbar-title">{ &props.title }</div>
                    <div class="topbar-user">
                        <span data-testid="topbar-username">{ &user.username }</span>
                        <button
                            type="button"
                            class="btn btn-secondary"
                            data-testid="logout-button"
                            onclick={on_logout}
                        >
                            {"Logout"}
                        </button>
                    </div>
                </header>
                <main class="content">
                    { for props.children.iter() }
                </main>
            </div>
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct SharedLayoutProps {
    pub username: AttrValue,
    pub title: AttrValue,
    pub children: Children,
}

#[function_component(SharedLayout)]
pub fn shared_layout(props: &SharedLayoutProps) -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let username = props.username.to_string();
    let current_route = use_route::<Route>();

    let is_collections = matches!(
        current_route,
        Some(
            Route::SharedProfile { .. }
                | Route::SharedCollections { .. }
                | Route::SharedCollectionDetail { .. }
                | Route::SharedCollectionItems { .. }
                | Route::SharedItemDetail { .. }
        )
    );
    let is_tags = matches!(
        current_route,
        Some(
            Route::SharedTags { .. }
                | Route::SharedTagDetail { .. }
                | Route::SharedTagItemDetail { .. }
        )
    );
    let is_wishlists = matches!(
        current_route,
        Some(Route::SharedWishlists { .. } | Route::SharedWishlistDetail { .. })
    );
    let is_albums = matches!(
        current_route,
        Some(Route::SharedAlbums { .. } | Route::SharedAlbumDetail { .. })
    );
    let is_signatures = matches!(current_route, Some(Route::SharedSignatures { .. }));

    html! {
        <div class="app-shell" data-testid="shared-shell">
            <aside class="sidebar">
                <div class="sidebar-brand">{ format!("{}'s Koillection", props.username) }</div>
                <ul class="sidebar-nav">
                    <li>
                        <Link<Route>
                            to={Route::SharedCollections { username: username.clone() }}
                            classes={if is_collections { "active" } else { "" }}
                        >
                            <span data-testid="shared-nav-collections">{"Collections"}</span>
                        </Link<Route>>
                    </li>
                    <li>
                        <Link<Route>
                            to={Route::SharedTags { username: username.clone() }}
                            classes={if is_tags { "active" } else { "" }}
                        >
                            <span data-testid="shared-nav-tags">{"Tags"}</span>
                        </Link<Route>>
                    </li>
                    <li>
                        <Link<Route>
                            to={Route::SharedWishlists { username: username.clone() }}
                            classes={if is_wishlists { "active" } else { "" }}
                        >
                            <span data-testid="shared-nav-wishlists">{"Wishlists"}</span>
                        </Link<Route>>
                    </li>
                    <li>
                        <Link<Route>
                            to={Route::SharedAlbums { username: username.clone() }}
                            classes={if is_albums { "active" } else { "" }}
                        >
                            <span data-testid="shared-nav-albums">{"Albums"}</span>
                        </Link<Route>>
                    </li>
                    <li>
                        <Link<Route>
                            to={Route::SharedSignatures { username }}
                            classes={if is_signatures { "active" } else { "" }}
                        >
                            <span data-testid="shared-nav-signatures">{"Signatures"}</span>
                        </Link<Route>>
                    </li>
                </ul>
            </aside>
            <div class="main-area">
                <header class="topbar">
                    <div class="topbar-title">{ &props.title }</div>
                    <div class="topbar-user">
                        if let Some(ref viewer) = auth.user {
                            <Link<Route> to={Route::Collections} classes="btn btn-secondary btn-sm">
                                { format!("My Collections ({})", viewer.username) }
                            </Link<Route>>
                        } else {
                            <Link<Route> to={Route::Login} classes="btn btn-secondary btn-sm">
                                {"Sign In"}
                            </Link<Route>>
                        }
                    </div>
                </header>
                <main class="content">
                    { for props.children.iter() }
                </main>
            </div>
        </div>
    }
}
