//! Where a page belongs in the menu, and which pages are above it.

use koillection_shared::{BreadcrumbItem, Feature, FeaturesDto};

use crate::components::icon::Icon;
use crate::i18n::t;
use crate::router::Route;

/// An entry of the menu, with all pages that belong to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Collections,
    Wishlists,
    Albums,
    Tags,
    Signatures,
    Loans,
    Lists,
    Inventories,
    AdvancedSearch,
    Tools,
    History,
    Statistics,
    Search,
    More,
    Profile,
    Settings,
    Admin,
}

/// The menu in its three groups.
pub const MENU: [&[Section]; 3] = [
    &[
        Section::Collections,
        Section::Wishlists,
        Section::Albums,
        Section::Tags,
        Section::Signatures,
        Section::Loans,
    ],
    &[
        Section::Lists,
        Section::Inventories,
        Section::AdvancedSearch,
        Section::Tools,
    ],
    &[Section::History, Section::Statistics],
];

impl Section {
    pub fn of(route: &Route) -> Option<Self> {
        Some(match route {
            Route::Collections
            | Route::CollectionAdd
            | Route::CollectionDetail { .. }
            | Route::CollectionEdit { .. }
            | Route::CollectionBatchTagging { .. }
            | Route::ItemAdd { .. }
            | Route::ItemDetail { .. }
            | Route::ItemEdit { .. } => Self::Collections,
            Route::Wishlists
            | Route::WishlistAdd
            | Route::WishlistDetail { .. }
            | Route::WishlistEdit { .. }
            | Route::WishAdd { .. }
            | Route::WishEdit { .. } => Self::Wishlists,
            Route::Albums
            | Route::AlbumAdd
            | Route::AlbumDetail { .. }
            | Route::AlbumEdit { .. }
            | Route::PhotoAdd { .. }
            | Route::PhotoEdit { .. } => Self::Albums,
            Route::Tags
            | Route::TagAdd
            | Route::TagDetail { .. }
            | Route::TagEdit { .. }
            | Route::TagCategories
            | Route::TagCategoryAdd
            | Route::TagCategoryEdit { .. } => Self::Tags,
            Route::Signatures => Self::Signatures,
            Route::Loans | Route::ItemLoan { .. } => Self::Loans,
            Route::Templates
            | Route::TemplateAdd
            | Route::TemplateEdit { .. }
            | Route::ChoiceLists
            | Route::ChoiceListAdd
            | Route::ChoiceListEdit { .. }
            | Route::Scrapers
            | Route::ScraperAdd
            | Route::ScraperEdit { .. } => Self::Lists,
            Route::Inventories | Route::InventoryAdd | Route::InventoryDetail { .. } => {
                Self::Inventories
            }
            Route::AdvancedSearch | Route::AdvancedSearchDetail { .. } => Self::AdvancedSearch,
            Route::Tools
            | Route::PrintableList
            | Route::GitHubPagesExport
            | Route::Imports
            | Route::CollectionImport { .. }
            | Route::CollectionImportMapping { .. }
            | Route::CollectionImportPreview { .. } => Self::Tools,
            Route::History => Self::History,
            Route::Statistics => Self::Statistics,
            Route::Search => Self::Search,
            Route::More => Self::More,
            Route::Profile => Self::Profile,
            Route::Settings => Self::Settings,
            Route::AdminDashboard
            | Route::AdminUsers
            | Route::AdminUserAdd
            | Route::AdminUserEdit { .. }
            | Route::AdminConfiguration
            | Route::AdminErrors
            | Route::AdminErrorDetail { .. } => Self::Admin,
            _ => return None,
        })
    }

