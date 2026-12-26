use yew::prelude::*;
use yew_router::prelude::*;

use super::icon::Icon;
use crate::router::Route;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum ButtonKind {
    /// The most important action of a page or dialog.
    Main,
    #[default]
    Plain,
    /// Looks like a link, for actions of little weight.
    Text,
    Delete,
}

fn button_classes(kind: ButtonKind, small: bool, icon_only: bool) -> Classes {
    classes!(
        "btn",
        match kind {
            ButtonKind::Main => Some("pri"),
            ButtonKind::Plain => None,
            ButtonKind::Text => Some("txt"),
            ButtonKind::Delete => Some("del"),
        },
        small.then_some("sm"),
        icon_only.then_some("ic"),
    )
}

fn view_label(icon: Option<Icon>, icon_only: bool, label: &Html) -> Html {
    html! {
        <>
            { for icon }
            if icon_only {
                <span class="sr">{ label.clone() }</span>
            } else {
                { label.clone() }
            }
        </>
    }
}

#[derive(Properties, PartialEq)]
pub struct ButtonProps {
    /// The label. It is needed with `icon_only` too, for screen readers.
    pub children: Html,
    #[prop_or_default]
    pub kind: ButtonKind,
    #[prop_or_default]
    pub icon: Option<Icon>,
    #[prop_or_default]
    pub icon_only: bool,
    #[prop_or_default]
    pub small: bool,
    /// Sends the form around the button.
    #[prop_or_default]
    pub submit: bool,
    /// The action is running: the button turns and cannot be pressed again.
    #[prop_or_default]
    pub busy: bool,
    #[prop_or_default]
    pub disabled: bool,
    #[prop_or_default]
    pub onclick: Callback<MouseEvent>,
    #[prop_or_default]
    pub node_ref: NodeRef,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

#[function_component(Button)]
pub fn button(props: &ButtonProps) -> Html {
    html! {
        <button
            ref={props.node_ref.clone()}
            type={if props.submit { "submit" } else { "button" }}
            class={button_classes(props.kind, props.small, props.icon_only)}
            disabled={props.disabled || props.busy}
            aria-busy={props.busy.then_some("true")}
            onclick={props.onclick.clone()}
            data-testid={props.test_id.clone()}
        >
            if props.busy {
                <span class="spin" aria-hidden="true" />
            }
            { view_label(props.icon.filter(|_| !props.busy), props.icon_only, &props.children) }
        </button>
    }
}

#[derive(Properties, PartialEq)]
pub struct LinkButtonProps {
    pub to: Route,
    pub children: Html,
    #[prop_or_default]
    pub kind: ButtonKind,
    #[prop_or_default]
    pub icon: Option<Icon>,
    /// Is on the label, because a router link takes no other attributes. A click on it still opens
    /// the link.
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

/// A link to another page that looks like a button.
#[function_component(LinkButton)]
pub fn link_button(props: &LinkButtonProps) -> Html {
    html! {
        <Link<Route> to={props.to.clone()} classes={button_classes(props.kind, false, false)}>
            { for props.icon }
            <span data-testid={props.test_id.clone()}>{ props.children.clone() }</span>
        </Link<Route>>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_follow_kind_and_size() {
        let classes = |kind, small, icon_only| button_classes(kind, small, icon_only).to_string();
        assert_eq!(classes(ButtonKind::Plain, false, false), "btn");
        assert_eq!(classes(ButtonKind::Main, false, false), "btn pri");
        assert_eq!(classes(ButtonKind::Delete, true, false), "btn del sm");
        assert_eq!(classes(ButtonKind::Text, false, true), "btn txt ic");
    }
}
