use gloo_events::EventListener;
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, KeyboardEvent, Node};
use yew::prelude::*;

#[derive(Properties, PartialEq)]
pub struct MenuProps {
    /// What the button shows. An icon alone also needs a text with the class `sr`.
    pub label: Html,
    /// Links and buttons; `<hr />` separates groups. The menu closes when one is chosen.
    pub children: Html,
    /// No border around the button.
    #[prop_or_default]
    pub plain: bool,
    /// Opens towards the right, for a button at the left edge.
    #[prop_or_default]
    pub from_left: bool,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

/// A button that opens a list of actions. Escape and a click elsewhere close it.
#[function_component(Menu)]
pub fn menu(props: &MenuProps) -> Html {
    let open = use_state_eq(|| false);
    let menu_ref = use_node_ref();
    let button_ref = use_node_ref();

    {
        let open = open.clone();
        let menu_ref = menu_ref.clone();
        let button_ref = button_ref.clone();
        use_effect_with(*open, move |is_open| {
            let listeners = is_open.then(|| {
                let document = gloo_utils::document();
                let inside = move |event: &Event| {
                    let target = event.target().and_then(|t| t.dyn_into::<Node>().ok());
                    menu_ref
                        .cast::<Node>()
                        .is_some_and(|menu| menu.contains(target.as_ref()))
                };
                let on_leave = {
                    let open = open.clone();
                    let inside = inside.clone();
                    move |event: &Event| {
                        if !inside(event) {
                            open.set(false);
                        }
                    }
                };
                let on_key = move |event: &Event| {
                    let key = event.dyn_ref::<KeyboardEvent>().map(KeyboardEvent::key);
                    if key.as_deref() != Some("Escape") {
                        return;
                    }
                    open.set(false);
                    if let Some(button) = button_ref.cast::<HtmlElement>().filter(|_| inside(event))
                    {
                        let _ = button.focus();
                    }
                };
                [
                    EventListener::new(&document, "click", on_leave.clone()),
                    EventListener::new(&document, "focusin", on_leave),
                    EventListener::new(&document, "keydown", on_key),
                ]
            });
            move || drop(listeners)
        });
    }

    let toggle = {
        let open = open.clone();
        Callback::from(move |_: MouseEvent| open.set(!*open))
    };
    let close = {
        let open = open.clone();
        Callback::from(move |_: MouseEvent| open.set(false))
    };

    html! {
        <div
            ref={menu_ref}
            class={classes!(
                "menu",
                props.plain.then_some("plain"),
                props.from_left.then_some("l"),
            )}
        >
            <button
                ref={button_ref}
                type="button"
                class="menu-button"
                aria-expanded={if *open { "true" } else { "false" }}
                onclick={toggle}
                data-testid={props.test_id.clone()}
            >
                { props.label.clone() }
            </button>
            if *open {
                <div class="menu-list" onclick={close}>{ props.children.clone() }</div>
            }
        </div>
    }
}
