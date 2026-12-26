use koillection_shared::UserSummary;
use wasm_bindgen::JsCast;
use web_sys::HtmlElement;
use yew::prelude::*;
use yew_router::prelude::*;

use super::add_dialog::AddDialog;
use super::icon::{view_logo, Icon};
use super::menu::Menu;
use super::nav_link::NavLink;
use super::page_change::use_page_change;
use super::quick_search::QuickSearch;
use super::sign_out::{use_sign_out, SignOut};
use crate::auth::AuthContext;
use crate::branding::{use_document_title, BrandingContext};
use crate::i18n::t;
use crate::navigation::{default_crumbs, Crumb, CrumbLabel, Section, MENU};
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct LayoutProps {
    pub title: AttrValue,
    /// The pages above this one, if the page knows more than the address tells.
    #[prop_or_default]
    pub crumbs: Option<Vec<Crumb>>,
    pub children: Children,
}

/// The frame of all pages of a signed-in user: menu, top bar and, on a phone, the bar at the bottom.
#[function_component(AppLayout)]
pub fn app_layout(props: &LayoutProps) -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let route = use_route::<Route>().unwrap_or(Route::Home);
    let sign_out = use_sign_out();
    let main_ref = use_node_ref();
    use_document_title(&props.title);
    use_page_change(&main_ref);

    if auth.loading {
        return html! { <div class="loading-screen">{"Loading Koillection..."}</div> };
    }
    if !auth.has_users {
        return html! { <Redirect<Route> to={Route::FirstConnection} /> };
    }
    let Some(ref user) = auth.user else {
        return html! { <Redirect<Route> to={Route::Login} /> };
    };

    let section = Section::of(&route);
    let crumbs = props
        .crumbs
        .clone()
        .unwrap_or_else(|| default_crumbs(&route));

    html! {
        <div class="app-shell" data-testid="app-shell">
            { view_skip_link() }
            <SideMenu user={user.clone()} {section} />
            <div class="main-area">
                <header class="topbar">
                    { view_crumbs(&crumbs, &props.title, &user.locale, &route) }
                    { view_account_menu(user, section, &sign_out) }
                </header>
                <main id="main" class="content" tabindex="-1" ref={main_ref}>
                    { sign_out.view_error() }
                    { for props.children.iter() }
                </main>
            </div>
            <PhoneBar user={user.clone()} {section} />
        </div>
    }
}

/// Lets keyboard users pass over the menu.
pub fn view_skip_link() -> Html {
    let onclick = Callback::from(|e: MouseEvent| {
        // The router would take the address with #main for a new page
        e.prevent_default();
        let main = gloo_utils::document().get_element_by_id("main");
        if let Some(main) = main.and_then(|main| main.dyn_into::<HtmlElement>().ok()) {
            let _ = main.focus();
        }
    });
    html! { <a class="skip" href="#main" {onclick}>{"Skip to content"}</a> }
}

pub fn is_admin(user: &UserSummary) -> bool {
    user.roles.iter().any(|role| role == "ROLE_ADMIN")
}

#[derive(Properties, PartialEq)]
struct FrameProps {
    user: UserSummary,
    section: Option<Section>,
}

#[function_component(SideMenu)]
fn side_menu(props: &FrameProps) -> Html {
    let branding = use_context::<BrandingContext>().expect("BrandingContext must be provided");
    let FrameProps { user, section } = props;
    let groups = MENU.iter().filter_map(|group| {
        let entries: Vec<Html> = group
            .iter()
            .filter_map(|entry| Some((*entry, entry.route(&user.features)?)))
            .map(|(entry, to)| {
                html! {
                    <li>
                        <NavLink
                            {to}
                            current={*section == Some(entry)}
                            test_id={format!("nav-{}", entry.id())}
                        >
                            { entry.icon() }
                            { t(&user.locale, entry.label()) }
                        </NavLink>
                    </li>
                }
            })
            .collect();
        (!entries.is_empty()).then(|| html! { <ul>{ for entries }</ul> })
    });

    html! {
        <div class="sidebar">
            <div class="sidebar-brand" data-testid="sidebar-brand">
                <NavLink to={Route::Collections}>
                    if let Some(ref logo) = branding.config.app_logo {
                        <img class="logo" src={format!("/{logo}")} alt="" />
                    } else {
                        { view_logo() }
                    }
                    <span>{ &branding.config.app_name }</span>
                </NavLink>
            </div>
            <QuickSearch />
            <nav class="sidebar-nav" aria-label="Main">{ for groups }</nav>
        </div>
    }
}

