use koillection_shared::{ChoiceListCreateRequest, ChoiceListDto, ChoiceListUpdateRequest};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind};
use crate::components::field::{view_form_buttons, TextField};
use crate::components::form::{Form, SaveError};
use crate::components::form_rows::{use_fill_added, view_remove, RowInput};
use crate::components::form_state::{use_edited, use_load, use_page_open, Edited};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::page_head::{PageHead, SectionHead};
use crate::logic::changes::changed;
use crate::logic::rows::Rows;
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
        "Edit choice list"
    } else {
        "Add choice list"
    };

    html! {
        <AppLayout {title}>
            { loader.view(|choice_list| html! {
                <>
                    <PageHead {title} />
                    <ChoiceListForm choice_list={(*choice_list).clone()} />
                </>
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
    let cancel_navigator = navigator.clone();
    let page_open = use_page_open();
    let initial = |get: fn(&ChoiceListDto) -> &str, default: &str| {
        props.choice_list.as_ref().map_or(default, get).to_string()
    };

    let saved = use_state(|| props.choice_list.clone());
    let name = use_state(|| initial(|c| &c.name, ""));
    let choices = use_edited(|| {
        let saved = props.choice_list.as_ref().map(|c| c.choices.clone());
        Rows::new(
            saved
                .filter(|c| !c.is_empty())
                .unwrap_or_else(|| vec![String::new()]),
        )
    });
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    let on_submit = {
        let saved = saved.clone();
        let name = name.clone();
        let choices = choices.clone();
        let submitting = submitting.clone();
        let error = error.clone();

        Callback::from(move |()| {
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
                                &cleaned_choices(&old.choices, &choices.values()),
                            ),
                        };
                        api::update_choice_list(&old.id, &req).await?
                    } else {
                        let req = ChoiceListCreateRequest {
                            name: (*name).clone(),
                            choices: cleaned_choices(&[], &choices.values()),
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

    let on_cancel = Callback::from(move |_: MouseEvent| cancel_navigator.push(&Route::ChoiceLists));
    let fill_added = use_fill_added(choices.last_key(), choice_id);
    let on_add_choice = {
        let choices = choices.clone();
        Callback::from(move |_: MouseEvent| {
            fill_added.emit(());
            choices.edit(|rows| rows.add(String::new()));
        })
    };

    html! {
        <>
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="choice-list-form-error" />
            }
            <Form onsubmit={on_submit} test_id="choice-list-form">
                <TextField
                    id="choice-list-name"
                    label="Name"
                    required=true
                    value={(*name).clone()}
                    oninput={Callback::from(move |text| name.set(text))}
                    test_id="choice-list-name-input"
                />
                <section>
                    <SectionHead title="Choices" />
                    <div>
                        { for choices.iter().enumerate().map(|(idx, (key, choice))| {
                            view_choice(idx, key, choice, &choices)
                        }) }
                    </div>
                    <div class="act add-fields">
                        <Button icon={Icon::Plus} onclick={on_add_choice} test_id="add-choice-btn">
                            {"Add choice"}
                        </Button>
                    </div>
                </section>
                { view_form_buttons(
                    html! {
                        <Button
                            kind={ButtonKind::Main}
                            submit=true
                            busy={*submitting}
                            test_id="choice-list-submit"
                        >
                            { if *submitting { "Saving..." } else { "Save choice list" } }
                        </Button>
                    },
                    on_cancel,
                    false,
                ) }
            </Form>
        </>
    }
}

fn choice_id(key: u32) -> String {
    format!("choice-{key}")
}

fn view_choice(idx: usize, key: u32, choice: &str, choices: &Edited<Rows<String>>) -> Html {
    let label = format!("Choice {}", idx + 1);
    let on_input = {
        let choices = choices.clone();
        Callback::from(move |text: String| {
            choices.edit(move |rows| rows.edit(key, |choice| *choice = text));
        })
    };
    let on_remove = {
        let choices = choices.clone();
        Callback::from(move |()| choices.edit(move |rows| rows.remove(key)))
    };
    html! {
        <div class="fr one" {key} data-testid={format!("choice-row-{idx}")}>
            <RowInput
                id={choice_id(key)}
                label={label.clone()}
                value={choice.to_string()}
                oninput={on_input}
                test_id={format!("choice-input-{idx}")}
            />
            { view_remove(
                if choice.is_empty() { &label } else { choice },
                on_remove,
                format!("choice-remove-{idx}"),
            ) }
        </div>
    }
}
