//! Parts of the rows in forms, for fields of items, of templates and of scrapers.

use gloo_timers::callback::Timeout;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;

use super::form::use_field_errors;
use super::icon::Icon;

/// Call the result before the user adds a row. Then the control `id` of that row gets the focus,
/// so that it can be filled in at once. `last` is the key of the last row.
#[hook]
pub fn use_fill_added(last: Option<u32>, id: impl Fn(u32) -> String + 'static) -> Callback<()> {
    let is_added = use_mut_ref(|| false);
    {
        let is_added = is_added.clone();
        use_effect_with(last, move |last| {
            if let Some(key) = last.filter(|_| is_added.take()) {
                let control = gloo_utils::document().get_element_by_id(&id(key));
                focus(control);
            }
        });
    }
    Callback::from(move |()| {
        is_added.replace(true);
    })
}

fn focus(element: Option<Element>) {
    if let Some(element) = element.and_then(|element| element.dyn_into::<HtmlElement>().ok()) {
        let _ = element.focus();
    }
}

/// Moving a row takes the focus from the button, so that it could be pressed only once.
fn keep_focus(e: &MouseEvent) {
    let button = e.target_dyn_into::<Element>();
    let button = button.and_then(|target| target.closest("button").ok().flatten());
    Timeout::new(0, move || focus(button)).forget();
}

/// Moves a row up or down. `None` where it cannot move.
#[derive(Clone, PartialEq)]
pub struct Move {
    pub onclick: Option<Callback<()>>,
    pub test_id: String,
}

/// The buttons that move the row `name`.
pub fn view_moves(name: &str, up: Move, down: Move) -> Html {
    let button = |direction: &str, icon: Icon, to: Move| {
        let disabled = to.onclick.is_none();
        let onclick = Callback::from(move |e: MouseEvent| {
            if let Some(ref onclick) = to.onclick {
                onclick.emit(());
                keep_focus(&e);
            }
        });
        html! {
            <button
                type="button"
                aria-label={format!("Move {name} {direction}")}
                {disabled}
                {onclick}
                data-testid={to.test_id}
            >
                { Html::from(icon) }
            </button>
        }
    };
    html! {
        <div class="mv">
            { button("up", Icon::Up, up) }
            { button("down", Icon::Down, down) }
        </div>
    }
}

/// The select for who can see the row `name`.
pub fn view_row_visibility(
    name: &str,
    value: &str,
    onchange: Callback<String>,
    test_id: String,
) -> Html {
    let options = [
        ("public", "Public"),
        ("internal", "Internal"),
        ("private", "Private"),
    ];
    html! {
        <select
            class="vs"
            aria-label={format!("Who can see {name}")}
            data-testid={test_id}
            value={value.to_string()}
            onchange={onchange.reform(|e: Event| {
                e.target_unchecked_into::<HtmlSelectElement>().value()
            })}
        >
            { for options.into_iter().map(|(option, label)| html! {
                <option value={option} selected={option == value}>{ label }</option>
            }) }
        </select>
    }
}

/// The button that removes the row `name`.
pub fn view_remove(name: &str, onclick: Callback<()>, test_id: String) -> Html {
    html! {
        <button
            type="button"
            class="btn ic"
            aria-label={format!("Remove {name}")}
            data-testid={test_id}
            onclick={onclick.reform(|_: MouseEvent| ())}
        >
            { Html::from(Icon::Delete) }
        </button>
    }
}

#[derive(Properties, PartialEq)]
pub struct RowInputProps {
    pub id: AttrValue,
    /// For screen readers, because a row shows no labels.
    pub label: AttrValue,
    pub value: AttrValue,
    pub oninput: Callback<String>,
    #[prop_or_default]
    pub required: bool,
    #[prop_or_default]
    pub placeholder: Option<AttrValue>,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

#[function_component(RowInput)]
pub fn row_input(props: &RowInputProps) -> Html {
    let errors = use_field_errors();
    html! {
        <div>
            <input
                id={props.id.clone()}
                type="text"
                required={props.required}
                placeholder={props.placeholder.clone()}
                aria-label={props.label.clone()}
                aria-invalid={errors.invalid(&props.id)}
                aria-describedby={errors.described_by(&props.id, &[])}
                data-testid={props.test_id.clone()}
                value={props.value.clone()}
                oninput={props.oninput.reform(|e: InputEvent| {
                    e.target_unchecked_into::<HtmlInputElement>().value()
                })}
            />
            { errors.view(&props.id) }
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct RowSelectProps {
    pub id: AttrValue,
    /// For screen readers, because a row shows no labels.
    pub label: AttrValue,
    pub value: AttrValue,
    pub onchange: Callback<String>,
    pub children: Html,
    #[prop_or_default]
    pub required: bool,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

#[function_component(RowSelect)]
pub fn row_select(props: &RowSelectProps) -> Html {
    let errors = use_field_errors();
    html! {
        <div>
            <select
                id={props.id.clone()}
                required={props.required}
                aria-label={props.label.clone()}
                aria-invalid={errors.invalid(&props.id)}
                aria-describedby={errors.described_by(&props.id, &[])}
                data-testid={props.test_id.clone()}
                value={props.value.clone()}
                onchange={props.onchange.reform(|e: Event| {
                    e.target_unchecked_into::<HtmlSelectElement>().value()
                })}
            >
                { props.children.clone() }
            </select>
            { errors.view(&props.id) }
        </div>
    }
}
