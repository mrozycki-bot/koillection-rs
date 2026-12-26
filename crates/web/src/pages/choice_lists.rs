use koillection_shared::ChoiceListDto;
use yew::prelude::*;

use crate::api;
use crate::components::button::{ButtonKind, LinkButton};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::lists_tabs::ListsTabs;
use crate::components::name_table::{view_delete_entry, view_row_menu, NameTable};
use crate::components::nav_link::NavLink;
use crate::components::page_head::PageHead;
use crate::components::paged_list::use_whole_list;
use crate::components::states::Empty;
use crate::logic::format::first_names;
use crate::router::Route;

#[function_component(ChoiceListsPage)]
pub fn choice_lists_page() -> Html {
    let entries = use_whole_list(api::fetch_choice_lists);
    let confirm = use_state(|| None::<ConfirmRequest>);

    let view_add = |test_id: Option<&'static str>| {
        html! {
            <LinkButton to={Route::ChoiceListAdd} kind={ButtonKind::Main} icon={Icon::Plus} {test_id}>
                {"Add choice list"}
            </LinkButton>
        }
    };
    let view_row = |entry: &ChoiceListDto| {
        let edit = Route::ChoiceListEdit {
            id: entry.id.clone(),
        };
        let on_delete = {
            let confirm = confirm.clone();
            let on_reload = entries.on_reload();
            let entry = entry.clone();
            Callback::from(move |_: MouseEvent| {
                let id = entry.id.clone();
                let on_reload = on_reload.clone();
                confirm.set(Some(ConfirmRequest::delete(
                    "choice list",
                    &entry.name,
                    "Items keep the values they have. Templates that use the list need another one.",
                    move || {
                        let id = id.clone();
                        let on_reload = on_reload.clone();
                        async move {
                            api::delete_choice_list(&id).await?;
                            on_reload.emit(());
                            Ok(())
                        }
                    },
                )));
            })
        };
        html! {
            <tr key={entry.id.clone()} data-testid={format!("choice-list-row-{}", entry.id)}>
                <td class="nm"><NavLink to={edit.clone()}>{ &entry.name }</NavLink></td>
                <td>{ first_names(&entry.choices) }</td>
                { view_row_menu(&entry.name, "choice-list-menu", html! {
                    <>
                        <NavLink to={edit}>{ Icon::Edit }{"Edit"}</NavLink>
                        <hr />
                        { view_delete_entry(on_delete, format!("delete-choice-list-{}", entry.id)) }
                    </>
                }) }
            </tr>
        }
    };

    html! {
        <AppLayout title="Choice lists">
            <ListsTabs current={Route::ChoiceLists} />
            <div data-testid="choice-lists-page">
                <PageHead
                    title="Choice lists"
                    lead="Values to choose from in fields of the type Choice list."
                >
                    { view_add(Some("add-choice-list-btn")) }
                </PageHead>
                <section>
                    { entries.view(
                        "choice lists",
                        html! {
                            <Empty title="No choice lists yet" text="Make a list of values you use often." test_id="choice-lists-empty">
                                { view_add(None) }
                            </Empty>
                        },
                        |entries| html! {
                            <NameTable columns={vec![("Choices", "")]} test_id="choice-lists-list">
                                { for entries.iter().map(view_row) }
                            </NameTable>
                        },
                    ) }
                </section>
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}
