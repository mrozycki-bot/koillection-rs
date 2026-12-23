use koillection_shared::ChoiceListDto;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::layout::AppLayout;
use crate::router::Route;

#[function_component(ChoiceListsPage)]
pub fn choice_lists_page() -> Html {
    let lists = use_state(Vec::<ChoiceListDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let reload = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);

    {
        let lists = lists.clone();
        let loading = loading.clone();
        let error = error.clone();
        use_effect_with(*reload, move |_| {
            loading.set(true);
            spawn_local(async move {
                match api::fetch_choice_lists().await {
                    Ok(items) => {
                        lists.set(items);
                        error.set(None);
                    }
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    html! {
        <AppLayout title="Choice Lists">
            <div data-testid="choice-lists-page">
                <div class="page-header">
                    <h2>{"Choice Lists"}</h2>
                    <div class="page-actions">
                        <Link<Route> to={Route::ChoiceListAdd} classes="btn btn-primary">
                            <span data-testid="add-choice-list-btn">{"+ Add Choice List"}</span>
                        </Link<Route>>
                    </div>
                </div>

                if let Some(ref err) = *error {
                    <div class="alert-error">{ err }</div>
                }

                if *loading {
                    <div class="empty-state">{"Loading choice lists..."}</div>
                } else if lists.is_empty() {
                    if error.is_none() {
                        <div class="empty-state" data-testid="choice-lists-empty">
                            {"No choice lists yet."}
                        </div>
                    }
                } else {
                    <table class="entity-table" data-testid="choice-lists-list">
                        <thead>
                            <tr>
                                <th>{"Name"}</th>
                                <th>{"Choices"}</th>
                                <th>{"Actions"}</th>
                            </tr>
                        </thead>
                        <tbody>
                            { for lists.iter().map(|cl| {
                                let id = cl.id.clone();
                                let del_id = cl.id.clone();
                                let name = cl.name.clone();
                                let confirm = confirm.clone();
                                let reload = reload.clone();
                                let on_delete = Callback::from(move |_| {
                                    let del_id = del_id.clone();
                                    let reload = reload.clone();
                                    confirm.set(Some(ConfirmRequest::delete(
                                        "choice list",
                                        &name,
                                        "Fields and data that use this list are kept, but lose their connection to it.",
                                        move || {
                                            let del_id = del_id.clone();
                                            let reload = reload.clone();
                                            async move {
                                                api::delete_choice_list(&del_id).await?;
                                                reload.set(*reload + 1);
                                                Ok(())
                                            }
                                        },
                                    )));
                                });
                                html! {
                                    <tr data-testid={format!("choice-list-row-{}", cl.id)}>
                                        <td>
                                            <Link<Route> to={Route::ChoiceListEdit { id: id.clone() }}>
                                                { &cl.name }
                                            </Link<Route>>
                                        </td>
                                        <td>
                                            <div class="datum-chips">
                                                { for cl.choices.iter().map(|c| html! {
                                                    <span class="badge">{ c }</span>
                                                }) }
                                            </div>
                                        </td>
                                        <td>
                                            <div class="page-actions">
                                                <Link<Route>
                                                    to={Route::ChoiceListEdit { id }}
                                                    classes="btn btn-secondary btn-sm"
                                                >
                                                    {"Edit"}
                                                </Link<Route>>
                                                <button
                                                    type="button"
                                                    class="btn btn-danger btn-sm"
                                                    data-testid={format!("delete-choice-list-{}", cl.id)}
                                                    onclick={on_delete}
                                                >
                                                    {"Delete"}
                                                </button>
                                            </div>
                                        </td>
                                    </tr>
                                }
                            }) }
                        </tbody>
                    </table>
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}
