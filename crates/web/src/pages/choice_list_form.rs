use koillection_shared::{ChoiceListCreateRequest, ChoiceListDto, ChoiceListUpdateRequest};
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::form_state::{use_load, use_page_open};
use crate::components::layout::AppLayout;
use crate::components::states::{Message, MessageKind};
use crate::logic::changes::changed;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct ChoiceListFormProps {
    #[prop_or_default]
    pub id: Option<String>,
}

/// Choices to save: without blank ones, and new ones trimmed. Saved choices stay exactly as they
/// are, because items refer to them by their text.
fn cleaned_choices(saved: &[String], choices: &[String]) -> Vec<String> {
    choices
        .iter()
        .filter(|choice| !choice.trim().is_empty())
        .map(|choice| {
            if saved.contains(choice) {
                choice.clone()
            } else {
                choice.trim().to_string()
            }
        })
        .collect()
}

#[function_component(ChoiceListFormPage)]
pub fn choice_list_form_page(props: &ChoiceListFormProps) -> Html {
    let loader = {
        let id = props.id.clone();
        use_load(move || {
            let id = id.clone();
            async move {
                Ok(match id {
                    Some(id) => Some(api::fetch_choice_list(&id).await?),
                    None => None,
                })
            }
        })
    };
    let title = if props.id.is_some() {
        "Edit Choice List"
    } else {
        "Add Choice List"
    };

    html! {
        <AppLayout {title}>
            { loader.view(|choice_list| html! {
                <ChoiceListForm choice_list={(*choice_list).clone()} />
            }) }
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct ChoiceListFormInnerProps {
    /// `None` for a new choice list.
    choice_list: Option<ChoiceListDto>,
}

#[function_component(ChoiceListForm)]
fn choice_list_form(props: &ChoiceListFormInnerProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let initial = |get: fn(&ChoiceListDto) -> &str, default: &str| {
        props.choice_list.as_ref().map_or(default, get).to_string()
    };

    let saved = use_state(|| props.choice_list.clone());
    let name = use_state(|| initial(|c| &c.name, ""));
    let choices = use_state(|| {
        let saved = props.choice_list.as_ref().map(|c| c.choices.clone());
        saved
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| vec![String::new()])
    });
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    let on_submit = {
        let saved = saved.clone();
        let name = name.clone();
        let choices = choices.clone();
        let submitting = submitting.clone();
        let error = error.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let saved = saved.clone();
            let name = name.clone();
            let choices = choices.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();

            spawn_local(async move {
                let save = async {
                    let choice_list = if let Some(ref old) = *saved {
                        let req = ChoiceListUpdateRequest {
                            name: changed(&old.name, &*name),
                            choices: changed(
                                &old.choices,
                                &cleaned_choices(&old.choices, &choices),
                            ),
                        };
                        api::update_choice_list(&old.id, &req).await?
                    } else {
                        let req = ChoiceListCreateRequest {
                            name: (*name).clone(),
                            choices: cleaned_choices(&[], &choices),
                        };
                        api::create_choice_list(&req).await?
                    };
                    Ok::<_, String>(choice_list)
                };
                match save.await {
                    Ok(_) if page_open.get() => navigator.push(&Route::ChoiceLists),
                    Ok(_) => {}
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let heading = if saved.is_some() {
        "Edit Choice List"
    } else {
        "Add Choice List"
    };

    let on_add_choice = {
        let choices = choices.clone();
        Callback::from(move |_| {
            let mut next = (*choices).clone();
            next.push(String::new());
            choices.set(next);
        })
    };

    html! {
        <>
            <div class="card">
                <h1>{ heading }</h1>
                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error} test_id="choice-list-form-error">{ err }</Message>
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
                        <h2>{"Choices"}</h2>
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
        </>
    }
}
