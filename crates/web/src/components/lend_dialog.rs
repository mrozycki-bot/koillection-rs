use koillection_shared::{item_iri, LoanCreateRequest};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use super::button::{Button, ButtonKind};
use super::dialog::Dialog;
use super::field::{view_form_buttons, TextField};
use super::form::{Form, SaveError};
use super::toast::use_toaster;
use crate::api;
use crate::formats::use_formats;
use crate::logic::changes::non_blank;

#[derive(Properties, PartialEq)]
pub struct LoanFormProps {
    pub item_id: String,
    /// Empty if the item could not be loaded.
    pub item_name: AttrValue,
    #[prop_or_default]
    pub in_dialog: bool,
    pub on_saved: Callback<()>,
    pub on_cancel: Callback<()>,
}

/// Asks who gets an item, and when.
#[function_component(LoanForm)]
pub fn loan_form(props: &LoanFormProps) -> Html {
    let formats = use_formats();
    let toaster = use_toaster();
    let lent_to = use_state(String::new);
    let lent_at = use_state(|| formats.today());
    let error = use_state(|| None::<String>);
    let submitting = use_state(|| false);

    let on_submit = {
        let item_id = props.item_id.clone();
        let item_name = props.item_name.clone();
        let lent_to = lent_to.clone();
        let lent_at = lent_at.clone();
        let error = error.clone();
        let submitting = submitting.clone();
        let on_saved = props.on_saved.clone();
        Callback::from(move |()| {
            // The form accepts spaces, the server does not
            let Some(person) = non_blank(&lent_to) else {
                error.set(Some("Enter who gets the item.".to_string()));
                return;
            };
            submitting.set(true);
            error.set(None);
            let request = LoanCreateRequest {
                item: item_iri(&item_id),
                lent_to: person.clone(),
                lent_at: non_blank(&lent_at),
                returned_at: None,
            };
            let item_name = item_name.clone();
            let error = error.clone();
            let submitting = submitting.clone();
            let on_saved = on_saved.clone();
            let toaster = toaster.clone();
            spawn_local(async move {
                match api::create_loan(&request).await {
                    Ok(_) => {
                        toaster.show(match item_name.as_str() {
                            "" => format!("Lent to {person}."),
                            name => format!("{name} is lent to {person}."),
                        });
                        on_saved.emit(());
                    }
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    html! {
        <>
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="loan-form-error" />
            }
            <Form onsubmit={on_submit} test_id="loan-form">
                <TextField
                    id="loan-lent-to"
                    label="Lent to"
                    required=true
                    value={(*lent_to).clone()}
                    oninput={Callback::from(move |text| lent_to.set(text))}
                    test_id="loan-lent-to-input"
                />
                <TextField
                    id="loan-lent-at"
                    label="Date"
                    kind="date"
                    required=true
                    value={(*lent_at).clone()}
                    oninput={Callback::from(move |text| lent_at.set(text))}
                    test_id="loan-lent-at-input"
                />
                { view_form_buttons(
                    html! {
                        <Button
                            kind={ButtonKind::Main}
                            submit=true
                            busy={*submitting}
                            test_id="loan-submit"
                        >
                            { if *submitting { "Saving..." } else { "Lend item" } }
                        </Button>
                    },
                    props.on_cancel.reform(|_: MouseEvent| ()),
                    props.in_dialog,
                ) }
            </Form>
        </>
    }
}

/// The item to lend.
#[derive(Clone, PartialEq)]
pub struct ToLend {
    pub id: String,
    pub name: AttrValue,
}

#[derive(Properties, PartialEq)]
pub struct LendDialogProps {
    /// The dialog is open while there is an item.
    pub item: Option<ToLend>,
    pub on_close: Callback<()>,
    /// Gets the id of the item.
    pub on_lent: Callback<String>,
}

#[function_component(LendDialog)]
pub fn lend_dialog(props: &LendDialogProps) -> Html {
    let title = props
        .item
        .as_ref()
        .map(|item| format!("Lend {}", item.name));
    html! {
        <Dialog
            id="lend"
            open={props.item.is_some()}
            title={title.unwrap_or_default()}
            on_close={props.on_close.clone()}
            test_id="lend-dialog"
        >
            if let Some(ref item) = props.item {
                <LoanForm
                    item_id={item.id.clone()}
                    item_name={item.name.clone()}
                    in_dialog=true
                    on_saved={
                        let id = item.id.clone();
                        let on_close = props.on_close.clone();
                        props.on_lent.reform(move |()| {
                            on_close.emit(());
                            id.clone()
                        })
                    }
                    on_cancel={props.on_close.clone()}
                />
            }
        </Dialog>
    }
}