    /// The first page of the section, or `None` if the user has switched all of its features off.
    pub fn route(self, features: &FeaturesDto) -> Option<Route> {
        let first = match self {
            Self::Collections => Route::Collections,
            Self::Wishlists => Route::Wishlists,
            Self::Albums => Route::Albums,
            Self::Tags => Route::Tags,
            Self::Signatures => Route::Signatures,
            Self::Loans => Route::Loans,
            Self::Lists if features.is_enabled(Feature::Templates) => Route::Templates,
            Self::Lists => Route::Scrapers,
            Self::Inventories => Route::Inventories,
            Self::AdvancedSearch => Route::AdvancedSearch,
            Self::Tools => Route::Tools,
            Self::History => Route::History,
            Self::Statistics => Route::Statistics,
            Self::Search => Route::Search,
            Self::More => Route::More,
            Self::Profile => Route::Profile,
            Self::Settings => Route::Settings,
            Self::Admin => Route::AdminDashboard,
        };
        first
            .required_feature()
            .is_none_or(|feature| features.is_enabled(feature))
            .then_some(first)
    }

    /// Key of the name for [`t`](crate::i18n::t).
    pub fn label(self) -> &'static str {
        match self {
            Self::Collections => "nav.collections",
            Self::Wishlists => "nav.wishlists",
            Self::Albums => "nav.albums",
            Self::Tags => "nav.tags",
            Self::Signatures => "nav.signatures",
            Self::Loans => "nav.loans",
            Self::Lists => "nav.lists",
            Self::Inventories => "nav.inventories",
            Self::AdvancedSearch => "nav.advanced_search",
            Self::Tools => "nav.tools",
            Self::History => "nav.history",
            Self::Statistics => "nav.statistics",
            Self::Search => "nav.search",
            Self::More => "nav.more",
            Self::Profile => "nav.profile",
            Self::Settings => "nav.settings",
            Self::Admin => "nav.admin",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Collections => Icon::Box,
            Self::Wishlists => Icon::Heart,
            Self::Albums => Icon::Photo,
            Self::Tags => Icon::Tag,
            Self::Signatures => Icon::Signature,
            Self::Loans => Icon::Swap,
            Self::Lists => Icon::Copy,
            Self::Inventories => Icon::Checklist,
            Self::AdvancedSearch | Self::Search => Icon::Search,
            Self::Tools => Icon::Tool,
            Self::History => Icon::Clock,
            Self::Statistics => Icon::Chart,
            Self::More => Icon::Menu,
            Self::Profile => Icon::User,
            Self::Settings => Icon::Sliders,
            Self::Admin => Icon::Shield,
        }
    }

    /// Part of the test ids of its links.
    pub fn id(self) -> &'static str {
        match self {
            Self::Collections => "collections",
            Self::Wishlists => "wishlists",
            Self::Albums => "albums",
            Self::Tags => "tags",
            Self::Signatures => "signatures",
            Self::Loans => "loans",
            Self::Lists => "lists",
            Self::Inventories => "inventories",
            Self::AdvancedSearch => "advanced-search",
            Self::Tools => "tools",
            Self::History => "history",
            Self::Statistics => "statistics",
            Self::Search => "search",
            Self::More => "more",
            Self::Profile => "profile",
            Self::Settings => "settings",
            Self::Admin => "admin",
        }
    }
}

/// The text of a [`Crumb`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CrumbLabel {
    /// Key of the name for [`t`](crate::i18n::t).
    Page(&'static str),
    /// Name of an entry.
    Name(String),
}

impl CrumbLabel {
    pub fn text(&self, locale: &str) -> &str {
        match self {
            Self::Page(key) => t(locale, key),
            Self::Name(name) => name,
        }
    }
}

/// A page above the current one.
#[derive(Clone, Debug, PartialEq)]
pub struct Crumb {
    pub label: CrumbLabel,
    pub route: Route,
}

impl Crumb {
    pub fn page(key: &'static str, route: Route) -> Self {
        Self {
            label: CrumbLabel::Page(key),
            route,
        }
    }

    pub fn entry(name: impl Into<String>, route: Route) -> Self {
        Self {
            label: CrumbLabel::Name(name.into()),
            route,
        }
    }
}

