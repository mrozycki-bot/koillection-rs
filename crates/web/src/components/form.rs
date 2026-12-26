//! A form that shows at its fields what is missing.

use std::collections::BTreeMap;

use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, HtmlInputElement};
use yew::prelude::*;

use super::icon::Icon;
use super::states::{Message, MessageKind};

/// What is wrong with the fields of the [`Form`] around, by the id of the control.
#[derive(Clone, Default, PartialEq)]
pub struct FieldErrors(BTreeMap<String, AttrValue>);

impl FieldErrors {
    pub fn get(&self, id: &str) -> Option<&AttrValue> {
        self.0.get(id)
    }

    /// `aria-invalid` for the control with this id.
    pub fn invalid(&self, id: &str) -> Option<&'static str> {
        self.get(id).map(|_| "true")
    }

    /// `aria-describedby` for the control with this id: its error, if there is one, and the elements
    /// with the ids `others`.
    pub fn described_by(&self, id: &str, others: &[String]) -> Option<String> {
        let error = self.get(id).map(|_| format!("{id}-error"));
        let ids: Vec<_> = error.iter().chain(others).map(String::as_str).collect();
        (!ids.is_empty()).then(|| ids.join(" "))
    }

    /// The message below the control, see [`Self::described_by`].
    pub fn view(&self, id: &str) -> Html {
        view_field_error(id, self.get(id))
    }
}

pub fn view_field_error(id: &str, error: Option<&AttrValue>) -> Html {
    match error {
        Some(error) => html! {
            <p class="err" id={format!("{id}-error")}>{ Icon::Warning }{ error }</p>
        },
        None => Html::default(),
    }
}

/// The errors of the form around, none outside of a [`Form`].
#[hook]
pub fn use_field_errors() -> FieldErrors {
    use_context().unwrap_or_default()
}

#[derive(Properties, PartialEq)]
pub struct FormProps {
    /// Runs only when all fields are valid.
    pub onsubmit: Callback<()>,
    pub children: Html,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

/// Checks the rules of its fields, such as `required`, like the browser does. Instead of a bubble at
/// one field, all errors stay at their fields, and the page goes to the first one.
#[function_component(Form)]
pub fn form(props: &FormProps) -> Html {
    let form_ref = use_node_ref();
    let errors = use_state(FieldErrors::default);

    let onsubmit = {
        let form_ref = form_ref.clone();
        let errors = errors.clone();
        let onsubmit = props.onsubmit.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let invalid = form_ref
                .cast::<HtmlElement>()
                .map(|form| invalid_controls(&form))
                .unwrap_or_default();
            let messages = invalid
                .iter()
                .map(|control| (control.id(), message(control)));
            errors.set(FieldErrors(messages.collect()));
            match invalid.first() {
                Some(first) => {
                    let _ = first.focus();
                }
                None => onsubmit.emit(()),
            }
        })
    };
    // Someone who corrects a field does not need to read its error any more
    let oninput = {
        let errors = errors.clone();
        Callback::from(move |e: InputEvent| {
            let id = e.target_unchecked_into::<HtmlElement>().id();
            if errors.get(&id).is_some() {
                let mut left = (*errors).clone();
                left.0.remove(&id);
                errors.set(left);
            }
        })
    };

    html! {
        <ContextProvider<FieldErrors> context={(*errors).clone()}>
            <form
                ref={form_ref}
                class="form"
                novalidate=true
                {onsubmit}
                {oninput}
                data-testid={props.test_id.clone()}
            >
                { props.children.clone() }
            </form>
        </ContextProvider<FieldErrors>>
    }
}

/// Selects and text areas are here too. They have the same functions as inputs.
fn invalid_controls(form: &HtmlElement) -> Vec<HtmlInputElement> {
    let Ok(found) = form.query_selector_all(":is(input, select, textarea):invalid") else {
        return Vec::new();
    };
    (0..found.length())
        .filter_map(|n| found.get(n))
        .map(JsCast::unchecked_into)
        .collect()
}

fn message(control: &HtmlInputElement) -> AttrValue {
    if control.value().is_empty() && control.required() {
        "Fill in this field.".into()
    } else {
        control.validation_message().unwrap_or_default().into()
    }
}

#[derive(Properties, PartialEq)]
pub struct SaveErrorProps {
    pub text: AttrValue,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

/// Why saving failed. The page goes to it, because the buttons can be far below.
#[function_component(SaveError)]
pub fn save_error(props: &SaveErrorProps) -> Html {
    let place = use_node_ref();
    {
        let place = place.clone();
        use_effect_with(props.text.clone(), move |_| {
            if let Some(place) = place.cast::<HtmlElement>() {
                let _ = place.focus();
            }
        });
    }
    html! {
        <div ref={place} class="save-error" tabindex="-1">
            <Message kind={MessageKind::Error} test_id={props.test_id.clone()}>
                { &props.text }
            </Message>
        </div>
    }
}
