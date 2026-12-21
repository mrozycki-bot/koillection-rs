use yew::prelude::*;

use crate::components::layout::AppLayout;

#[function_component(CollectionsPage)]
pub fn collections_page() -> Html {
    html! {
        <AppLayout title="Collections">
            <div class="card" data-testid="collections-dashboard">
                <h2>{"Collections"}</h2>
                <p>{"Welcome to Koillection. Your collections will appear here."}</p>
            </div>
        </AppLayout>
    }
}
