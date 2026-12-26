use koillection_shared::LoanDto;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use super::button::Button;
use super::icon::Icon;
use super::page_task::spawn_page_task;
use super::states::{Message, MessageKind};
use super::toast::use_toaster;
use crate::api;
use crate::formats::use_formats;

#[derive(Properties, PartialEq)]
pub struct OpenLoansProps {
    pub item_id: String,
    /// Changes when the item was lent on this page.
    pub lent: u32,
}

/// Says who has an item right now, with a button for when it is back.
#[function_component(OpenLoans)]
pub fn open_loans(props: &OpenLoansProps) -> Html {
    let formats = use_formats();
    let toaster = use_toaster();
    let loans = use_state(Vec::<LoanDto>::new);
    let error = use_state(|| None::<String>);
    let returning = use_state(|| None::<String>);
    let changes = use_state(|| 0u32);
    {
        let (loans, error) = (loans.clone(), error.clone());
        use_effect_with(
            (props.item_id.clone(), props.lent, *changes),
            move |(id, ..)| {
                let id = id.clone();
                spawn_page_task(async move {
                    match api::fetch_item_loans(&id).await {
                        Ok(mut found) => {
                            found.retain(|loan| loan.returned_at.is_none());
                            loans.set(found);
                        }
                        Err(err) => {
                            error.set(Some(format!("The loans could not be loaded: {err}")))
                        }
                    }
                })
            },
        );
    }

    let on_return = {
        let (error, returning) = (error.clone(), returning.clone());
        Callback::from(move |id: String| {
            if returning.is_some() {
                return;
            }
            returning.set(Some(id.clone()));
            let (error, returning, changes) = (error.clone(), returning.clone(), changes.clone());
            let toaster = toaster.clone();
            spawn_local(async move {
                match api::return_loan(&id).await {
                    Ok(_) => {
                        error.set(None);
                        toaster.show("The item is back.");
                        changes.set(*changes + 1);
                    }
                    Err(err) => {
                        error.set(Some(format!(
                            "The item could not be marked as returned: {err}"
                        )));
                    }
                }
                returning.set(None);
            });
        })
    };

    html! {
        <>
            if let Some(ref err) = *error {
                <Message kind={MessageKind::Error}>{ err }</Message>
            }
            { for loans.iter().map(|loan| {
                let id = loan.id.clone();
                let title = format!("Lent to {} since {}", loan.lent_to, formats.day(&loan.lent_at));
                html! {
                    <Message
                        key={loan.id.clone()}
                        kind={MessageKind::Warning}
                        icon={Icon::Swap}
                        {title}
                        test_id="item-open-loan"
                    >
                        <div class="act">
                            <Button
                                small=true
                                busy={returning.as_ref() == Some(&loan.id)}
                                onclick={on_return.reform(move |_: MouseEvent| id.clone())}
                                test_id="item-loan-return-btn"
                            >
                                {"Mark as returned"}
                            </Button>
                        </div>
                    </Message>
                }
            }) }
        </>
    }
}
