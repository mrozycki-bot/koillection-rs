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
    #[at("/collections/add")]
    CollectionAdd,
    #[at("/collections/:id")]
    CollectionDetail { id: String },
    #[at("/collections/:id/edit")]
    CollectionEdit { id: String },
    #[at("/collections/:id/items/add")]
    ItemAdd { id: String },
    #[at("/items/:id")]
    ItemDetail { id: String },
    #[at("/items/:id/edit")]
    ItemEdit { id: String },
    #[at("/templates")]
    Templates,
    #[at("/templates/add")]
    TemplateAdd,
    #[at("/templates/:id/edit")]
    TemplateEdit { id: String },
    #[at("/choice-lists")]
    ChoiceLists,
    #[at("/choice-lists/add")]
    ChoiceListAdd,
    #[at("/choice-lists/:id/edit")]
    ChoiceListEdit { id: String },
    #[at("/signatures")]
    Signatures,
    #[not_found]
    #[at("/404")]
    NotFound,
}
