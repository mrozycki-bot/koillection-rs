use koillection_shared::{Feature, OidcProblem};
use serde::{Deserialize, Serialize};
use yew::hook;
use yew_router::prelude::*;

/// The query of the forms for a new collection, wishlist or album, as in Legacy PHP.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParentQuery {
    pub parent: Option<String>,
}

/// The id in the [`ParentQuery`] of the current address.
#[hook]
pub fn use_parent_query() -> Option<String> {
    use_location()
        .and_then(|location| location.query::<ParentQuery>().ok())
        .and_then(|query| query.parent)
        // Anything else is not an id and could change the address of the request
        .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

/// The query with which the server sends the browser back when signing in elsewhere did not work.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OidcProblemQuery {
    pub oidc_problem: Option<OidcProblem>,
}

/// The [`OidcProblemQuery`] of the current address. Unknown problems are ignored.
#[hook]
pub fn use_oidc_problem() -> Option<OidcProblem> {
    use_location()
        .and_then(|location| location.query::<OidcProblemQuery>().ok())
        .and_then(|query| query.oidc_problem)
}

/// The query of the pages with search results.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    pub term: String,
    /// `None` if the settings of the user decide.
    #[serde(
        default,
        rename = "searchInData",
        skip_serializing_if = "Option::is_none"
    )]
    pub search_in_data: Option<bool>,
}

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
    #[at("/collections/:id/import")]
    CollectionImport { id: String },
    #[at("/collections/:id/import/:draft_id/mapping")]
    CollectionImportMapping { id: String, draft_id: String },
    #[at("/collections/:id/import/:draft_id/preview")]
    CollectionImportPreview { id: String, draft_id: String },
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
    #[at("/loans")]
    Loans,
    #[at("/items/:id/loan")]
    ItemLoan { id: String },
    #[at("/inventories")]
    Inventories,
    #[at("/inventories/add")]
    InventoryAdd,
    #[at("/inventories/:id")]
    InventoryDetail { id: String },
    #[at("/history")]
    History,
    #[at("/search")]
    Search,
    #[at("/advanced-item-search")]
    AdvancedSearch,
    #[at("/advanced-item-search/:id")]
    AdvancedSearchDetail { id: String },
    #[at("/statistics")]
    Statistics,
    #[at("/more")]
    More,
    #[at("/tools")]
    Tools,
    #[at("/tools/printable-list")]
    PrintableList,
    #[at("/tools/github-pages")]
    GitHubPagesExport,
    #[at("/imports")]
    Imports,
    #[at("/scrapers")]
    Scrapers,
    #[at("/scrapers/add")]
    ScraperAdd,
    #[at("/scrapers/:id/edit")]
    ScraperEdit { id: String },
    #[at("/profile")]
    Profile,
    #[at("/settings")]
    Settings,
    #[at("/admin")]
    AdminDashboard,
    #[at("/admin/users")]
    AdminUsers,
    #[at("/admin/users/add")]
    AdminUserAdd,
    #[at("/admin/users/:id/edit")]
    AdminUserEdit { id: String },
    #[at("/admin/configuration")]
    AdminConfiguration,
    #[at("/admin/errors")]
    AdminErrors,
    #[at("/admin/errors/:id")]
    AdminErrorDetail { id: String },
    #[at("/user/:username")]
    SharedProfile { username: String },
    #[at("/user/:username/collections")]
    SharedCollections { username: String },
    #[at("/user/:username/collections/:id")]
    SharedCollectionDetail { username: String, id: String },
    #[at("/user/:username/collections/:id/items")]
    SharedCollectionItems { username: String, id: String },
    #[at("/user/:username/items/:id")]
    SharedItemDetail { username: String, id: String },
    #[at("/user/:username/tags")]
    SharedTags { username: String },
    #[at("/user/:username/tags/:id")]
    SharedTagDetail { username: String, id: String },
    #[at("/user/:username/tags/:tag_id/items/:item_id")]
    SharedTagItemDetail {
        username: String,
        tag_id: String,
        item_id: String,
    },
    #[at("/user/:username/wishlists")]
    SharedWishlists { username: String },
    #[at("/user/:username/wishlists/:id")]
    SharedWishlistDetail { username: String, id: String },
    #[at("/user/:username/albums")]
    SharedAlbums { username: String },
    #[at("/user/:username/albums/:id")]
    SharedAlbumDetail { username: String, id: String },
    #[at("/user/:username/signatures")]
    SharedSignatures { username: String },
    #[at("/user/:username/search")]
    SharedSearch { username: String },
    #[at("/user/:username/statistics")]
    SharedStatistics { username: String },
    #[not_found]
    #[at("/404")]
    NotFound,
}