fn view_crumbs(crumbs: &[Crumb], title: &AttrValue, locale: &str, route: &Route) -> Html {
    let test_id = match route {
        Route::CollectionDetail { .. } => Some("collection-breadcrumbs"),
        Route::WishlistDetail { .. } => Some("wishlist-breadcrumbs"),
        Route::AlbumDetail { .. } => Some("album-breadcrumbs"),
        _ => None,
    };
    html! {
        <nav class="crumbs" aria-label="Breadcrumb" data-testid={test_id}>
            { for crumbs.iter().enumerate().map(|(i, crumb)| {
                // A phone shows only the link to the page directly above
                let is_last = i + 1 == crumbs.len();
                html! {
                    <>
                        <NavLink to={crumb.route.clone()} class={classes!(is_last.then_some("up"))}>
                            { match &crumb.label {
                                CrumbLabel::Page(key) => t(locale, key),
                                CrumbLabel::Name(name) => name,
                            } }
                        </NavLink>
                        <span aria-hidden="true">{"/"}</span>
                    </>
                }
            }) }
            <b aria-current="page">{ title }</b>
        </nav>
    }
}

fn view_account_menu(user: &UserSummary, section: Option<Section>, sign_out: &SignOut) -> Html {
    let entries = [Section::Profile, Section::Settings, Section::Admin];
    let label = html! {
        <>
            <span class="av" aria-hidden="true">
                if let Some(ref avatar) = user.avatar {
                    <img src={format!("/{}", avatar.trim_start_matches('/'))} alt="" />
                } else {
                    { user.username.chars().next().map(|c| c.to_uppercase().to_string()) }
                }
            </span>
            <span class="sr">{"Account"}</span>
        </>
    };
    html! {
        <Menu {label} plain=true test_id="account-menu">
            <p>
                {"Signed in as "}
                <span data-testid="topbar-username">{ &user.username }</span>
            </p>
            { for entries
                .into_iter()
                .filter(|entry| *entry != Section::Admin || is_admin(user))
                .filter_map(|entry| Some((entry, entry.route(&user.features)?)))
                .map(|(entry, to)| html! {
                    <NavLink
                        {to}
                        current={section == Some(entry)}
                        test_id={format!("nav-{}", entry.id())}
                    >
                        { entry.icon() }
                        { t(&user.locale, entry.label()) }
                    </NavLink>
                }) }
            <hr />
            <button type="button" data-testid="logout-button" onclick={sign_out.onclick.clone()}>
                { Icon::Leave }
                { t(&user.locale, "nav.logout") }
            </button>
        </Menu>
    }
}

/// The menu of a phone: what is used most, and a page with everything else.
#[function_component(PhoneBar)]
fn phone_bar(props: &FrameProps) -> Html {
    let add_open = use_state_eq(|| false);
    let FrameProps { user, section } = props;
    let quick = if user.features.wishlists {
        Section::Wishlists
    } else {
        Section::Tools
    };
    let main = [Section::Collections, Section::Search, quick];
    // Everything that has no place here is reached through the last entry
    let current = section.map(|open| {
        if main.contains(&open) {
            open
        } else {
            Section::More
        }
    });
    let view_entry = |entry: Section| {
        let to = entry.route(&user.features)?;
        // The other entries exist a second time in the menu for larger screens
        let prefix = if entry == Section::Search {
            "nav"
        } else {
            "bar"
        };
        Some(html! {
            <NavLink {to} current={current == Some(entry)} test_id={format!("{prefix}-{}", entry.id())}>
                { entry.icon() }
                { t(&user.locale, entry.label()) }
            </NavLink>
        })
    };
    let set_open = |open: bool| {
        let add_open = add_open.clone();
        move || add_open.set(open)
    };
    let on_add = Callback::from({
        let open = set_open(true);
        move |_: MouseEvent| open()
    });
    let on_close = Callback::from({
        let close = set_open(false);
        move |()| close()
    });

    html! {
        <>
            <nav class="phone-bar" aria-label="Main">
                { for view_entry(Section::Collections) }
                { for view_entry(Section::Search) }
                <button type="button" class="add" data-testid="bar-add" onclick={on_add}>
                    { Icon::Plus }
                    { t(&user.locale, "nav.add") }
                </button>
                { for view_entry(quick) }
                { for view_entry(Section::More) }
            </nav>
            <AddDialog open={*add_open} {on_close} />
        </>
    }
}
