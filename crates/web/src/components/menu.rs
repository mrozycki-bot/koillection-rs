use gloo_events::{EventListener, EventListenerOptions};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, KeyboardEvent, Node};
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
    /// Stays open when an entry is clicked, for several choices at once.
    #[prop_or_default]
    pub stays_open: bool,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

/// A button that opens a list of actions. Escape and a click elsewhere close it.
#[function_component(Menu)]
pub fn menu(props: &MenuProps) -> Html {
    let open = use_state_eq(|| false);
    let menu_ref = use_node_ref();
    let button_ref = use_node_ref();
    let list_ref = use_node_ref();

    {
        let button_ref = button_ref.clone();
        let list_ref = list_ref.clone();
        let from_left = props.from_left;
        use_effect_with(*open, move |is_open| {
            let listeners = is_open.then(|| {
                let place = move || {
                    let button = button_ref.cast::<Element>();
                    if let Some((button, list)) = button.zip(list_ref.cast::<Element>()) {
                        place_list(&button, &list, from_left);
                    }
                };
                place();
                let window = gloo_utils::window();
                // Boxes that scroll send events that only the capture phase sees
                let capture = EventListenerOptions::run_in_capture_phase();
                let on_scroll = place.clone();
                [
                    EventListener::new_with_options(&window, "scroll", capture, move |_| {
                        on_scroll();
                    }),
                    EventListener::new(&window, "resize", move |_| place()),
                ]
            });
            move || drop(listeners)
        });
    }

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
        let button_ref = button_ref.clone();
        Callback::from(move |_: MouseEvent| {
            open.set(false);
            // A dialog that opens now gives the focus back to the button, not to the gone entry
            if let Some(button) = button_ref.cast::<HtmlElement>() {
                let _ = button.focus();
            }
        })
    };

    html! {
        <div
            ref={menu_ref}
            class={classes!("menu", props.plain.then_some("plain"))}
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
                <div
                    ref={list_ref}
                    class="menu-list"
                    onclick={(!props.stays_open).then_some(close)}
                >{ props.children.clone() }</div>
            }
        </div>
    }
}

/// Puts the list below its button, or above if there is more room. It is fixed to the window, so
/// that a box that scrolls does not cut it off, and never reaches over an edge.
fn place_list(button: &Element, list: &Element, from_left: bool) {
    const EDGE: f64 = 12.0;
    const GAP: f64 = 6.0;
    let Some(root) = gloo_utils::document().document_element() else {
        return;
    };
    let (window_width, window_height) = (
        f64::from(root.client_width()),
        f64::from(root.client_height()),
    );
    let button = button.get_bounding_client_rect();
    let width = list.get_bounding_client_rect().width();
    let height = f64::from(list.scroll_height());

    let left = if from_left {
        button.left()
    } else {
        button.right() - width
    };
    let left = left.min(window_width - EDGE - width).max(EDGE);
    let below = window_height - EDGE - button.bottom() - GAP;
    let above = button.top() - GAP - EDGE;
    let (top, room) = if height <= below || below >= above {
        (button.bottom() + GAP, below)
    } else {
        (button.top() - GAP - height.min(above), above)
    };
    let style = format!("left: {left}px; top: {top}px; max-height: {room}px");
    let _ = list.set_attribute("style", &style);
}
