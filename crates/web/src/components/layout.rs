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

    html! {
        <div class="app-shell" data-testid="app-shell">
            <aside class="sidebar">
                <div class="sidebar-brand">{"Koillection"}</div>
                <ul class="sidebar-nav">
                    <li>
                        <Link<Route> to={Route::Collections} classes="active">
                            {"Collections"}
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
