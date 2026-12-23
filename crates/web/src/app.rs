use yew::prelude::*;
use yew_router::prelude::*;

use crate::auth::{AuthContext, AuthProvider};
use crate::branding::BrandingProvider;
use crate::pages::admin::{
    AdminConfigurationPage, AdminDashboardPage, AdminErrorDetailPage, AdminErrorsPage,
    AdminUserFormPage, AdminUsersPage,
};
use crate::pages::advanced_search::AdvancedSearchPage;
use crate::pages::album_detail::AlbumDetailPage;
use crate::pages::album_form::AlbumFormPage;
use crate::pages::albums::AlbumsPage;
use crate::pages::batch_tagging::BatchTaggingPage;
use crate::pages::choice_list_form::ChoiceListFormPage;
use crate::pages::choice_lists::ChoiceListsPage;
use crate::pages::collection_detail::CollectionDetailPage;
use crate::pages::collection_form::CollectionFormPage;
use crate::pages::collections::CollectionsPage;
use crate::pages::first_connection::FirstConnectionPage;
use crate::pages::github_pages::GitHubPagesExportPage;
use crate::pages::history::HistoryPage;
use crate::pages::imports::{ImportMappingPage, ImportPreviewPage, ImportUploadPage, ImportsPage};
use crate::pages::inventories::{InventoriesPage, InventoryDetailPage, InventoryFormPage};
use crate::pages::item_detail::ItemDetailPage;
use crate::pages::item_form::ItemFormPage;
use crate::pages::loans::{LoanFormPage, LoansPage};
use crate::pages::login::LoginPage;
use crate::pages::photo_form::PhotoFormPage;
use crate::pages::profile::ProfilePage;
use crate::pages::scrapers::{ScraperFormPage, ScrapersPage};
use crate::pages::search::{SearchPage, SharedSearchPage};
use crate::pages::settings::SettingsPage;
use crate::pages::shared::{
    SharedAlbumDetailPage, SharedAlbumsPage, SharedCollectionDetailPage, SharedCollectionItemsPage,
    SharedItemDetailPage, SharedProfilePage, SharedSignaturesPage, SharedTagDetailPage,
    SharedTagItemDetailPage, SharedTagsPage, SharedWishlistDetailPage, SharedWishlistsPage,
};
use crate::pages::signatures::SignaturesPage;
use crate::pages::statistics::{SharedStatisticsPage, StatisticsPage};
use crate::pages::tag_categories::TagCategoriesPage;
use crate::pages::tag_category_form::TagCategoryFormPage;
use crate::pages::tag_detail::TagDetailPage;
use crate::pages::tag_form::TagFormPage;
use crate::pages::tags::TagsPage;
use crate::pages::template_form::TemplateFormPage;
use crate::pages::templates::TemplatesPage;
use crate::pages::tools::{PrintableListPage, ToolsPage};
use crate::pages::wish_form::WishFormPage;
use crate::pages::wishlist_detail::WishlistDetailPage;
use crate::pages::wishlist_form::WishlistFormPage;
use crate::pages::wishlists::WishlistsPage;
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
        Route::CollectionAdd => html! { <CollectionFormPage /> },
        Route::CollectionDetail { id } => html! { <CollectionDetailPage {id} /> },
        Route::CollectionEdit { id } => html! { <CollectionFormPage id={Some(id)} /> },
        Route::CollectionBatchTagging { id } => html! { <BatchTaggingPage {id} /> },
        Route::CollectionImport { id } => html! { <ImportUploadPage {id} /> },
        Route::CollectionImportMapping { id, draft_id } => {
            html! { <ImportMappingPage {id} {draft_id} /> }
        }
        Route::CollectionImportPreview { id, draft_id } => {
            html! { <ImportPreviewPage {id} {draft_id} /> }
        }
        Route::ItemAdd { id } => html! { <ItemFormPage default_collection_id={Some(id)} /> },
        Route::ItemDetail { id } => html! { <ItemDetailPage {id} /> },
        Route::ItemEdit { id } => html! { <ItemFormPage item_id={Some(id)} /> },
        Route::Tags => html! { <TagsPage /> },
        Route::TagAdd => html! { <TagFormPage /> },
        Route::TagDetail { id } => html! { <TagDetailPage {id} /> },
        Route::TagEdit { id } => html! { <TagFormPage id={Some(id)} /> },
        Route::TagCategories => html! { <TagCategoriesPage /> },
        Route::TagCategoryAdd => html! { <TagCategoryFormPage /> },
        Route::TagCategoryEdit { id } => html! { <TagCategoryFormPage id={Some(id)} /> },
        Route::Templates => html! { <TemplatesPage /> },
        Route::TemplateAdd => html! { <TemplateFormPage /> },
        Route::TemplateEdit { id } => html! { <TemplateFormPage id={Some(id)} /> },
        Route::ChoiceLists => html! { <ChoiceListsPage /> },
        Route::ChoiceListAdd => html! { <ChoiceListFormPage /> },
        Route::ChoiceListEdit { id } => html! { <ChoiceListFormPage id={Some(id)} /> },
        Route::Signatures => html! { <SignaturesPage /> },
        Route::Wishlists => html! { <WishlistsPage /> },
        Route::WishlistAdd => html! { <WishlistFormPage /> },
        Route::WishlistDetail { id } => html! { <WishlistDetailPage {id} /> },
        Route::WishlistEdit { id } => html! { <WishlistFormPage id={Some(id)} /> },
        Route::WishAdd { id } => html! { <WishFormPage default_wishlist_id={Some(id)} /> },
        Route::WishEdit { id } => html! { <WishFormPage wish_id={Some(id)} /> },
        Route::Albums => html! { <AlbumsPage /> },
        Route::AlbumAdd => html! { <AlbumFormPage /> },
        Route::AlbumDetail { id } => html! { <AlbumDetailPage {id} /> },
        Route::AlbumEdit { id } => html! { <AlbumFormPage id={Some(id)} /> },
        Route::PhotoAdd { id } => html! { <PhotoFormPage default_album_id={Some(id)} /> },
        Route::PhotoEdit { id } => html! { <PhotoFormPage photo_id={Some(id)} /> },
        Route::Loans => html! { <LoansPage /> },
        Route::ItemLoan { id } => html! { <LoanFormPage item_id={id} /> },
        Route::Inventories => html! { <InventoriesPage /> },
        Route::InventoryAdd => html! { <InventoryFormPage /> },
        Route::InventoryDetail { id } => html! { <InventoryDetailPage {id} /> },
        Route::History => html! { <HistoryPage /> },
        Route::Search => html! { <SearchPage /> },
        Route::AdvancedSearch => html! { <AdvancedSearchPage /> },
        Route::AdvancedSearchDetail { id } => html! { <AdvancedSearchPage search_id={Some(id)} /> },
        Route::Statistics => html! { <StatisticsPage /> },
        Route::Tools => html! { <ToolsPage /> },
        Route::PrintableList => html! { <PrintableListPage /> },
        Route::GitHubPagesExport => html! { <GitHubPagesExportPage /> },
        Route::Imports => html! { <ImportsPage /> },
        Route::Scrapers => html! { <ScrapersPage /> },
        Route::ScraperAdd => html! { <ScraperFormPage /> },
        Route::ScraperEdit { id } => html! { <ScraperFormPage id={Some(id)} /> },
        Route::Profile => html! { <ProfilePage /> },
        Route::Settings => html! { <SettingsPage /> },
        Route::AdminDashboard => html! { <AdminDashboardPage /> },
        Route::AdminUsers => html! { <AdminUsersPage /> },
        Route::AdminUserAdd => html! { <AdminUserFormPage /> },
        Route::AdminUserEdit { id } => html! { <AdminUserFormPage id={Some(id)} /> },
        Route::AdminConfiguration => html! { <AdminConfigurationPage /> },
        Route::AdminErrors => html! { <AdminErrorsPage /> },
        Route::AdminErrorDetail { id } => html! { <AdminErrorDetailPage {id} /> },
        Route::SharedProfile { username } | Route::SharedCollections { username } => {
            html! { <SharedProfilePage {username} /> }
        }
        Route::SharedCollectionDetail { username, id } => {
            html! { <SharedCollectionDetailPage {username} {id} /> }
        }
        Route::SharedCollectionItems { username, id } => {
            html! { <SharedCollectionItemsPage {username} {id} /> }
        }
        Route::SharedItemDetail { username, id } => {
            html! { <SharedItemDetailPage {username} {id} /> }
        }
        Route::SharedTags { username } => html! { <SharedTagsPage {username} /> },
        Route::SharedTagDetail { username, id } => {
            html! { <SharedTagDetailPage {username} {id} /> }
        }
        Route::SharedTagItemDetail {
            username,
            tag_id,
            item_id,
        } => {
            html! { <SharedTagItemDetailPage {username} {tag_id} {item_id} /> }
        }
        Route::SharedWishlists { username } => html! { <SharedWishlistsPage {username} /> },
        Route::SharedWishlistDetail { username, id } => {
            html! { <SharedWishlistDetailPage {username} {id} /> }
        }
        Route::SharedAlbums { username } => html! { <SharedAlbumsPage {username} /> },
        Route::SharedAlbumDetail { username, id } => {
            html! { <SharedAlbumDetailPage {username} {id} /> }
        }
        Route::SharedSignatures { username } => html! { <SharedSignaturesPage {username} /> },
        Route::SharedSearch { username } => html! { <SharedSearchPage {username} /> },
        Route::SharedStatistics { username } => html! { <SharedStatisticsPage {username} /> },
        Route::NotFound => html! { <HomeRedirect /> },
    }
}

#[function_component(App)]
pub fn app() -> Html {
    html! {
        <BrowserRouter>
            <AuthProvider>
                <BrandingProvider>
                    <Switch<Route> render={switch} />
                </BrandingProvider>
            </AuthProvider>
        </BrowserRouter>
    }
}
