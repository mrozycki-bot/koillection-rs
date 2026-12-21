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
    #[at("/collections/:id/batch-tagging")]
    CollectionBatchTagging { id: String },
    #[at("/collections/:id/items/add")]
    ItemAdd { id: String },
    #[at("/items/:id")]
    ItemDetail { id: String },
    #[at("/items/:id/edit")]
    ItemEdit { id: String },
    #[at("/tags")]
    Tags,
    #[at("/tags/add")]
    TagAdd,
    #[at("/tags/:id")]
    TagDetail { id: String },
    #[at("/tags/:id/edit")]
    TagEdit { id: String },
    #[at("/tag-categories")]
    TagCategories,
    #[at("/tag-categories/add")]
    TagCategoryAdd,
    #[at("/tag-categories/:id/edit")]
    TagCategoryEdit { id: String },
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
    #[at("/wishlists")]
    Wishlists,
    #[at("/wishlists/add")]
    WishlistAdd,
    #[at("/wishlists/:id")]
    WishlistDetail { id: String },
    #[at("/wishlists/:id/edit")]
    WishlistEdit { id: String },
    #[at("/wishlists/:id/wishes/add")]
    WishAdd { id: String },
    #[at("/wishes/:id/edit")]
    WishEdit { id: String },
    #[at("/albums")]
    Albums,
    #[at("/albums/add")]
    AlbumAdd,
    #[at("/albums/:id")]
    AlbumDetail { id: String },
    #[at("/albums/:id/edit")]
    AlbumEdit { id: String },
    #[at("/albums/:id/photos/add")]
    PhotoAdd { id: String },
    #[at("/photos/:id/edit")]
    PhotoEdit { id: String },
    #[not_found]
    #[at("/404")]
    NotFound,
}
