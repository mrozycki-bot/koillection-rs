//! Fields of forms, with label, help and error connected for screen readers.

use web_sys::{HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;

use super::button::Button;
use super::form::{use_field_errors, view_field_error};
use super::marks::{view_status, StatusKind};

/// The rule of the server for new passwords.
pub const PASSWORD_RULE: &str = "At least 8 characters, with a letter and a number or symbol. An underscore does not count, and the first character must not be a dot.";

/// Ids of the help and the error of the field `id`, for `aria-describedby`.
fn described_by(id: &str, help: bool, error: bool) -> Option<String> {
    match (error, help) {
        (true, true) => Some(format!("{id}-error {id}-help")),
        (true, false) => Some(format!("{id}-error")),
        (false, true) => Some(format!("{id}-help")),
        (false, false) => None,
    }
}

/// Whether the field shows an error, its own or one of the form around.
#[hook]
fn use_has_error(id: &str, own: Option<&AttrValue>) -> bool {
    let errors = use_field_errors();
    own.is_some() || errors.get(id).is_some()
}

#[derive(Properties, PartialEq)]
pub struct FieldProps {
    /// Id of the control inside.
    pub id: AttrValue,
    pub label: AttrValue,
    /// Marks the field as optional next to its label.
    #[prop_or_default]
    pub optional: bool,
    #[prop_or_default]
    pub help: Option<AttrValue>,
    #[prop_or_default]
    pub error: Option<AttrValue>,
    pub children: Html,
}

/// The frame of a field. [`TextField`] and [`SelectField`] already contain it.
#[function_component(Field)]
pub fn field(props: &FieldProps) -> Html {
    let id = &props.id;
    let errors = use_field_errors();
    let error = props.error.as_ref().or(errors.get(id));
    html! {
        <div class="f">
            <div class="lb">
                <label for={id.clone()}>{ &props.label }</label>
                if props.optional {
                    <em>{" optional"}</em>
                }
            </div>
            { props.children.clone() }
            { view_field_error(id, error) }
            if let Some(ref help) = props.help {
                <p class="help" id={format!("{id}-help")}>{ help }</p>
            }
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct TextFieldProps {
    pub id: AttrValue,
    pub label: AttrValue,
    pub value: AttrValue,
    pub oninput: Callback<String>,
    /// Type of the `<input>`, `textarea` for several lines.
    #[prop_or(AttrValue::Static("text"))]
    pub kind: AttrValue,
    #[prop_or_default]
    pub required: bool,
    #[prop_or_default]
    pub optional: bool,
    /// Smallest number, for the kind `number`.
    #[prop_or_default]
    pub min: Option<AttrValue>,
    #[prop_or_default]
    pub max: Option<AttrValue>,
    #[prop_or_default]
    pub placeholder: Option<AttrValue>,
    #[prop_or_default]
    pub autocomplete: Option<AttrValue>,
    /// Keeps the text as it is typed. The keyboards of phones otherwise start it with a capital
    /// letter and correct it, which gives a wrong username.
    #[prop_or_default]
    pub verbatim: bool,
    #[prop_or_default]
    pub help: Option<AttrValue>,
    #[prop_or_default]
    pub error: Option<AttrValue>,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

#[function_component(TextField)]
pub fn text_field(props: &TextFieldProps) -> Html {
    let has_error = use_has_error(&props.id, props.error.as_ref());
    let describedby = described_by(&props.id, props.help.is_some(), has_error);
    let invalid = has_error.then_some("true");
    let control = if props.kind == "textarea" {
        html! {
            <textarea
                id={props.id.clone()}
                required={props.required}
                placeholder={props.placeholder.clone()}
                aria-describedby={describedby}
                aria-invalid={invalid}
                data-testid={props.test_id.clone()}
                value={props.value.clone()}
                oninput={props.oninput.reform(|e: InputEvent| {
                    e.target_unchecked_into::<HtmlTextAreaElement>().value()
                })}
            />
        }
    } else {
        html! {
            <input
                id={props.id.clone()}
                type={props.kind.clone()}
                min={props.min.clone()}
                max={props.max.clone()}
                required={props.required}
                placeholder={props.placeholder.clone()}
                autocomplete={props.autocomplete.clone()}
                autocapitalize={props.verbatim.then_some("none")}
                autocorrect={props.verbatim.then_some("off")}
                spellcheck={props.verbatim.then_some("false")}
                aria-describedby={describedby}
                aria-invalid={invalid}
                data-testid={props.test_id.clone()}
                value={props.value.clone()}
                oninput={props.oninput.reform(|e: InputEvent| {
                    e.target_unchecked_into::<HtmlInputElement>().value()
                })}
            />
        }
    };
    html! {
        <Field
            id={props.id.clone()}
            label={props.label.clone()}
            optional={props.optional}
            help={props.help.clone()}
            error={props.error.clone()}
        >
            { control }
        </Field>
    }
}

#[derive(Properties, PartialEq)]
pub struct SelectFieldProps {
    pub id: AttrValue,
    pub label: AttrValue,
    pub value: AttrValue,
    pub onchange: Callback<String>,
    /// The `<option>` elements. The current one needs `selected`, because the browser ignores a
    /// value that is set before its options exist.
    pub children: Html,
    #[prop_or_default]
    pub required: bool,
    #[prop_or_default]
    pub optional: bool,
    #[prop_or_default]
    pub help: Option<AttrValue>,
    #[prop_or_default]
    pub error: Option<AttrValue>,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

#[function_component(SelectField)]
pub fn select_field(props: &SelectFieldProps) -> Html {
    let has_error = use_has_error(&props.id, props.error.as_ref());
    html! {
        <Field
            id={props.id.clone()}
            label={props.label.clone()}
            optional={props.optional}
            help={props.help.clone()}
            error={props.error.clone()}
        >
            <select
                id={props.id.clone()}
                required={props.required}
                aria-describedby={described_by(&props.id, props.help.is_some(), has_error)}
                aria-invalid={has_error.then_some("true")}
                data-testid={props.test_id.clone()}
                value={props.value.clone()}
                onchange={props.onchange.reform(|e: Event| {
                    e.target_unchecked_into::<HtmlSelectElement>().value()
                })}
            >
                { props.children.clone() }
            </select>
        </Field>
    }
}

/// The options of a visibility field.
pub fn visibility_options(current: &str) -> Html {
    [
        ("public", "Public"),
        ("internal", "Internal, only signed-in users"),
        ("private", "Private, only you"),
    ]
    .into_iter()
    .map(|(value, label)| {
        html! { <option {value} selected={value == current}>{ label }</option> }
    })
    .collect()
}

#[derive(Properties, PartialEq)]
pub struct CheckboxProps {
    #[prop_or_default]
    pub id: Option<AttrValue>,
    pub label: AttrValue,
    pub checked: bool,
    pub onchange: Callback<bool>,
    #[prop_or_default]
    pub help: Option<AttrValue>,
    #[prop_or_default]
    pub disabled: bool,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

#[function_component(Checkbox)]
pub fn checkbox(props: &CheckboxProps) -> Html {
    html! {
        <label class="ck">
            <input
                id={props.id.clone()}
                type="checkbox"
                checked={props.checked}
                disabled={props.disabled}
                data-testid={props.test_id.clone()}
                onchange={props.onchange.reform(|e: Event| {
                    e.target_unchecked_into::<HtmlInputElement>().checked()
                })}
            />
            <span>
                { &props.label }
                if let Some(ref help) = props.help {
                    <small>{ help }</small>
                }
            </span>
        </label>
    }
}

#[derive(Properties, PartialEq)]
pub struct RadioProps {
    /// The same for all choices of a group, which needs a `<fieldset>` around it.
    pub name: AttrValue,
    pub label: AttrValue,
    pub checked: bool,
    /// Called when the user chooses it.
    pub onchange: Callback<()>,
    #[prop_or_default]
    pub help: Option<AttrValue>,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

#[function_component(Radio)]
pub fn radio(props: &RadioProps) -> Html {
    html! {
        <label class="ck">
            <input
                type="radio"
                name={props.name.clone()}
                checked={props.checked}
                data-testid={props.test_id.clone()}
                onchange={props.onchange.reform(|_: Event| ())}
            />
            <span>
                { &props.label }
                if let Some(ref help) = props.help {
                    <small>{ help }</small>
                }
            </span>
        </label>
    }
}

#[derive(Properties, PartialEq)]
pub struct SaveBarProps {
    pub children: Html,
}

/// The buttons of a form. They stay at the lower edge of the window while the form scrolls.
#[function_component(SaveBar)]
pub fn save_bar(props: &SaveBarProps) -> Html {
    html! { <div class="save">{ props.children.clone() }</div> }
}

#[derive(Properties, PartialEq)]
pub struct SavedMarkProps {
    /// Whether the user has saved, and changed nothing since.
    pub shown: bool,
    pub test_id: &'static str,
}

/// Next to the save button of a form that stays open.
#[function_component(SavedMark)]
pub fn saved_mark(props: &SavedMarkProps) -> Html {
    html! {
        <span class="saved" role="status">
            if props.shown {
                <span data-testid={props.test_id}>{ view_status(StatusKind::Ok, "Saved") }</span>
            }
        </span>
    }
}

/// The buttons of a form that is used on a page and in a dialog.
pub fn view_form_buttons(save: Html, on_cancel: Callback<MouseEvent>, in_dialog: bool) -> Html {
    let cancel = html! { <Button onclick={on_cancel}>{"Cancel"}</Button> };
    if in_dialog {
        html! { <div class="act">{ cancel }{ save }</div> }
    } else {
        html! { <SaveBar>{ save }{ cancel }</SaveBar> }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_is_described_by_its_error_first() {
        assert_eq!(described_by("name", false, false), None);
        assert_eq!(described_by("name", true, false).unwrap(), "name-help");
        assert_eq!(described_by("name", false, true).unwrap(), "name-error");
        assert_eq!(
            described_by("name", true, true).unwrap(),
            "name-error name-help"
        );
    }
}
