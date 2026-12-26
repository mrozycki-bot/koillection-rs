use yew::prelude::*;

use super::icon::Icon;
use super::nav_link::{use_current_in_view, NavLink};
use crate::router::Route;

#[derive(Clone, PartialEq)]
pub struct Tab {
    pub to: Route,
    pub label: &'static str,
    pub test_id: &'static str,
}

#[derive(Properties, PartialEq)]
pub struct TabsProps {
    /// Names the group of pages for screen readers.
    pub label: AttrValue,
    pub tabs: Vec<Tab>,
    pub current: Route,
    #[prop_or_default]
    pub test_id: Option<&'static str>,
}

/// Links between pages that belong together.
#[function_component(Tabs)]
pub fn tabs(props: &TabsProps) -> Html {
    let nav_ref = use_node_ref();
    use_current_in_view(&nav_ref, props.current.clone());
    html! {
        <nav ref={nav_ref} class="tabs" aria-label={props.label.clone()} data-testid={props.test_id}>
            { for props.tabs.iter().map(|tab| html! {
                <NavLink
                    to={tab.to.clone()}
                    class={classes!((tab.to == props.current).then_some("on"))}
                    current={tab.to == props.current}
                    test_id={tab.test_id}
                >
                    { tab.label }
                </NavLink>
            }) }
        </nav>
    }
}

#[derive(Clone, PartialEq)]
pub struct Choice<T> {
    pub value: T,
    pub label: &'static str,
    /// Shown instead of the label, which screen readers still read.
    pub icon: Option<Icon>,
    pub test_id: Option<&'static str>,
}

#[derive(Properties, PartialEq)]
pub struct SwitchProps<T: Clone + PartialEq + 'static> {
    pub label: AttrValue,
    pub choices: Vec<Choice<T>>,
    pub value: T,
    pub onchange: Callback<T>,
}

/// Buttons of which exactly one is pressed, such as grid or list.
#[function_component(Switch)]
pub fn switch<T: Clone + PartialEq + 'static>(props: &SwitchProps<T>) -> Html {
    html! {
        <div class="seg" role="group" aria-label={props.label.clone()}>
            { for props.choices.iter().map(|choice| {
                let value = choice.value.clone();
                html! {
                    <button
                        type="button"
                        aria-pressed={if choice.value == props.value { "true" } else { "false" }}
                        onclick={props.onchange.reform(move |_: MouseEvent| value.clone())}
                        data-testid={choice.test_id}
                    >
                        if let Some(icon) = choice.icon {
                            { icon }
                            <span class="sr">{ choice.label }</span>
                        } else {
                            { choice.label }
                        }
                    </button>
                }
            }) }
        </div>
    }
}