/// The first page of the section, then all entries of `trail` except the current one.
pub fn entry_crumbs(
    first: Crumb,
    trail: &[BreadcrumbItem],
    current: Option<&str>,
    route: impl Fn(String) -> Route,
) -> Vec<Crumb> {
    let parents = trail
        .iter()
        .filter(|entry| Some(entry.id.as_str()) != current)
        .map(|entry| Crumb::entry(entry.title.clone(), route(entry.id.clone())));
    std::iter::once(first).chain(parents).collect()
}

/// The pages above `route`, as far as the address alone tells. Pages that know the names of the
/// entries above them give those to the layout instead.
pub fn default_crumbs(route: &Route) -> Vec<Crumb> {
    let collections = || Crumb::page("nav.collections", Route::Collections);
    let collection =
        |id: &String| Crumb::entry("Collection", Route::CollectionDetail { id: id.clone() });
    let item = |id: &String| Crumb::entry("Item", Route::ItemDetail { id: id.clone() });
    let wishlists = || Crumb::page("nav.wishlists", Route::Wishlists);
    let wishlist = |id: &String| Crumb::entry("Wishlist", Route::WishlistDetail { id: id.clone() });
    let albums = || Crumb::page("nav.albums", Route::Albums);
    let album = |id: &String| Crumb::entry("Album", Route::AlbumDetail { id: id.clone() });
    let tags = || Crumb::page("nav.tags", Route::Tags);
    let tools = || Crumb::page("nav.tools", Route::Tools);
    let imports = || Crumb::page("nav.imports", Route::Imports);
    let admin = || Crumb::page("nav.admin", Route::AdminDashboard);
    match route {
        Route::CollectionAdd | Route::CollectionDetail { .. } | Route::ItemDetail { .. } => {
            vec![collections()]
        }
        Route::CollectionEdit { id }
        | Route::CollectionBatchTagging { id }
        | Route::ItemAdd { id } => vec![collections(), collection(id)],
        Route::ItemEdit { id } | Route::ItemLoan { id } => vec![collections(), item(id)],
        Route::WishlistAdd | Route::WishlistDetail { .. } | Route::WishEdit { .. } => {
            vec![wishlists()]
        }
        Route::WishlistEdit { id } | Route::WishAdd { id } => vec![wishlists(), wishlist(id)],
        Route::AlbumAdd | Route::AlbumDetail { .. } | Route::PhotoEdit { .. } => vec![albums()],
        Route::AlbumEdit { id } | Route::PhotoAdd { id } => vec![albums(), album(id)],
        Route::TagAdd | Route::TagDetail { .. } | Route::TagCategories => vec![tags()],
        Route::TagEdit { id } => {
            let tag = Crumb::entry("Tag", Route::TagDetail { id: id.clone() });
            vec![tags(), tag]
        }
        Route::TagCategoryAdd | Route::TagCategoryEdit { .. } => vec![
            tags(),
            Crumb::page("nav.tag_categories", Route::TagCategories),
        ],
        Route::TemplateAdd | Route::TemplateEdit { .. } => {
            vec![Crumb::page("nav.templates", Route::Templates)]
        }
        Route::ChoiceListAdd | Route::ChoiceListEdit { .. } => {
            vec![Crumb::page("nav.choice_lists", Route::ChoiceLists)]
        }
        Route::ScraperAdd | Route::ScraperEdit { .. } => {
            vec![Crumb::page("nav.scrapers", Route::Scrapers)]
        }
        Route::InventoryAdd | Route::InventoryDetail { .. } => {
            vec![Crumb::page("nav.inventories", Route::Inventories)]
        }
        Route::AdvancedSearchDetail { .. } => {
            vec![Crumb::page("nav.advanced_search", Route::AdvancedSearch)]
        }
        Route::PrintableList | Route::GitHubPagesExport | Route::Imports => vec![tools()],
        Route::CollectionImport { .. }
        | Route::CollectionImportMapping { .. }
        | Route::CollectionImportPreview { .. } => vec![tools(), imports()],
        Route::AdminUsers | Route::AdminConfiguration | Route::AdminErrors => vec![admin()],
        Route::AdminUserAdd | Route::AdminUserEdit { .. } => {
            vec![admin(), Crumb::page("admin.users", Route::AdminUsers)]
        }
        Route::AdminErrorDetail { .. } => {
            vec![admin(), Crumb::page("admin.errors", Route::AdminErrors)]
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use yew_router::Routable;

    use super::*;

    fn route(path: &str) -> Route {
        Route::recognize(path).expect("a page")
    }

    fn all_on() -> FeaturesDto {
        serde_json::from_value(serde_json::json!({
            "tags": true, "signs": true, "wishlists": true, "albums": true, "loans": true,
            "templates": true, "history": true, "statistics": true, "scraping": true,
            "import": true,
        }))
        .expect("all features")
    }

    #[test]
    fn pages_belong_to_a_menu_entry() {
        let pages = [
            ("/items/1/edit", Section::Collections),
            ("/wishes/1/edit", Section::Wishlists),
            ("/photos/1/edit", Section::Albums),
            ("/tag-categories/1/edit", Section::Tags),
            ("/items/1/loan", Section::Loans),
            ("/choice-lists/add", Section::Lists),
            ("/scrapers", Section::Lists),
            ("/collections/1/import", Section::Tools),
            ("/tools/github-pages", Section::Tools),
            ("/more", Section::More),
            ("/admin/errors/1", Section::Admin),
        ];
        for (path, section) in pages {
            assert_eq!(Section::of(&route(path)), Some(section), "{path}");
        }
        assert_eq!(Section::of(&Route::Login), None);
        assert_eq!(Section::of(&route("/user/alice/tags")), None);
    }

    #[test]
    fn every_entry_opens_its_own_section() {
        for section in MENU.concat() {
            let first = section.route(&all_on()).expect("a page");
            assert_eq!(Section::of(&first), Some(section));
        }
    }

    #[test]
    fn switched_off_sections_have_no_page() {
        let mut features = all_on();
        features.wishlists = false;
        assert_eq!(Section::Wishlists.route(&features), None);
        assert_eq!(
            Section::Inventories.route(&features),
            Some(Route::Inventories)
        );

        features.templates = false;
        assert_eq!(Section::Lists.route(&features), Some(Route::Scrapers));
        features.scraping = false;
        assert_eq!(Section::Lists.route(&features), None);
    }

    #[test]
    fn crumbs_lead_from_the_section_to_the_page() {
        let routes = |path: &str| {
            default_crumbs(&route(path))
                .into_iter()
                .map(|crumb| crumb.route.to_path())
                .collect::<Vec<_>>()
        };
        assert!(routes("/collections").is_empty());
        assert_eq!(routes("/items/1/edit"), ["/collections", "/items/1"]);
        assert_eq!(routes("/tag-categories/add"), ["/tags", "/tag-categories"]);
        assert_eq!(routes("/imports"), ["/tools"]);
        assert_eq!(routes("/collections/1/import"), ["/tools", "/imports"]);
    }

    #[test]
    fn the_current_entry_is_not_above_itself() {
        let trail = [("1", "Books"), ("2", "Novels")].map(|(id, title)| BreadcrumbItem {
            id: id.to_string(),
            title: title.to_string(),
        });
        let names = |current| {
            let first = Crumb::page("nav.collections", Route::Collections);
            entry_crumbs(first, &trail, current, |id| Route::CollectionDetail { id })
                .into_iter()
                .map(|crumb| crumb.label)
                .collect::<Vec<_>>()
        };
        let name = |name: &str| CrumbLabel::Name(name.to_string());
        let section = CrumbLabel::Page("nav.collections");
        assert_eq!(names(Some("2")), [section.clone(), name("Books")]);
        assert_eq!(names(None), [section, name("Books"), name("Novels")]);
    }
}
