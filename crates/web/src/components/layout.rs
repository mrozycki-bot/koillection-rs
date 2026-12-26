use koillection_shared::{AutocompleteResultDto, Feature};
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::{AuthAction, AuthContext};
use crate::branding::BrandingContext;
use crate::components::features::{use_shared_features, IfFeature};
use crate::components::states::{Message, MessageKind};
use crate::i18n::t;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct LayoutProps {
    pub title: AttrValue,
    pub children: Children,
}

#[function_component(AppLayout)]
pub fn app_layout(props: &LayoutProps) -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let branding = use_context::<BrandingContext>().expect("BrandingContext must be provided");
    let navigator = use_navigator().expect("Navigator must be available");
    let current_route = use_route::<Route>();
    let search_term = use_state(String::new);
    let autocomplete = use_state(|| Option::<AutocompleteResultDto>::None);
    let logout_error = use_state(|| Option::<String>::None);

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
        let logout_error = logout_error.clone();
        Callback::from(move |_| {
            let auth = auth.clone();
            let navigator = navigator.clone();
            let logout_error = logout_error.clone();
            spawn_local(async move {
                match api::logout().await {
                    Ok(()) => {
                        auth.dispatch(AuthAction::Logout);
                        navigator.push(&Route::Login);
                    }
                    // Only the server can remove the cookie, so the user is still signed in
                    Err(err) => logout_error.set(Some(err)),
                }
            });
        })
    };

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
    let is_search = matches!(current_route, Some(Route::Search));
    let is_advanced_search = matches!(
        current_route,
        Some(Route::AdvancedSearch | Route::AdvancedSearchDetail { .. })
    );
    let is_statistics = matches!(current_route, Some(Route::Statistics));
    let is_tools = matches!(current_route, Some(Route::Tools | Route::PrintableList));
    let is_imports = matches!(
        current_route,
        Some(
            Route::Imports
                | Route::CollectionImport { .. }
                | Route::CollectionImportMapping { .. }
                | Route::CollectionImportPreview { .. }
        )
    );
    let is_scrapers = matches!(
        current_route,
        Some(Route::Scrapers | Route::ScraperAdd | Route::ScraperEdit { .. })
    );
    let is_profile = matches!(current_route, Some(Route::Profile));
    let is_settings = matches!(current_route, Some(Route::Settings));
    let is_admin = matches!(
        current_route,
        Some(
            Route::AdminDashboard
                | Route::AdminUsers
                | Route::AdminUserAdd
                | Route::AdminUserEdit { .. }
                | Route::AdminConfiguration
                | Route::AdminErrors
                | Route::AdminErrorDetail { .. }
        )
    );
    let is_user_admin = user.roles.iter().any(|r| r == "ROLE_ADMIN");
    let loc = user.locale.as_str();

    let on_search_input = {
        let search_term = search_term.clone();
        let autocomplete = autocomplete.clone();
        Callback::from(move |e: InputEvent| {
            let value = e.target_unchecked_into::<HtmlInputElement>().value();
            search_term.set(value.clone());
            let trimmed = value.trim().to_string();
            if trimmed.len() < 2 {
                autocomplete.set(None);
                return;
            }
            let autocomplete = autocomplete.clone();
            spawn_local(async move {
                match api::fetch_search_autocomplete(&trimmed).await {
                    Ok(res) => autocomplete.set(Some(res)),
                    Err(_) => autocomplete.set(None),
                }
            });
        })
    };

    let on_search_submit = {
        let search_term = search_term.clone();
        let autocomplete = autocomplete.clone();
        let navigator = navigator.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let term = search_term.trim().to_string();
            autocomplete.set(None);
            if term.is_empty() {
                navigator.push(&Route::Search);
            } else {
                #[derive(serde::Serialize)]
                struct SearchQuery<'a> {
                    term: &'a str,
                }
                let _ = navigator.push_with_query(&Route::Search, &SearchQuery { term: &term });
            }
        })
    };

    let on_autocomplete_click = {
        let autocomplete = autocomplete.clone();
        let search_term = search_term.clone();
        let navigator = navigator.clone();
        Callback::from(move |(kind, id): (String, String)| {
            autocomplete.set(None);
            search_term.set(String::new());
            match kind.as_str() {
                "collection" => navigator.push(&Route::CollectionDetail { id }),
                "item" => navigator.push(&Route::ItemDetail { id }),
                "tag" => navigator.push(&Route::TagDetail { id }),
                "album" => navigator.push(&Route::AlbumDetail { id }),
                "wishlist" => navigator.push(&Route::WishlistDetail { id }),
                _ => navigator.push(&Route::Search),
            }
        })
    };

    html! {
        <div class="app-shell" data-testid="app-shell">
            <aside class="sidebar">
                <div class="sidebar-brand" data-testid="sidebar-brand">
                    if let Some(ref logo_path) = branding.config.app_logo {
                        <img
                            src={format!("/{logo_path}")}
                            alt=""
                            style="width: 24px; height: 24px; object-fit: contain; vertical-align: middle; margin-right: 0.5rem;"
                        />
                    }
                    { &branding.config.app_name }
                </div>
                <ul class="sidebar-nav">
                    <li>
                        <Link<Route> to={Route::Collections} classes={if is_collections { "active" } else { "" }}>
                            <span data-testid="nav-collections">{"Collections"}</span>
                        </Link<Route>>
                    </li>
                    <IfFeature feature={Feature::Tags}>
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
                    </IfFeature>
                    <IfFeature feature={Feature::Templates}>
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
                    </IfFeature>
                    <IfFeature feature={Feature::Signs}>
                        <li>
                            <Link<Route> to={Route::Signatures} classes={if is_signatures { "active" } else { "" }}>
                                <span data-testid="nav-signatures">{"Signatures"}</span>
                            </Link<Route>>
                        </li>
                    </IfFeature>
                    <IfFeature feature={Feature::Wishlists}>
                        <li>
                            <Link<Route> to={Route::Wishlists} classes={if is_wishlists { "active" } else { "" }}>
                                <span data-testid="nav-wishlists">{"Wishlists"}</span>
                            </Link<Route>>
                        </li>
                    </IfFeature>
                    <IfFeature feature={Feature::Albums}>
                        <li>
                            <Link<Route> to={Route::Albums} classes={if is_albums { "active" } else { "" }}>
                                <span data-testid="nav-albums">{"Albums"}</span>
                            </Link<Route>>
                        </li>
                    </IfFeature>
                    <IfFeature feature={Feature::Loans}>
                        <li>
                            <Link<Route> to={Route::Loans} classes={if is_loans { "active" } else { "" }}>
                                <span data-testid="nav-loans">{"Loans"}</span>
                            </Link<Route>>
                        </li>
                    </IfFeature>
                    <li>
                        <Link<Route> to={Route::Inventories} classes={if is_inventories { "active" } else { "" }}>
                            <span data-testid="nav-inventories">{"Inventories"}</span>
                        </Link<Route>>
                    </li>
                    <IfFeature feature={Feature::History}>
                        <li>
                            <Link<Route> to={Route::History} classes={if is_history { "active" } else { "" }}>
                                <span data-testid="nav-history">{"History"}</span>
                            </Link<Route>>
                        </li>
                    </IfFeature>
                    <li>
                        <Link<Route> to={Route::Search} classes={if is_search { "active" } else { "" }}>
                            <span data-testid="nav-search">{"Search"}</span>
                        </Link<Route>>
                    </li>
                    <li>
                        <Link<Route> to={Route::AdvancedSearch} classes={if is_advanced_search { "active" } else { "" }}>
                            <span data-testid="nav-advanced-search">{"Advanced Search"}</span>
                        </Link<Route>>
                    </li>
                    <IfFeature feature={Feature::Statistics}>
                        <li>
                            <Link<Route> to={Route::Statistics} classes={if is_statistics { "active" } else { "" }}>
                                <span data-testid="nav-statistics">{"Statistics"}</span>
                            </Link<Route>>
                        </li>
                    </IfFeature>
                    <li>
                        <Link<Route> to={Route::Tools} classes={if is_tools { "active" } else { "" }}>
                            <span data-testid="nav-tools">{"Tools"}</span>
                        </Link<Route>>
                    </li>
                    <IfFeature feature={Feature::Import}>
                        <li>
                            <Link<Route> to={Route::Imports} classes={if is_imports { "active" } else { "" }}>
                                <span data-testid="nav-imports">{"Imports"}</span>
                            </Link<Route>>
                        </li>
                    </IfFeature>
                    <IfFeature feature={Feature::Scraping}>
                        <li>
                            <Link<Route> to={Route::Scrapers} classes={if is_scrapers { "active" } else { "" }}>
                                <span data-testid="nav-scrapers">{ t(loc, "nav.scrapers") }</span>
                            </Link<Route>>
                        </li>
                    </IfFeature>
                    <li>
                        <Link<Route> to={Route::Profile} classes={if is_profile { "active" } else { "" }}>
                            <span data-testid="nav-profile">{ t(loc, "nav.profile") }</span>
                        </Link<Route>>
                    </li>
                    <li>
                        <Link<Route> to={Route::Settings} classes={if is_settings { "active" } else { "" }}>
                            <span data-testid="nav-settings">{ t(loc, "nav.settings") }</span>
                        </Link<Route>>
                    </li>
                    if is_user_admin {
                        <li>
                            <Link<Route> to={Route::AdminDashboard} classes={if is_admin { "active" } else { "" }}>
                                <span data-testid="nav-admin">{ t(loc, "nav.admin") }</span>
                            </Link<Route>>
                        </li>
                    }
                </ul>
            </aside>
            <div class="main-area">
                <header class="topbar">
                    <div class="topbar-title">{ &props.title }</div>
                    <div class="topbar-search">
                        <form class="topbar-search-form" data-testid="topbar-search-form" onsubmit={on_search_submit}>
                            <input
                                type="search"
                                class="topbar-search-input"
                                data-testid="topbar-search-input"
                                placeholder="Quick search..."
                                value={(*search_term).clone()}
                                oninput={on_search_input}
                            />
                            <button type="submit" class="btn btn-secondary btn-sm" data-testid="topbar-search-submit">
                                {"Search"}
                            </button>
                        </form>
                        if let Some(ref ac) = *autocomplete {
                            if !ac.results.is_empty() {
                                <div class="autocomplete-dropdown" data-testid="topbar-autocomplete-dropdown">
                                    { for ac.results.iter().map(|entry| {
                                        let kind = entry.kind.clone();
                                        let id = entry.id.clone();
                                        let on_click = on_autocomplete_click.clone();
                                        html! {
                                            <button
                                                type="button"
                                                class="autocomplete-item"
                                                onclick={Callback::from(move |_| on_click.emit((kind.clone(), id.clone())))}
                                            >
                                                <span class="autocomplete-label">{ &entry.label }</span>
                                                <span class="badge">{ &entry.kind }</span>
                                            </button>
                                        }
                                    }) }
                                    <div class="autocomplete-footer">
                                        { format!("{} total matches", ac.total_results_counter) }
                                    </div>
                                </div>
                            }
                        }
                    </div>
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
                    if let Some(ref err) = *logout_error {
                        <Message kind={MessageKind::Error} test_id="logout-error">
                            { format!("Could not log out, you are still signed in. {err}") }
                        </Message>
                    }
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
    let features = use_shared_features(&username);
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
    let is_search = matches!(current_route, Some(Route::SharedSearch { .. }));
    let is_statistics = matches!(current_route, Some(Route::SharedStatistics { .. }));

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
                    if features.tags {
                        <li>
                            <Link<Route>
                                to={Route::SharedTags { username: username.clone() }}
                                classes={if is_tags { "active" } else { "" }}
                            >
                                <span data-testid="shared-nav-tags">{"Tags"}</span>
                            </Link<Route>>
                        </li>
                    }
                    if features.wishlists {
                        <li>
                            <Link<Route>
                                to={Route::SharedWishlists { username: username.clone() }}
                                classes={if is_wishlists { "active" } else { "" }}
                            >
                                <span data-testid="shared-nav-wishlists">{"Wishlists"}</span>
                            </Link<Route>>
                        </li>
                    }
                    if features.albums {
                        <li>
                            <Link<Route>
                                to={Route::SharedAlbums { username: username.clone() }}
                                classes={if is_albums { "active" } else { "" }}
                            >
                                <span data-testid="shared-nav-albums">{"Albums"}</span>
                            </Link<Route>>
                        </li>
                    }
                    if features.signs {
                        <li>
                            <Link<Route>
                                to={Route::SharedSignatures { username: username.clone() }}
                                classes={if is_signatures { "active" } else { "" }}
                            >
                                <span data-testid="shared-nav-signatures">{"Signatures"}</span>
                            </Link<Route>>
                        </li>
                    }
                    <li>
                        <Link<Route>
                            to={Route::SharedSearch { username: username.clone() }}
                            classes={if is_search { "active" } else { "" }}
                        >
                            <span data-testid="shared-nav-search">{"Search"}</span>
                        </Link<Route>>
                    </li>
                    if features.statistics {
                        <li>
                            <Link<Route>
                                to={Route::SharedStatistics { username }}
                                classes={if is_statistics { "active" } else { "" }}
                            >
                                <span data-testid="shared-nav-statistics">{"Statistics"}</span>
                            </Link<Route>>
                        </li>
                    }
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
