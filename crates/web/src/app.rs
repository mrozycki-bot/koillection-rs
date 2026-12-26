use yew::prelude::*;
use yew_router::prelude::*;

use crate::auth::{AuthContext, AuthProvider};
use crate::branding::BrandingProvider;
use crate::components::features::FeaturePage;
use crate::components::toast::ToastProvider;
use crate::pages::admin::{
    AdminConfigurationPage, AdminDashboardPage, AdminErrorDetailPage, AdminErrorsPage,
    AdminUserFormPage, AdminUsersPage,
};
use crate::pages::advanced_search::AdvancedSearchPage;
use crate::pages::album_detail::AlbumDetailPage;
use crate::pages::album_form::{AlbumAddPage, AlbumFormPage};
use crate::pages::batch_tagging::BatchTaggingPage;
use crate::pages::choice_list_form::ChoiceListFormPage;
use crate::pages::choice_lists::ChoiceListsPage;
use crate::pages::collection_detail::CollectionDetailPage;
use crate::pages::collection_form::{CollectionAddPage, CollectionFormPage};
use crate::pages::collections::CollectionsPage;
use crate::pages::first_connection::FirstConnectionPage;
use crate::pages::github_pages::GitHubPagesExportPage;
use crate::pages::history::HistoryPage;
use crate::pages::imports::{ImportMappingPage, ImportPreviewPage, ImportUploadPage, ImportsPage};
use crate::pages::inventories::InventoriesPage;
use crate::pages::inventory_detail::InventoryDetailPage;
use crate::pages::inventory_form::InventoryFormPage;
use crate::pages::item_detail::ItemDetailPage;
use crate::pages::item_form::ItemFormPage;
use crate::pages::loan_form::LoanFormPage;
use crate::pages::loans::LoansPage;
use crate::pages::login::LoginPage;
use crate::pages::more::MorePage;
use crate::pages::overview::{Overview, OverviewPage};
use crate::pages::photo_form::PhotoFormPage;
use crate::pages::profile::ProfilePage;
use crate::pages::scraper_form::ScraperFormPage;
use crate::pages::scrapers::ScrapersPage;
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
use crate::pages::wishlist_form::{WishlistAddPage, WishlistFormPage};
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
    let feature = route.required_feature();
    let page = view_page(route);
    match feature {
        Some(feature) => html! { <FeaturePage {feature}>{ page }</FeaturePage> },
        None => page,
    }
}

