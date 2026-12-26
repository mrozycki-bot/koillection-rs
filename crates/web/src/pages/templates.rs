use koillection_shared::TemplateDto;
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

#[function_component(TemplatesPage)]
pub fn templates_page() -> Html {
    let templates = use_state(Vec::<TemplateDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let reload = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);

    {
        let templates = templates.clone();
        let loading = loading.clone();
        let error = error.clone();
        use_effect_with(*reload, move |_| {
            loading.set(true);
            spawn_local(async move {
                match api::fetch_templates().await {
                    Ok(list) => {
                        templates.set(list);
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
        <AppLayout title="Templates">
            <ListsTabs current={Route::Templates} />
            <div data-testid="templates-page">
                <PageHead
                    title="Templates"
                    lead="A template is a set of fields you can add to an item in one step."
                >
                    <LinkButton
                        to={Route::TemplateAdd}
                        kind={ButtonKind::Main}
                        icon={Icon::Plus}
                        test_id="add-template-btn"
                    >
                        {"Add template"}
                    </LinkButton>
                </PageHead>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }

                if *loading {
                    <Skeleton outline={Outline::Table} label="Loading templates..." />
                } else if templates.is_empty() {
                    if error.is_none() {
                        <Empty
                            title="No templates yet."
                            text="Create one to reuse metadata fields across items."
                            test_id="templates-empty"
                        />
                    }
                } else {
                    <table class="entity-table" data-testid="templates-list">
                        <thead>
                            <tr>
                                <th>{"Name"}</th>
                                <th>{"Actions"}</th>
                            </tr>
                        </thead>
                        <tbody>
                            { for templates.iter().map(|tpl| {
                                let id = tpl.id.clone();
                                let del_id = tpl.id.clone();
                                let name = tpl.name.clone();
                                let confirm = confirm.clone();
                                let reload = reload.clone();
                                let on_delete = Callback::from(move |_| {
                                    let del_id = del_id.clone();
                                    let reload = reload.clone();
                                    confirm.set(Some(ConfirmRequest::delete(
                                        "template",
                                        &name,
                                        "The fields of this template are deleted too. Items created from it keep their data.",
                                        move || {
                                            let del_id = del_id.clone();
                                            let reload = reload.clone();
                                            async move {
                                                api::delete_template(&del_id).await?;
                                                reload.set(*reload + 1);
                                                Ok(())
                                            }
                                        },
                                    )));
                                });
                                html! {
                                    <tr data-testid={format!("template-row-{}", tpl.id)}>
                                        <td>
                                            <Link<Route> to={Route::TemplateEdit { id: id.clone() }}>
                                                { &tpl.name }
                                            </Link<Route>>
                                        </td>
                                        <td>
                                            <div class="page-actions">
                                                <Link<Route>
                                                    to={Route::TemplateEdit { id }}
                                                    classes="btn btn-secondary btn-sm"
                                                >
                                                    {"Edit"}
                                                </Link<Route>>
                                                <button
                                                    type="button"
                                                    class="btn btn-danger btn-sm"
                                                    data-testid={format!("delete-template-{}", tpl.id)}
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
