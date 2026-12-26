use koillection_shared::ChoiceListDto;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{ButtonKind, LinkButton};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::lists_tabs::ListsTabs;
use crate::components::page_head::PageHead;
use crate::components::states::{Empty, Message, MessageKind, Outline, Skeleton};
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
        <AppLayout title="Choice lists">
            <ListsTabs current={Route::ChoiceLists} />
            <div data-testid="choice-lists-page">
                <PageHead
                    title="Choice lists"
                    lead="A choice list holds the values that a field can have."
                >
                    <LinkButton
                        to={Route::ChoiceListAdd}
                        kind={ButtonKind::Main}
                        icon={Icon::Plus}
                        test_id="add-choice-list-btn"
                    >
                        {"Add choice list"}
                    </LinkButton>
                </PageHead>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }

                if *loading {
                    <Skeleton outline={Outline::Table} label="Loading choice lists..." />
                } else if lists.is_empty() {
                    if error.is_none() {
                        <Empty
                            title="No choice lists yet."
                            test_id="choice-lists-empty"
                        />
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
