use koillection_shared::AdminUserDto;
use yew::prelude::*;

use super::AdminPage;
use crate::api;
use crate::components::button::{ButtonKind, LinkButton};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::icon::Icon;
use crate::components::marks::{view_status, StatusKind};
use crate::components::name_table::{view_delete_entry, view_row_menu, NameTable};
use crate::components::nav_link::NavLink;
use crate::components::page_head::PageHead;
use crate::components::paged_list::use_whole_list;
use crate::formats::use_formats;
use crate::logic::format::format_bytes;
use crate::router::Route;

#[function_component(AdminUsersPage)]
pub fn admin_users_page() -> Html {
    html! {
        <AdminPage title="Users" tab={Route::AdminUsers} test_id="admin-users-page">
            <Users />
        </AdminPage>
    }
}

#[function_component(Users)]
fn users() -> Html {
    let formats = use_formats();
    let users = use_whole_list(api::fetch_admin_users);
    let confirm = use_state(|| None::<ConfirmRequest>);

    let on_delete = |user: &AdminUserDto| {
        let id = user.id.clone();
        let username = user.username.clone();
        let confirm = confirm.clone();
        let on_reload = users.on_reload();
        Callback::from(move |_: MouseEvent| {
            let id = id.clone();
            let on_reload = on_reload.clone();
            confirm.set(Some(ConfirmRequest::delete(
                "user",
                &username,
                "Everything this user owns is deleted too: collections, items, wishlists, albums, tags and uploaded files.",
                move || {
                    let id = id.clone();
                    let on_reload = on_reload.clone();
                    async move {
                        api::delete_admin_user(&id).await?;
                        on_reload.emit(());
                        Ok(())
                    }
                },
            )));
        })
    };
    let view_row = |user: &AdminUserDto| {
        let edit = Route::AdminUserEdit {
            id: user.id.clone(),
        };
        let active = user.last_date_of_activity.as_deref();
        html! {
            <tr key={user.id.clone()}>
                <td class="nm"><NavLink to={edit.clone()}>{ &user.username }</NavLink><small>{ &user.email }</small></td>
                <td>
                    { if user.is_admin { "Administrator" } else { "User" } }
                    if !user.enabled {
                        <br />
                        { view_status(StatusKind::Bad, "Cannot sign in") }
                    }
                </td>
                <td class="r sizes" data-label="Disk space">
                    <span>{ format_bytes(user.used_disk_space) }</span>
                    {" "}
                    <span>
                        { format!("of {}", format_bytes(user.disk_space_allowed.max(0) as u64)) }
                    </span>
                </td>
                <td class="nowrap" data-label="Last active">
                    { active.map_or_else(|| "Never".to_string(), |day| formats.day(day)) }
                </td>
                { view_row_menu(&user.username, "user-menu", html! {
                    <>
                        <NavLink to={edit}>{ Icon::Edit }{"Edit"}</NavLink>
                        <hr />
                        if user.is_admin {
                            <p>{"Administrators cannot be deleted. Take the role away first."}</p>
                        } else {
                            { view_delete_entry(on_delete(user), "delete-user-btn") }
                        }
                    </>
                }) }
            </tr>
        }
    };

    html! {
        <>
            <PageHead title="Users">
                <LinkButton
                    to={Route::AdminUserAdd}
                    kind={ButtonKind::Main}
                    icon={Icon::Plus}
                    test_id="admin-add-user-btn"
                >
                    {"Add user"}
                </LinkButton>
            </PageHead>
            <section>
                { users.view("users", Html::default(), |all| html! {
                    <NameTable
                        columns={vec![
                            ("Role", ""),
                            ("Disk space", "r"),
                            ("Last active", ""),
                        ]}
                        test_id="admin-users-table"
                    >
                        { for all.iter().map(view_row) }
                    </NameTable>
                }) }
            </section>
            <ConfirmDialog request={confirm} />
        </>
    }
}
