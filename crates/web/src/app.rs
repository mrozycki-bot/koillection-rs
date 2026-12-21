use yew::prelude::*;
use yew_router::prelude::*;

use crate::auth::{AuthContext, AuthProvider};
use crate::pages::collections::CollectionsPage;
use crate::pages::first_connection::FirstConnectionPage;
use crate::pages::login::LoginPage;
use crate::router::Route;

#[function_component(HomeRedirect)]
fn home_redirect() -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    if auth.loading {
        return html! { <div class="loading-screen">{"Loading Koillection..."}</div> };
    }
    if !auth.has_users {
        return html! { <Redirect<Route> to={Route::FirstConnection} /> };
    }
    if auth.user.is_some() {
        return html! { <Redirect<Route> to={Route::Collections} /> };
    }
    html! { <Redirect<Route> to={Route::Login} /> }
}

fn switch(route: Route) -> Html {
    match route {
        Route::Home => html! { <HomeRedirect /> },
        Route::FirstConnection => html! { <FirstConnectionPage /> },
        Route::Login => html! { <LoginPage /> },
        Route::Collections => html! { <CollectionsPage /> },
        Route::NotFound => html! { <HomeRedirect /> },
    }
}

#[function_component(App)]
pub fn app() -> Html {
    html! {
        <BrowserRouter>
            <AuthProvider>
                <Switch<Route> render={switch} />
            </AuthProvider>
        </BrowserRouter>
    }
}
