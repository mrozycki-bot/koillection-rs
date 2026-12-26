use koillection_shared::TemplateDto;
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
use crate::components::page_task::spawn_page_task;
use crate::components::paged_list::use_whole_list;
use crate::components::states::Empty;
use crate::logic::format::first_names;
use crate::router::Route;

#[function_component(TemplatesPage)]
pub fn templates_page() -> Html {
    let entries = use_whole_list(api::fetch_templates);
    let confirm = use_state(|| None::<ConfirmRequest>);

    let view_add = |test_id: Option<&'static str>| {
        html! {
            <LinkButton to={Route::TemplateAdd} kind={ButtonKind::Main} icon={Icon::Plus} {test_id}>
                {"Add template"}
            </LinkButton>
        }
    };
    let view_row = |entry: &TemplateDto| {
        let edit = Route::TemplateEdit {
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
                    "template",
                    &entry.name,
                    "Items made with it keep their fields.",
                    move || {
                        let id = id.clone();
                        let on_reload = on_reload.clone();
                        async move {
                            api::delete_template(&id).await?;
                            on_reload.emit(());
                            Ok(())
                        }
                    },
                )));
            })
        };
        html! {
            <tr key={entry.id.clone()} data-testid={format!("template-row-{}", entry.id)}>
                <td class="nm"><NavLink to={edit.clone()}>{ &entry.name }</NavLink></td>
                <td><TemplateFields id={entry.id.clone()} /></td>
                { view_row_menu(&entry.name, "template-menu", html! {
                    <>
                        <NavLink to={edit}>{ Icon::Edit }{"Edit"}</NavLink>
                        <hr />
                        { view_delete_entry(on_delete, format!("delete-template-{}", entry.id)) }
                    </>
                }) }
            </tr>
        }
    };

    html! {
        <AppLayout title="Templates">
            <ListsTabs current={Route::Templates} />
            <div data-testid="templates-page">
                <PageHead
                    title="Templates"
                    lead="A template is a set of fields you can add to an item in one step."
                >
                    { view_add(Some("add-template-btn")) }
                </PageHead>
                <section>
                    { entries.view(
                        "templates",
                        html! {
                            <Empty title="No templates yet" text="Make one for each kind of thing you collect." test_id="templates-empty">
                                { view_add(None) }
                            </Empty>
                        },
                        |entries| html! {
                            <NameTable columns={vec![("Fields", "")]} test_id="templates-list">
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

#[derive(Properties, PartialEq)]
struct TemplateFieldsProps {
    id: String,
}

/// The first fields of a template. Its row does not wait for them.
#[function_component(TemplateFields)]
fn template_fields(props: &TemplateFieldsProps) -> Html {
    let names = use_state(String::new);
    {
        let names = names.clone();
        use_effect_with(props.id.clone(), move |id| {
            let id = id.clone();
            spawn_page_task(async move {
                // Without them, the row just has a name
                if let Ok(fields) = api::fetch_template_fields(&id).await {
                    names.set(first_names(fields.iter().map(|field| &field.name)));
                }
            })
        });
    }
    names.as_str().into()
}
