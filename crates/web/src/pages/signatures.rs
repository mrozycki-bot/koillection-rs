use koillection_shared::SignatureDto;
use yew::prelude::*;

use crate::api;
use crate::components::entry_grid::view_cover;
use crate::components::form_state::use_load;
use crate::components::layout::AppLayout;
use crate::components::name_filter::{use_name_filter, view_no_match};
use crate::components::nav_link::NavLink;
use crate::components::page_head::PageHead;
use crate::components::states::Empty;
use crate::logic::name_filter::filter_by_name;
use crate::router::Route;

#[function_component(SignaturesPage)]
pub fn signatures_page() -> Html {
    let loader = use_load(api::fetch_signatures);
    let filter = use_name_filter();

    html! {
        <AppLayout title="Signatures">
            <div data-testid="signatures-page">
                <PageHead title="Signatures" lead="Every signature you have added to an item.">
                    if loader.ready().is_some_and(|signatures| signatures.len() > 1) {
                        { filter.view("Filter signatures") }
                    }
                </PageHead>
                <section>
                    { loader.view(|signatures| {
                        let shown = filter_by_name(&signatures, |s| &s.item_name, filter.typed());
                        if signatures.is_empty() {
                            html! {
                                <Empty
                                    title="No signatures yet"
                                    text="Add a field of the type Signature to an item."
                                    test_id="signatures-empty"
                                />
                            }
                        } else if shown.is_empty() {
                            view_no_match()
                        } else {
                            view_signatures(&shown, |id| Route::ItemDetail { id })
                        }
                    }) }
                </section>
            </div>
        </AppLayout>
    }
}

/// `route` leads to the item with this id.
pub fn view_signatures(signatures: &[SignatureDto], route: impl Fn(String) -> Route) -> Html {
    html! {
        <div class="items signs" data-testid="signatures-grid">
            { for signatures.iter().map(|signature| {
                let image = signature.image_small_thumbnail.as_deref();
                html! {
                    <NavLink
                        key={signature.id.clone()}
                        to={route(signature.item_id.clone())}
                        test_id={format!("signature-card-{}", signature.id)}
                    >
                        { view_cover(
                            image.or(signature.image.as_deref()),
                            &signature.item_name,
                            None,
                        ) }
                        <b title={signature.item_name.clone()}>{ &signature.item_name }</b>
                        if let Some(ref label) = signature.label {
                            <small>{ label }</small>
                        }
                    </NavLink>
                }
            }) }
        </div>
    }
}
