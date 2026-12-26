use koillection_shared::ItemDto;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::form_state::{use_load, use_page_open};
use crate::components::layout::AppLayout;
use crate::components::lend_dialog::LoanForm;
use crate::components::page_head::PageHead;
use crate::navigation::Crumb;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct LoanFormPageProps {
    pub item_id: String,
}

/// The form with an address of its own. Other pages show it in a dialog.
#[function_component(LoanFormPage)]
pub fn loan_form_page(props: &LoanFormPageProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let loader = {
        let id = props.item_id.clone();
        // The name is only shown, so lending works without it
        use_load(move || {
            let id = id.clone();
            async move { Ok(api::fetch_item(&id).await.ok()) }
        })
    };
    let item: Option<&ItemDto> = loader.ready().and_then(|item| item.as_ref().as_ref());
    let title = item.map_or("Lend item".to_string(), |item| {
        format!("Lend {}", item.name)
    });
    let item_route = Route::ItemDetail {
        id: props.item_id.clone(),
    };
    let crumbs = item.map(|item| {
        vec![
            Crumb::page("nav.collections", Route::Collections),
            Crumb::entry(item.name.clone(), item_route.clone()),
        ]
    });
    let go_to = |route: Route| {
        let navigator = navigator.clone();
        let page_open = page_open.clone();
        Callback::from(move |()| {
            if page_open.get() {
                navigator.push(&route);
            }
        })
    };

    html! {
        <AppLayout title={title.clone()} {crumbs}>
            { loader.view(|item| html! {
                <>
                    <PageHead {title} />
                    <LoanForm
                        item_id={props.item_id.clone()}
                        item_name={item.as_ref().as_ref().map(|item| item.name.clone()).unwrap_or_default()}
                        on_saved={go_to(Route::Loans)}
                        on_cancel={go_to(item_route)}
                    />
                </>
            }) }
        </AppLayout>
    }
}
