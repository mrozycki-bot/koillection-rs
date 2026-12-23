use koillection_shared::{extract_id_from_iri, item_iri, ItemDto, LoanCreateRequest, LoanDto};
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::layout::AppLayout;
use crate::router::Route;

#[function_component(LoansPage)]
pub fn loans_page() -> Html {
    let loans = use_state(Vec::<LoanDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let reload_tick = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);

    {
        let loans = loans.clone();
        let loading = loading.clone();
        let error = error.clone();
        let tick = *reload_tick;

        use_effect_with(tick, move |_| {
            loading.set(true);
            spawn_local(async move {
                match api::fetch_loans().await {
                    Ok(list) => {
                        loans.set(list);
                        error.set(None);
                    }
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    let on_return = {
        let reload_tick = reload_tick.clone();
        let error = error.clone();
        Callback::from(move |loan_id: String| {
            let reload_tick = reload_tick.clone();
            let error = error.clone();
            spawn_local(async move {
                match api::return_loan(&loan_id).await {
                    Ok(_) => reload_tick.set(*reload_tick + 1),
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };

    let on_delete = {
        let reload_tick = reload_tick.clone();
        let confirm = confirm.clone();
        Callback::from(move |(id, name): (String, String)| {
            let reload_tick = reload_tick.clone();
            confirm.set(Some(ConfirmRequest::delete(
                "loan to",
                &name,
                "The loan disappears from the history of the item. The item is kept.",
                move || {
                    let id = id.clone();
                    let reload_tick = reload_tick.clone();
                    async move {
                        api::delete_loan(&id).await?;
                        reload_tick.set(*reload_tick + 1);
                        Ok(())
                    }
                },
            )));
        })
    };

    let active_loans: Vec<&LoanDto> = loans.iter().filter(|l| l.returned_at.is_none()).collect();
    let returned_loans: Vec<&LoanDto> = loans.iter().filter(|l| l.returned_at.is_some()).collect();

    html! {
        <AppLayout title="Loans">
            <div data-testid="loans-page">
                <div class="page-header">
                    <h2>{"Loans"}</h2>
                </div>

                if let Some(ref err) = *error {
                    <div class="alert-error">{ err }</div>
                }

                if *loading {
                    <div class="empty-state">{"Loading loans..."}</div>
                } else {
                    <div class="card" style="margin-bottom: 1.25rem;" data-testid="active-loans-section">
                        <h3 style="margin-bottom: 0.75rem;">{ format!("Active Loans ({})", active_loans.len()) }</h3>
                        if active_loans.is_empty() {
                            <div class="empty-state">{"No active loans."}</div>
                        } else {
                            <table class="data-table">
                                <thead>
                                    <tr>
                                        <th>{"Lent To"}</th>
                                        <th>{"Lent At"}</th>
                                        <th>{"Item"}</th>
                                        <th>{"Actions"}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    { for active_loans.iter().map(|loan| {
                                        let id_for_return = loan.id.clone();
                                        let to_delete = (loan.id.clone(), loan.lent_to.clone());
                                        let on_return = on_return.clone();
                                        let on_delete = on_delete.clone();
                                        let item_id = loan
                                            .item
                                            .as_deref()
                                            .map(|iri| extract_id_from_iri(iri).to_string());
                                        html! {
                                            <tr data-testid="loan-row-active">
                                                <td>{ &loan.lent_to }</td>
                                                <td>{ &loan.lent_at }</td>
                                                <td>
                                                    if let Some(iid) = item_id {
                                                        <Link<Route> to={Route::ItemDetail { id: iid }}>
                                                            {"View Item"}
                                                        </Link<Route>>
                                                    } else {
                                                        {"—"}
                                                    }
                                                </td>
                                                <td>
                                                    <div style="display:flex;gap:0.5rem;">
                                                        <button
                                                            type="button"
                                                            class="btn btn-primary btn-sm"
                                                            data-testid="mark-loan-returned-btn"
                                                            onclick={Callback::from(move |_| on_return.emit(id_for_return.clone()))}
                                                        >
                                                            {"Mark Returned"}
                                                        </button>
                                                        <button
                                                            type="button"
                                                            class="btn btn-danger btn-sm"
                                                            data-testid="delete-loan-btn"
                                                            onclick={Callback::from(move |_| on_delete.emit(to_delete.clone()))}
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
                    </div>

                    <div class="card" data-testid="returned-loans-section">
                        <h3 style="margin-bottom: 0.75rem;">{ format!("Returned Loans ({})", returned_loans.len()) }</h3>
                        if returned_loans.is_empty() {
                            <div class="empty-state">{"No returned loans."}</div>
                        } else {
                            <table class="data-table">
                                <thead>
                                    <tr>
                                        <th>{"Lent To"}</th>
                                        <th>{"Lent At"}</th>
                                        <th>{"Returned At"}</th>
                                        <th>{"Actions"}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    { for returned_loans.iter().map(|loan| {
                                        let to_delete = (loan.id.clone(), loan.lent_to.clone());
                                        let on_delete = on_delete.clone();
                                        html! {
                                            <tr data-testid="loan-row-returned">
                                                <td>{ &loan.lent_to }</td>
                                                <td>{ &loan.lent_at }</td>
                                                <td>{ loan.returned_at.as_deref().unwrap_or("—") }</td>
                                                <td>
                                                    <button
                                                        type="button"
                                                        class="btn btn-danger btn-sm"
                                                        data-testid="delete-loan-btn"
                                                        onclick={Callback::from(move |_| on_delete.emit(to_delete.clone()))}
                                                    >
                                                        {"Delete"}
                                                    </button>
                                                </td>
                                            </tr>
                                        }
                                    }) }
                                </tbody>
                            </table>
                        }
                    </div>
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
pub struct LoanFormProps {
    pub item_id: String,
}

#[function_component(LoanFormPage)]
pub fn loan_form_page(props: &LoanFormProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let item = use_state(|| None::<ItemDto>);
    let lent_to = use_state(String::new);
    let lent_at = use_state(|| "2026-01-15".to_string());
    let error = use_state(|| None::<String>);
    let submitting = use_state(|| false);

    {
        let item_id = props.item_id.clone();
        let item = item.clone();
        use_effect_with(item_id, move |id| {
            let id = id.clone();
            spawn_local(async move {
                if let Ok(found) = api::fetch_item(&id).await {
                    item.set(Some(found));
                }
            });
            || ()
        });
    }

    let on_submit = {
        let item_id = props.item_id.clone();
        let lent_to = lent_to.clone();
        let lent_at = lent_at.clone();
        let error = error.clone();
        let submitting = submitting.clone();
        let navigator = navigator.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let item_id = item_id.clone();
            let lent_to_val = (*lent_to).trim().to_string();
            let lent_at_val = (*lent_at).trim().to_string();
            let error = error.clone();
            let submitting = submitting.clone();
            let navigator = navigator.clone();

            if lent_to_val.is_empty() {
                error.set(Some("Please enter who the item is lent to.".to_string()));
                return;
            }

            submitting.set(true);
            spawn_local(async move {
                let req = LoanCreateRequest {
                    item: item_iri(&item_id),
                    lent_to: lent_to_val,
                    lent_at: if lent_at_val.is_empty() {
                        None
                    } else {
                        Some(lent_at_val)
                    },
                    returned_at: None,
                };
                match api::create_loan(&req).await {
                    Ok(_) => navigator.push(&Route::Loans),
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let title = item
        .as_ref()
        .map(|i| format!("Lend {}", i.name))
        .unwrap_or_else(|| "Lend Item".to_string());

    html! {
        <AppLayout title={title}>
            <div class="card" style="max-width: 560px;">
                <form onsubmit={on_submit} data-testid="loan-form">
                    if let Some(ref err) = *error {
                        <div class="alert-error">{ err }</div>
                    }

                    <div class="form-group">
                        <label for="loan-lent-to">{"Lent To"}</label>
                        <input
                            id="loan-lent-to"
                            type="text"
                            required=true
                            data-testid="loan-lent-to-input"
                            value={(*lent_to).clone()}
                            oninput={{
                                let lent_to = lent_to.clone();
                                Callback::from(move |e: InputEvent| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    lent_to.set(input.value());
                                })
                            }}
                        />
                    </div>

                    <div class="form-group">
                        <label for="loan-lent-at">{"Lent At"}</label>
                        <input
                            id="loan-lent-at"
                            type="date"
                            required=true
                            data-testid="loan-lent-at-input"
                            value={(*lent_at).clone()}
                            oninput={{
                                let lent_at = lent_at.clone();
                                Callback::from(move |e: InputEvent| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    lent_at.set(input.value());
                                })
                            }}
                        />
                    </div>

                    <div style="display:flex;gap:0.75rem;">
                        <button
                            type="submit"
                            class="btn btn-primary"
                            disabled={*submitting}
                            data-testid="loan-submit"
                        >
                            { if *submitting { "Saving..." } else { "Lend Item" } }
                        </button>
                        <Link<Route>
                            to={Route::ItemDetail { id: props.item_id.clone() }}
                            classes="btn btn-secondary"
                        >
                            {"Cancel"}
                        </Link<Route>>
                    </div>
                </form>
            </div>
        </AppLayout>
    }
}