impl Route {
    /// The feature that the signed-in user needs for this page of theirs. Shared pages depend on the
    /// settings of their owner, which only the server knows.
    pub fn required_feature(&self) -> Option<Feature> {
        match self {
            Self::Tags
            | Self::TagAdd
            | Self::TagDetail { .. }
            | Self::TagEdit { .. }
            | Self::TagCategories
            | Self::TagCategoryAdd
            | Self::TagCategoryEdit { .. }
            | Self::CollectionBatchTagging { .. } => Some(Feature::Tags),
            Self::Templates
            | Self::TemplateAdd
            | Self::TemplateEdit { .. }
            | Self::ChoiceLists
            | Self::ChoiceListAdd
            | Self::ChoiceListEdit { .. } => Some(Feature::Templates),
            Self::Signatures => Some(Feature::Signs),
            Self::Wishlists
            | Self::WishlistAdd
            | Self::WishlistDetail { .. }
            | Self::WishlistEdit { .. }
            | Self::WishAdd { .. }
            | Self::WishEdit { .. } => Some(Feature::Wishlists),
            Self::Albums
            | Self::AlbumAdd
            | Self::AlbumDetail { .. }
            | Self::AlbumEdit { .. }
            | Self::PhotoAdd { .. }
            | Self::PhotoEdit { .. } => Some(Feature::Albums),
            Self::Loans | Self::ItemLoan { .. } => Some(Feature::Loans),
            Self::History => Some(Feature::History),
            Self::Statistics => Some(Feature::Statistics),
            Self::Imports
            | Self::CollectionImport { .. }
            | Self::CollectionImportMapping { .. }
            | Self::CollectionImportPreview { .. } => Some(Feature::Import),
            Self::Scrapers | Self::ScraperAdd | Self::ScraperEdit { .. } => Some(Feature::Scraping),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_need_their_feature() {
        let pages: [(Option<Feature>, &[&str]); 11] = [
            (
                Some(Feature::Tags),
                &[
                    "/tags",
                    "/tags/add",
                    "/tags/1",
                    "/tags/1/edit",
                    "/tag-categories",
                    "/tag-categories/add",
                    "/tag-categories/1/edit",
                    "/collections/1/batch-tagging",
                ],
            ),
            (
                Some(Feature::Templates),
                &[
                    "/templates",
                    "/templates/add",
                    "/templates/1/edit",
                    "/choice-lists",
                    "/choice-lists/add",
                    "/choice-lists/1/edit",
                ],
            ),
            (Some(Feature::Signs), &["/signatures"]),
            (
                Some(Feature::Wishlists),
                &[
                    "/wishlists",
                    "/wishlists/add",
                    "/wishlists/1",
                    "/wishlists/1/edit",
                    "/wishlists/1/wishes/add",
                    "/wishes/1/edit",
                ],
            ),
            (
                Some(Feature::Albums),
                &[
                    "/albums",
                    "/albums/add",
                    "/albums/1",
                    "/albums/1/edit",
                    "/albums/1/photos/add",
                    "/photos/1/edit",
                ],
            ),
            (Some(Feature::Loans), &["/loans", "/items/1/loan"]),
            (Some(Feature::History), &["/history"]),
            (Some(Feature::Statistics), &["/statistics"]),
            (
                Some(Feature::Import),
                &[
                    "/imports",
                    "/collections/1/import",
                    "/collections/1/import/2/mapping",
                    "/collections/1/import/2/preview",
                ],
            ),
            (
                Some(Feature::Scraping),
                &["/scrapers", "/scrapers/add", "/scrapers/1/edit"],
            ),
            (
                None,
                &[
                    "/",
                    "/collections/1",
                    "/items/1/edit",
                    "/search",
                    "/settings",
                    "/tools",
                    "/more",
                    // The server knows the settings of the owner
                    "/user/alice/tags",
                    "/user/alice/statistics",
                ],
            ),
        ];
        for (feature, paths) in pages {
            for path in paths {
                let route = Route::recognize(path).expect("a page");
                assert!(route != Route::NotFound, "{path}");
                assert_eq!(route.required_feature(), feature, "{path}");
            }
        }
    }
}
