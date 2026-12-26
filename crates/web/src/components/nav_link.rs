use web_sys::{Element, ScrollIntoViewOptions, ScrollLogicalPosition};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct NavLinkProps {
    pub to: Route,
    pub children: Html,
    #[prop_or_default]
    pub class: Classes,
    /// Marks the page that is open, or the menu entry that it belongs to.
    #[prop_or_default]
    pub current: bool,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

/// A link of the navigation. Unlike the link of the router, it can say that it is the current one.
#[function_component(NavLink)]
pub fn nav_link(props: &NavLinkProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let onclick = {
        let to = props.to.clone();
        Callback::from(move |e: MouseEvent| {
            // These open a new tab or window
            if e.meta_key() || e.ctrl_key() || e.shift_key() || e.alt_key() {
                return;
            }
            e.prevent_default();
            navigator.push(&to);
        })
    };
    html! {
        <a
            href={props.to.to_path()}
            class={props.class.clone()}
            aria-current={props.current.then_some("page")}
            data-testid={props.test_id.clone()}
            {onclick}
        >
            { props.children.clone() }
        </a>
    }
}

/// Shows the current link of a row that is wider than a phone. `deps` is what the links depend on.
#[hook]
pub fn use_current_in_view<T>(nav: &NodeRef, deps: T)
where
    T: PartialEq + 'static,
{
    let nav = nav.clone();
    use_effect_with(deps, move |_| {
        let link = nav
            .cast::<Element>()
            .and_then(|nav| nav.query_selector("[aria-current]").ok().flatten());
        if let Some(link) = link {
            let options = ScrollIntoViewOptions::new();
            options.set_block(ScrollLogicalPosition::Nearest);
            options.set_inline(ScrollLogicalPosition::Center);
            link.scroll_into_view_with_scroll_into_view_options(&options);
        }
    });
}
