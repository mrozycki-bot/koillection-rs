use gloo_events::{EventListener, EventListenerOptions};
use wasm_bindgen::JsCast;
use web_sys::{HtmlDialogElement, HtmlElement, KeyboardEvent};
use yew::prelude::*;

#[derive(Properties, PartialEq)]
pub struct DialogProps {
    /// Start of the ids inside: the title gets `{id}-title`.
    pub id: AttrValue,
    pub open: bool,
    pub title: AttrValue,
    /// Escape or a click outside. The dialog closes only when `open` changes.
    pub on_close: Callback<()>,
    /// Keeps the dialog open while something runs.
    #[prop_or_default]
    pub locked: bool,
    /// Gets the focus when the dialog opens, otherwise the first control does.
    #[prop_or_default]
    pub focus: Option<NodeRef>,
    /// Id of the text that explains the question.
    #[prop_or_default]
    pub describedby: Option<AttrValue>,
    #[prop_or_default]
    pub class: Classes,
    pub children: Html,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

/// A window above the page, on a phone at the lower edge. Its content exists only while it is open.
///
/// The browser keeps the focus inside, and gives it back to the element that had it before.
#[function_component(Dialog)]
pub fn dialog(props: &DialogProps) -> Html {
    let dialog_ref = use_node_ref();

    {
        let dialog_ref = dialog_ref.clone();
        let focus = props.focus.clone();
        use_effect_with(props.open, move |open| {
            let Some(dialog) = dialog_ref.cast::<HtmlDialogElement>() else {
                return;
            };
            if !open {
                // Closing, unlike removing the element, gives the focus back to the button.
                dialog.close();
            } else if !dialog.open() {
                let _ = dialog.show_modal();
                if let Some(first) = focus.and_then(|focus| focus.cast::<HtmlElement>()) {
                    let _ = first.focus();
                }
            }
        });
    }

    // Without this, a repeated Escape closes the dialog for a moment, and clicks reach the page.
    // The focus can be outside, because its button is disabled now.
    use_effect_with(props.open && props.locked, |locked| {
        let listener = locked.then(|| {
            let document = gloo_utils::document();
            let options = EventListenerOptions::enable_prevent_default();
            EventListener::new_with_options(&document, "keydown", options, |event| {
                let key = event.dyn_ref::<KeyboardEvent>().map(KeyboardEvent::key);
                if key.as_deref() == Some("Escape") {
                    event.prevent_default();
                }
            })
        });
        move || drop(listener)
    });

    let on_escape = {
        let on_close = props.on_close.clone();
        let locked = props.locked;
        Callback::from(move |e: Event| {
            e.prevent_default();
            if !locked {
                on_close.emit(());
            }
        })
    };

    // Browsers may close the dialog on a repeated Escape even if `cancel` was prevented.
    let on_closed = {
        let on_close = props.on_close.clone();
        let (open, locked) = (props.open, props.locked);
        let dialog_ref = dialog_ref.clone();
        Callback::from(move |_: Event| {
            let Some(dialog) = dialog_ref.cast::<HtmlDialogElement>() else {
                return;
            };
            if !open || dialog.open() {
                return;
            }
            if locked {
                let _ = dialog.show_modal();
            } else {
                on_close.emit(());
            }
        })
    };

    // The content fills the whole dialog, so only clicks outside have the dialog as their target.
    let on_click = {
        let on_close = props.on_close.clone();
        let locked = props.locked;
        Callback::from(move |e: MouseEvent| {
            let outside = e.target_dyn_into::<HtmlDialogElement>().is_some();
            if outside && !locked && !is_repeated_click(&e) {
                on_close.emit(());
            }
        })
    };

    let title_id = format!("{}-title", props.id);
    html! {
        <dialog
            ref={dialog_ref}
            class={classes!("dlg", props.class.clone())}
            aria-labelledby={title_id.clone()}
            aria-describedby={props.describedby.clone()}
            data-testid={props.test_id.clone()}
            oncancel={on_escape}
            onclose={on_closed}
            onclick={on_click}
        >
            if props.open {
                <div class="dlg-body">
                    <h2 id={title_id}>{ &props.title }</h2>
                    { props.children.clone() }
                </div>
            }
        </dialog>
    }
}

/// True for the second click of a double click, for example on the button that opened the dialog.
pub fn is_repeated_click(e: &MouseEvent) -> bool {
    e.detail() > 1
}
