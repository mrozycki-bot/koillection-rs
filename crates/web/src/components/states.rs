//! What a page shows instead of its content, and messages above it.

use yew::prelude::*;

use super::button::Button;
use super::icon::Icon;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MessageKind {
    Info,
    Ok,
    Warning,
    Error,
}

#[derive(Properties, PartialEq)]
pub struct MessageProps {
    pub kind: MessageKind,
    /// Bold line above the text.
    #[prop_or_default]
    pub title: Option<AttrValue>,
    /// Instead of the usual one of its kind.
    #[prop_or_default]
    pub icon: Option<Icon>,
    pub children: Html,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

/// A message that stays on the page. Screen readers read errors at once, others when they are idle.
#[function_component(Message)]
pub fn message(props: &MessageProps) -> Html {
    let (class, icon) = match props.kind {
        MessageKind::Info => (None, Icon::Info),
        MessageKind::Ok => (Some("ok"), Icon::Check),
        MessageKind::Warning => (Some("warn"), Icon::Warning),
        MessageKind::Error => (Some("bad"), Icon::Warning),
    };
    let role = if props.kind == MessageKind::Error {
        "alert"
    } else {
        "status"
    };
    html! {
        <div class={classes!("msg", class)} {role} data-testid={props.test_id.clone()}>
            { props.icon.unwrap_or(icon) }
            <div>
                if let Some(ref title) = props.title {
                    <b>{ title }</b>
                }
                { props.children.clone() }
            </div>
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct LoadErrorProps {
    /// A sentence with what failed and why.
    pub text: AttrValue,
    #[prop_or_default]
    pub on_retry: Option<Callback<()>>,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
    #[prop_or_default]
    pub retry_test_id: Option<AttrValue>,
}

/// Content that could not be loaded, with a button to try again.
#[function_component(LoadError)]
pub fn load_error(props: &LoadErrorProps) -> Html {
    html! {
        <Message kind={MessageKind::Error} test_id={props.test_id.clone()}>
            <p>{ &props.text }</p>
            if let Some(ref on_retry) = props.on_retry {
                <div class="act">
                    <Button
                        icon={Icon::Reload}
                        onclick={on_retry.reform(|_: MouseEvent| ())}
                        test_id={props.retry_test_id.clone()}
                    >
                        {"Try again"}
                    </Button>
                </div>
            }
        </Message>
    }
}

#[derive(Properties, PartialEq)]
pub struct EmptyProps {
    /// A short sentence such as `No tags yet.`
    pub title: AttrValue,
    /// What to do about it.
    #[prop_or_default]
    pub text: Option<AttrValue>,
    /// Usually a button that adds the first entry.
    #[prop_or_default]
    pub children: Html,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

#[function_component(Empty)]
pub fn empty(props: &EmptyProps) -> Html {
    html! {
        <div class="empty" data-testid={props.test_id.clone()}>
            <svg viewBox="0 0 120 80" aria-hidden="true">
                <path fill="#4fa99d" d="M10 30h100v42H10z" />
                <path fill="#2c7f74" d="M10 30l12-18h76l12 18z" />
                <path fill="#fff" d="M44 42h32v12H44z" />
                <path fill="#ff7a6b" d="M52 47h16v3H52z" />
            </svg>
            <p class="empty-title">{ &props.title }</p>
            if let Some(ref text) = props.text {
                <p>{ text }</p>
            }
            if props.children != Html::default() {
                <div class="act">{ props.children.clone() }</div>
            }
        </div>
    }
}

/// The outline of the content that is loading.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Outline {
    Grid,
    Table,
    /// A picture with fields next to it.
    Item,
    Form,
}

#[derive(Properties, PartialEq)]
pub struct SkeletonProps {
    pub outline: Outline,
    /// For screen readers, e.g. `Loading tags...`
    #[prop_or(AttrValue::Static("Loading..."))]
    pub label: AttrValue,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

#[function_component(Skeleton)]
pub fn skeleton(props: &SkeletonProps) -> Html {
    let bars = |count: usize, class: &'static str| {
        std::iter::repeat_with(move || html! { <span class={classes!("sk", class)} /> })
            .take(count)
            .collect::<Html>()
    };
    let (class, shapes) = match props.outline {
        Outline::Grid => (
            "sk-grid",
            std::iter::repeat_with(|| {
                html! { <span>{ bars(1, "sk-round") }{ bars(1, "sk-name") }</span> }
            })
            .take(8)
            .collect(),
        ),
        Outline::Table => ("sk-rows", bars(8, "sk-row")),
        Outline::Item => (
            "sk-item",
            html! { <>{ bars(1, "sk-picture") }<span class="sk-rows">{ bars(8, "sk-line") }</span></> },
        ),
        Outline::Form => ("sk-rows", bars(6, "sk-field")),
    };
    html! {
        <div data-testid={props.test_id.clone()}>
            <span class="sr" role="status">{ &props.label }</span>
            <div {class} aria-hidden="true">{ shapes }</div>
        </div>
    }
}
