use koillection_shared::{extract_id_from_iri, item_iri, ItemDto, LoanCreateRequest, LoanDto};
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::layout::AppLayout;
use crate::components::page_head::{PageHead, SectionHead};
use crate::components::paged_list::{title_with_count, use_paged_list};
use crate::components::states::{Empty, Message, MessageKind};
use crate::components::toast::use_toaster;
use crate::formats::use_formats;
use crate::router::Route;

#[function_component(LoansPage)]
pub fn loans_page() -> Html {
    let formats = use_formats();
    let active = use_paged_list::<LoanDto>();
    let returned = use_paged_list::<LoanDto>();
    let error = use_state(|| None::<String>);
    let confirm = use_state(|| None::<ConfirmRequest>);

    // Not in an effect with a counter, so that two quick changes cannot count as one
    let reload = {
        let active = active.clone();
        let returned = returned.clone();
        Callback::from(move |()| {
            let active = active.clone();
            let returned = returned.clone();
            spawn_local(async move { active.load(|page| api::fetch_loans(false, page)).await });
            spawn_local(async move { returned.load(|page| api::fetch_loans(true, page)).await });
        })
    };

    {
        let reload = reload.clone();
        use_effect_with((), move |()| reload.emit(()));
    }

    let toaster = use_toaster();
    let on_return = {
        let reload = reload.clone();
        let error = error.clone();
        Callback::from(move |loan_id: String| {
            let reload = reload.clone();
            let error = error.clone();
            let toaster = toaster.clone();
            spawn_local(async move {
                match api::return_loan(&loan_id).await {
                    Ok(_) => {
                        error.set(None);
                        toaster.show("The item is back.");
                        reload.emit(());
                    }
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };

    let on_delete = {
        let reload = reload.clone();
        let confirm = confirm.clone();
        Callback::from(move |(id, name): (String, String)| {
            let reload = reload.clone();
            confirm.set(Some(ConfirmRequest::delete(
                "loan to",
                &name,
                "The loan disappears from the history of the item. The item is kept.",
                move || {
                    let id = id.clone();
                    let reload = reload.clone();
                    async move {
                        api::delete_loan(&id).await?;
                        reload.emit(());
                        Ok(())
                    }
                },
            )));
        })
    };

    html! {
        <AppLayout title="Loans">
            <div data-testid="loans-page">
                <PageHead title="Loans" />

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }

                <div class="card" style="margin-bottom: 1.25rem;" data-testid="active-loans-section">
                    <SectionHead title={title_with_count("Active Loans", active.list().total())} />
                    { active.view(
                        "active loans",
                        html! {
                            <Empty title="No active loans." />
                        },
                        |loans| html! {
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
                                    { for loans.iter().map(|loan| {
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
                                                <td>{ formats.day(&loan.lent_at) }</td>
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
                        },
                    ) }
                </div>

                <div class="card" data-testid="returned-loans-section">
                    <SectionHead title={title_with_count("Returned Loans", returned.list().total())} />
                    { returned.view(
                        "returned loans",
                        html! {
                            <Empty title="No returned loans." />
                        },
                        |loans| html! {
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
                                    { for loans.iter().map(|loan| {
                                        let to_delete = (loan.id.clone(), loan.lent_to.clone());
                                        let on_delete = on_delete.clone();
                                        html! {
                                            <tr data-testid="loan-row-returned">
                                                <td>{ &loan.lent_to }</td>
                                                <td>{ formats.day(&loan.lent_at) }</td>
                                                // The button stores the current time, but the API also takes a day
                                                <td>
                                                    { loan.returned_at.as_deref().map_or_else(
                                                        || "—".to_string(),
                                                        |date| formats.day_or_timestamp(date),
                                                    ) }
                                                </td>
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
                        },
                    ) }
                </div>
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
    let formats = use_formats();
    let lent_at = use_state(|| formats.today());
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
        <AppLayout title={title.clone()}>
            <div class="card" style="max-width: 560px;">
                <h1>{ title }</h1>
                <form onsubmit={on_submit} data-testid="loan-form">
                    if let Some(ref err) = *error {
                        <Message kind={MessageKind::Error}>{ err }</Message>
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
