use yew_router::prelude::*;

#[derive(Clone, Routable, PartialEq, Eq, Debug)]
pub enum Route {
    #[at("/")]
    Home,
    #[at("/first-connection")]
    FirstConnection,
    #[at("/login")]
    Login,
    #[at("/collections")]
    Collections,
    #[not_found]
    #[at("/404")]
    NotFound,
}
