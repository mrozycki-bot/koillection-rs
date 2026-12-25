use koillection_shared::{ItemLinkDto, ItemNeighboursDto};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct ItemLinksProps {
    pub neighbours: ItemNeighboursDto,
    /// The page of the item with this id.
    pub route: Callback<String, Route>,
}

/// Links to the previous and the next item. CSS shortens the names, so that screen readers get all
/// of them.
#[function_component(ItemLinks)]
pub fn item_links(props: &ItemLinksProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let ItemNeighboursDto { previous, next } = &props.neighbours;
    if previous.is_none() && next.is_none() {
        return Html::default();
    }

    // `Link` has no `rel` and no `title`
    let view = |item: &ItemLinkDto, rel: &'static str, label: &str, content: Html| {
        let route = props.route.emit(item.id.clone());
        let href = route.to_path();
        let navigator = navigator.clone();
        let onclick = Callback::from(move |e: MouseEvent| {
            if e.meta_key() || e.ctrl_key() || e.shift_key() || e.alt_key() {
                return;
            }
            e.prevent_default();
            navigator.push(&route);
        });
        html! {
            <a
                {href}
                {rel}
                {onclick}
                class="btn btn-secondary btn-sm"
                title={item.name.clone()}
                aria-label={format!("{label}: {}", item.name)}
            >
                { content }
            </a>
        }
    };
    let name = |item: &ItemLinkDto| html! { <span class="item-links-name">{ &item.name }</span> };

    html! {
        <nav class="item-links" aria-label="Previous and next item" data-testid="item-links">
            if let Some(item) = previous {
                { view(item, "prev", "Previous item", html! { <>{"‹"}{ name(item) }</> }) }
            }
            if let Some(item) = next {
                { view(item, "next", "Next item", html! { <>{ name(item) }{"›"}</> }) }
            }
        </nav>
    }
}
