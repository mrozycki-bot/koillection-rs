use koillection_shared::{ChoiceListCreateRequest, ChoiceListUpdateRequest};
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::layout::AppLayout;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct ChoiceListFormProps {
    #[prop_or_default]
    pub id: Option<String>,
}

#[function_component(ChoiceListFormPage)]
pub fn choice_list_form_page(props: &ChoiceListFormProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let is_edit = props.id.is_some();

    let name = use_state(String::new);
    let choices = use_state(|| vec![String::new()]);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    {
        let id = props.id.clone();
        let name = name.clone();
        let choices = choices.clone();
        let error = error.clone();
        use_effect_with(id, move |edit_id| {
            let edit_id = edit_id.clone();
            spawn_local(async move {
                if let Some(ref cid) = edit_id {
                    match api::fetch_choice_list(cid).await {
                        Ok(cl) => {
                            name.set(cl.name);
                            choices.set(if cl.choices.is_empty() {
                                vec![String::new()]
                            } else {
                                cl.choices
                            });
                        }
                        Err(err) => error.set(Some(err)),
                    }
                }
            });
            || ()
        });
    }

    let on_add_choice = {
        let choices = choices.clone();
        Callback::from(move |_| {
            let mut next = (*choices).clone();
            next.push(String::new());
            choices.set(next);
        })
    };

    let on_submit = {
        let edit_id = props.id.clone();
        let name = name.clone();
        let choices = choices.clone();
        let submitting = submitting.clone();
        let error = error.clone();
        let navigator = navigator.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let edit_id = edit_id.clone();
            let name_val = (*name).clone();
            let cleaned_choices: Vec<String> = choices
                .iter()
                .map(|c| c.trim().to_string())
                .filter(|c| !c.is_empty())
                .collect();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();

            spawn_local(async move {
                let res = if let Some(cid) = edit_id {
                    api::update_choice_list(
                        &cid,
                        &ChoiceListUpdateRequest {
                            name: Some(name_val),
                            choices: Some(cleaned_choices),
                        },
                    )
                    .await
                } else {
                    api::create_choice_list(&ChoiceListCreateRequest {
                        name: name_val,
                        choices: cleaned_choices,
                    })
                    .await
                };

                match res {
                    Ok(_) => {
                        submitting.set(false);
                        navigator.push(&Route::ChoiceLists);
                    }
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let heading = if is_edit {
        "Edit Choice List"
    } else {
        "Add Choice List"
    };

    html! {
        <AppLayout title={heading}>
            <div class="card">
                <h2>{ heading }</h2>
                if let Some(ref err) = *error {
                    <div class="alert-error" data-testid="choice-list-form-error">{ err }</div>
                }
                <form onsubmit={on_submit} data-testid="choice-list-form">
                    <div class="form-group">
                        <label for="choice-list-name">{"Name"}</label>
                        <input
                            id="choice-list-name"
                            type="text"
                            required=true
                            data-testid="choice-list-name-input"
                            value={(*name).clone()}
                            oninput={{
                                let name = name.clone();
                                Callback::from(move |e: InputEvent| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    name.set(input.value());
                                })
                            }}
                        />
                    </div>

                    <div class="section-header">
                        <h3>{"Choices"}</h3>
                        <button
                            type="button"
                            class="btn btn-secondary btn-sm"
                            data-testid="add-choice-btn"
                            onclick={on_add_choice}
                        >
                            {"+ Add Choice"}
                        </button>
                    </div>

                    { for choices.iter().enumerate().map(|(idx, choice)| {
                        let choices_edit = choices.clone();
                        let choices_rm = choices.clone();
                        html! {
                            <div class="choice-row" data-testid={format!("choice-row-{idx}")}>
                                <input
                                    type="text"
                                    placeholder={format!("Choice #{}", idx + 1)}
                                    data-testid={format!("choice-input-{idx}")}
                                    value={choice.clone()}
                                    oninput={Callback::from(move |e: InputEvent| {
                                        let input: HtmlInputElement = e.target_unchecked_into();
                                        let mut next = (*choices_edit).clone();
                                        if let Some(slot) = next.get_mut(idx) {
                                            *slot = input.value();
                                        }
                                        choices_edit.set(next);
                                    })}
                                />
                                <button
                                    type="button"
                                    class="btn btn-danger btn-sm"
                                    onclick={Callback::from(move |_| {
                                        let mut next = (*choices_rm).clone();
                                        next.remove(idx);
                                        choices_rm.set(next);
                                    })}
                                >{"×"}</button>
                            </div>
                        }
                    }) }

                    <div class="form-actions">
                        <button
                            type="submit"
                            class="btn btn-primary"
                            disabled={*submitting}
                            data-testid="choice-list-submit"
                        >
                            { if *submitting { "Saving..." } else { "Save Choice List" } }
                        </button>
                        <Link<Route> to={Route::ChoiceLists} classes="btn btn-secondary">
                            {"Cancel"}
                        </Link<Route>>
                    </div>
                </form>
            </div>
        </AppLayout>
    }
}