/// Pages of one entry have its id as their key. Otherwise a page would be reused for the next entry,
/// with the old values in its form, and late answers for the old entry would replace the new ones.
fn view_page(route: Route) -> Html {
    match route {
        Route::Home => html! { <HomeRedirect /> },
        Route::FirstConnection => html! { <FirstConnectionPage /> },
        Route::Login => html! { <LoginPage /> },
        Route::Collections => html! { <CollectionsPage /> },
        Route::CollectionAdd => html! { <CollectionAddPage /> },
        Route::CollectionDetail { id } => {
            html! { <CollectionDetailPage key={id} id={id.clone()} /> }
        }
        Route::CollectionEdit { id } => {
            html! { <CollectionFormPage key={id} id={Some(id.clone())} /> }
        }
        Route::CollectionBatchTagging { id } => {
            html! { <BatchTaggingPage key={id} id={id.clone()} /> }
        }
        Route::CollectionImport { id } => html! { <ImportUploadPage key={id} id={id.clone()} /> },
        Route::CollectionImportMapping { id, draft_id } => {
            html! { <ImportMappingPage {id} {draft_id} /> }
        }
        Route::CollectionImportPreview { id, draft_id } => {
            html! { <ImportPreviewPage {id} {draft_id} /> }
        }
        Route::ItemAdd { id } => {
            html! { <ItemFormPage key={id} default_collection_id={Some(id.clone())} /> }
        }
        Route::ItemDetail { id } => html! { <ItemDetailPage key={id} id={id.clone()} /> },
        Route::ItemEdit { id } => html! { <ItemFormPage key={id} item_id={Some(id.clone())} /> },
        Route::Tags => html! { <TagsPage /> },
        Route::TagAdd => html! { <TagFormPage /> },
        Route::TagDetail { id } => html! { <TagDetailPage key={id} id={id.clone()} /> },
        Route::TagEdit { id } => html! { <TagFormPage key={id} id={Some(id.clone())} /> },
        Route::TagCategories => html! { <TagCategoriesPage /> },
        Route::TagCategoryAdd => html! { <TagCategoryFormPage /> },
        Route::TagCategoryEdit { id } => {
            html! { <TagCategoryFormPage key={id} id={Some(id.clone())} /> }
        }
        Route::Templates => html! { <TemplatesPage /> },
        Route::TemplateAdd => html! { <TemplateFormPage /> },
        Route::TemplateEdit { id } => html! { <TemplateFormPage key={id} id={Some(id.clone())} /> },
        Route::ChoiceLists => html! { <ChoiceListsPage /> },
        Route::ChoiceListAdd => html! { <ChoiceListFormPage /> },
        Route::ChoiceListEdit { id } => {
            html! { <ChoiceListFormPage key={id} id={Some(id.clone())} /> }
        }
        Route::Signatures => html! { <SignaturesPage /> },
        Route::Wishlists => html! { <OverviewPage key="wishlists" of={Overview::Wishlists} /> },
        Route::WishlistAdd => html! { <WishlistAddPage /> },
        Route::WishlistDetail { id } => html! { <WishlistDetailPage key={id} id={id.clone()} /> },
        Route::WishlistEdit { id } => html! { <WishlistFormPage key={id} id={Some(id.clone())} /> },
        Route::WishAdd { id } => {
            html! { <WishFormPage key={id} default_wishlist_id={Some(id.clone())} /> }
        }
        Route::WishEdit { id } => html! { <WishFormPage key={id} wish_id={Some(id.clone())} /> },
        Route::Albums => html! { <OverviewPage key="albums" of={Overview::Albums} /> },
        Route::AlbumAdd => html! { <AlbumAddPage /> },
        Route::AlbumDetail { id } => html! { <AlbumDetailPage key={id} id={id.clone()} /> },
        Route::AlbumEdit { id } => html! { <AlbumFormPage key={id} id={Some(id.clone())} /> },
        Route::PhotoAdd { id } => {
            html! { <PhotoFormPage key={id} default_album_id={Some(id.clone())} /> }
        }
        Route::PhotoEdit { id } => html! { <PhotoFormPage key={id} photo_id={Some(id.clone())} /> },
        Route::Loans => html! { <LoansPage /> },
        Route::ItemLoan { id } => html! { <LoanFormPage key={id} item_id={id.clone()} /> },
        Route::Inventories => html! { <InventoriesPage /> },
        Route::InventoryAdd => html! { <InventoryFormPage /> },
        Route::InventoryDetail { id } => html! { <InventoryDetailPage key={id} id={id.clone()} /> },
        Route::History => html! { <HistoryPage /> },
        Route::Search => html! { <SearchPage /> },
        Route::AdvancedSearch => html! { <AdvancedSearchPage /> },
        Route::AdvancedSearchDetail { id } => html! { <AdvancedSearchPage search_id={Some(id)} /> },
        Route::Statistics => html! { <StatisticsPage /> },
        Route::More => html! { <MorePage /> },
        Route::Tools => html! { <ToolsPage /> },
        Route::PrintableList => html! { <PrintableListPage /> },
        Route::GitHubPagesExport => html! { <GitHubPagesExportPage /> },
        Route::Imports => html! { <ImportsPage /> },
        Route::Scrapers => html! { <ScrapersPage /> },
        Route::ScraperAdd => html! { <ScraperFormPage /> },
        Route::ScraperEdit { id } => html! { <ScraperFormPage key={id} id={Some(id.clone())} /> },
        Route::Profile => html! { <ProfilePage /> },
        Route::Settings => html! { <SettingsPage /> },
        Route::AdminDashboard => html! { <AdminDashboardPage /> },
        Route::AdminUsers => html! { <AdminUsersPage /> },
        Route::AdminUserAdd => html! { <AdminUserFormPage /> },
        Route::AdminUserEdit { id } => {
            html! { <AdminUserFormPage key={id} id={Some(id.clone())} /> }
        }
        Route::AdminConfiguration => html! { <AdminConfigurationPage /> },
        Route::AdminErrors => html! { <AdminErrorsPage /> },
        Route::AdminErrorDetail { id } => {
            html! { <AdminErrorDetailPage key={id} id={id.clone()} /> }
        }
        Route::SharedProfile { username } | Route::SharedCollections { username } => {
            html! { <SharedProfilePage key={username} username={username.clone()} /> }
        }
        Route::SharedCollectionDetail { username, id } => {
            html! { <SharedCollectionDetailPage key={id} {username} id={id.clone()} /> }
        }
        Route::SharedCollectionItems { username, id } => {
            html! { <SharedCollectionItemsPage key={id} {username} id={id.clone()} /> }
        }
        Route::SharedItemDetail { username, id } => {
            html! { <SharedItemDetailPage key={id} {username} id={id.clone()} /> }
        }
        Route::SharedTags { username } => {
            html! { <SharedTagsPage key={username} username={username.clone()} /> }
        }
        Route::SharedTagDetail { username, id } => {
            html! { <SharedTagDetailPage key={id} {username} id={id.clone()} /> }
        }
        Route::SharedTagItemDetail {
            username,
            tag_id,
            item_id,
        } => {
            html! { <SharedTagItemDetailPage key={item_id} {username} {tag_id} item_id={item_id.clone()} /> }
        }
        Route::SharedWishlists { username } => {
            html! { <SharedWishlistsPage key={username} username={username.clone()} /> }
        }
        Route::SharedWishlistDetail { username, id } => {
            html! { <SharedWishlistDetailPage key={id} {username} id={id.clone()} /> }
        }
        Route::SharedAlbums { username } => {
            html! { <SharedAlbumsPage key={username} username={username.clone()} /> }
        }
        Route::SharedAlbumDetail { username, id } => {
            html! { <SharedAlbumDetailPage key={id} {username} id={id.clone()} /> }
        }
        Route::SharedSignatures { username } => {
            html! { <SharedSignaturesPage key={username} username={username.clone()} /> }
        }
        Route::SharedSearch { username } => html! { <SharedSearchPage {username} /> },
        Route::SharedStatistics { username } => {
            html! { <SharedStatisticsPage key={username} username={username.clone()} /> }
        }
        Route::NotFound => html! { <HomeRedirect /> },
    }
}

#[function_component(App)]
pub fn app() -> Html {
    html! {
        <BrowserRouter>
            <AuthProvider>
                <BrandingProvider>
                    <ToastProvider>
                        <Switch<Route> render={switch} />
                    </ToastProvider>
                </BrandingProvider>
            </AuthProvider>
        </BrowserRouter>
    }
}
