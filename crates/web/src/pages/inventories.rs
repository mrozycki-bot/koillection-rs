use koillection_shared::InventoryDto;
use yew::prelude::*;

use crate::api;
use crate::components::button::{ButtonKind, LinkButton};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::marks::view_progress;
use crate::components::name_table::{view_delete_entry, view_row_menu, NameTable};
use crate::components::nav_link::NavLink;
use crate::components::page_head::PageHead;
use crate::components::paged_list::use_whole_list;
use crate::components::states::Empty;
use crate::formats::use_formats;
use crate::logic::inventory::Progress;
use crate::router::Route;

pub fn delete_inventory_request(id: &str, name: &str, on_deleted: Callback<()>) -> ConfirmRequest {
    let id = id.to_string();
    ConfirmRequest::delete(
        "inventory",
        name,
        "Only the checklist is deleted. The collections stay.",
        move || {
            let id = id.clone();
            let on_deleted = on_deleted.clone();
            async move {
                api::delete_inventory(&id).await?;
                on_deleted.emit(());
                Ok(())
            }
        },
    )
}

#[function_component(InventoriesPage)]
pub fn inventories_page() -> Html {
    let formats = use_formats();
    let inventories = use_whole_list(api::fetch_inventories);
    let confirm = use_state(|| None::<ConfirmRequest>);

    let view_add = |test_id: Option<&'static str>| {
        html! {
            <LinkButton
                to={Route::InventoryAdd}
                kind={ButtonKind::Main}
                icon={Icon::Plus}
                {test_id}
            >
                {"Start inventory"}
            </LinkButton>
        }
    };
    let view_row = |inventory: &InventoryDto| {
        let progress = Progress::of(&inventory.content);
        let route = Route::InventoryDetail {
            id: inventory.id.clone(),
        };
        let on_delete = {
            let confirm = confirm.clone();
            let on_reload = inventories.on_reload();
            let (id, name) = (inventory.id.clone(), inventory.name.clone());
            Callback::from(move |_: MouseEvent| {
                confirm.set(Some(delete_inventory_request(
                    &id,
                    &name,
                    on_reload.clone(),
                )));
            })
        };
        html! {
            <tr key={inventory.id.clone()} data-testid="inventory-row">
                <td class="nm"><NavLink to={route.clone()}>{ &inventory.name }</NavLink></td>
                <td data-label="Started">{ formats.timestamp_day(&inventory.created_at) }</td>
                <td>
                    <span class="share">
                        { view_progress("Progress", progress.checked as f64, progress.total as f64) }
                        { format!("{} %", progress.percent()) }
                    </span>
                </td>
                { view_row_menu(&inventory.name, "inventory-menu", html! {
                    <>
                        <NavLink to={route}>{ Icon::Checklist }{"Open"}</NavLink>
                        <hr />
                        { view_delete_entry(on_delete, "delete-inventory-btn") }
                    </>
                }) }
            </tr>
        }
    };

    html! {
        <AppLayout title="Inventories">
            <div data-testid="inventories-page">
                <PageHead
                    title="Inventories"
                    lead="Walk along your shelves and tick what is really there."
                >
                    { view_add(Some("add-inventory-btn")) }
                </PageHead>
                <section>
                    { inventories.view(
                        "inventories",
                        html! {
                            <Empty
                                title="No inventories yet"
                                text="Pick the collections to check and tick the items off on your phone."
                                test_id="inventories-empty"
                            >
                                { view_add(None) }
                            </Empty>
                        },
                        |entries| html! {
                            <NameTable columns={vec![("Started", ""), ("Progress", "")]}>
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
