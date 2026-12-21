use yew::prelude::*;
use yew_router::prelude::*;

use crate::auth::{AuthContext, AuthProvider};
use crate::pages::batch_tagging::BatchTaggingPage;
use crate::pages::choice_list_form::ChoiceListFormPage;
use crate::pages::choice_lists::ChoiceListsPage;
use crate::pages::collection_detail::CollectionDetailPage;
use crate::pages::collection_form::CollectionFormPage;
use crate::pages::collections::CollectionsPage;
use crate::pages::first_connection::FirstConnectionPage;
use crate::pages::item_detail::ItemDetailPage;
use crate::pages::item_form::ItemFormPage;
use crate::pages::login::LoginPage;
use crate::pages::signatures::SignaturesPage;
use crate::pages::tag_categories::TagCategoriesPage;
use crate::pages::tag_category_form::TagCategoryFormPage;
use crate::pages::tag_detail::TagDetailPage;
use crate::pages::tag_form::TagFormPage;
use crate::pages::tags::TagsPage;
use crate::pages::template_form::TemplateFormPage;
use crate::pages::templates::TemplatesPage;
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
