use koillection_shared::{AdminUserCreateRequest, AdminUserDto};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use super::AdminPage;
use crate::api;
use crate::auth::AuthContext;
use crate::components::button::{Button, ButtonKind};
use crate::components::field::{view_form_buttons, Checkbox, TextField, PASSWORD_RULE};
use crate::components::form::{Form, SaveError};
use crate::components::form_state::{use_load, use_page_open};
use crate::components::page_head::PageHead;
use crate::logic::account_changes::{disk_space_mib, roles_with_admin, UserInput};
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct AdminUserFormProps {
    #[prop_or_default]
    pub id: Option<String>,
}

#[function_component(AdminUserFormPage)]
pub fn admin_user_form_page(props: &AdminUserFormProps) -> Html {
    let title = if props.id.is_some() {
        "Edit user"
    } else {
        "Add user"
    };
    html! {
        <AdminPage {title} tab={Route::AdminUsers} test_id="admin-user-form-page">
            <PageHead {title} />
            <LoadedUserForm id={props.id.clone()} />
        </AdminPage>
    }
}

#[function_component(LoadedUserForm)]
fn loaded_user_form(props: &AdminUserFormProps) -> Html {
    let id = props.id.clone();
    let loader = use_load(move || {
        let id = id.clone();
        async move {
            Ok(match id {
                Some(id) => Some(api::fetch_admin_user(&id).await?),
                None => None,
            })
        }
    });
    loader.view(|user| html! { <UserForm user={(*user).clone()} /> })
}

#[derive(Properties, PartialEq)]
struct UserFormProps {
    /// `None` for a new user.
    user: Option<AdminUserDto>,
}

#[function_component(UserForm)]
fn user_form(props: &UserFormProps) -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let saved = props.user.as_ref();
    let is_own_account = saved.is_some_and(|u| auth.user.as_ref().is_some_and(|me| me.id == u.id));

    let username = use_state(|| saved.map(|u| u.username.clone()).unwrap_or_default());
    let email = use_state(|| saved.map(|u| u.email.clone()).unwrap_or_default());
    let password = use_state(String::new);
    let disk_space_mib = use_state(|| saved.map_or_else(|| "512".to_string(), disk_space_mib));
    let enabled = use_state(|| saved.is_none_or(|u| u.enabled));
    let is_admin = use_state(|| saved.is_some_and(|u| u.is_admin));
    let saving = use_state(|| false);
    let error = use_state(|| Option::<String>::None);

    let on_submit = {
        let saved = props.user.clone();
        let username = username.clone();
        let email = email.clone();
        let password = password.clone();
        let disk_space_mib = disk_space_mib.clone();
        let enabled = enabled.clone();
        let is_admin = is_admin.clone();
        let saving = saving.clone();
        let error = error.clone();
        let navigator = navigator.clone();
        Callback::from(move |()| {
            saving.set(true);
            error.set(None);

            let input = UserInput {
                username: (*username).clone(),
                email: (*email).clone(),
                password: (*password).clone(),
                disk_space_mib: (*disk_space_mib).clone(),
                enabled: *enabled,
                is_admin: *is_admin,
            };
            let saved = saved.clone();
            let saving = saving.clone();
            let error = error.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();
            spawn_local(async move {
                let save = async {
                    if let Some(user) = saved {
                        api::update_admin_user(&user.id, &input.update_request(&user)?).await
                    } else {
                        let payload = AdminUserCreateRequest {
                            disk_space_allowed: Some(input.disk_space()?),
                            enabled: Some(input.enabled),
                            roles: Some(roles_with_admin(
                                &["ROLE_USER".to_string()],
                                input.is_admin,
                            )),
                            username: input.username,
                            email: input.email,
                            password: input.password,
                        };
                        api::create_admin_user(&payload).await
                    }
                };
                match save.await {
                    Ok(_) if page_open.get() => navigator.push(&Route::AdminUsers),
                    Ok(_) => {}
                    Err(err) => {
                        error.set(Some(err));
                        saving.set(false);
                    }
                }
            });
        })
    };
    let on_cancel = Callback::from(move |_: MouseEvent| navigator.push(&Route::AdminUsers));
    let on_text = |field: &UseStateHandle<String>| {
        let field = field.clone();
        Callback::from(move |text| field.set(text))
    };

    html! {
        <>
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="admin-user-error" />
            }
            <Form onsubmit={on_submit} test_id="admin-user-form">
                <div class="g2">
                    // The browser must not fill in the administrator's own name and password
                    <TextField
                        id="admin_user_username"
                        label="Username"
                        required=true
                        verbatim=true
                        autocomplete="off"
                        value={(*username).clone()}
                        oninput={on_text(&username)}
                        test_id="admin-user-username"
                    />
                    <TextField
                        id="admin_user_email"
                        label="Email"
                        kind="email"
                        required=true
                        autocomplete="off"
                        value={(*email).clone()}
                        oninput={on_text(&email)}
                        test_id="admin-user-email"
                    />
                    <TextField
                        id="admin_user_password"
                        label={if saved.is_some() { "New password" } else { "Password" }}
                        kind="password"
                        required={saved.is_none()}
                        optional={saved.is_some()}
                        autocomplete="new-password"
                        help={PASSWORD_RULE}
                        value={(*password).clone()}
                        oninput={on_text(&password)}
                        test_id="admin-user-password"
                    />
                    <TextField
                        id="admin_user_disk_space"
                        label="Disk space in MiB"
                        kind="number"
                        min="0"
                        required=true
                        help="For everything that the user uploads."
                        value={(*disk_space_mib).clone()}
                        oninput={on_text(&disk_space_mib)}
                        test_id="admin-user-disk-space"
                    />
                </div>
                <Checkbox
                    label="Administrator"
                    help="Can manage users and the configuration."
                    checked={*is_admin}
                    disabled={is_own_account}
                    onchange={Callback::from(move |on| is_admin.set(on))}
                    test_id="admin-user-is-admin"
                />
                if is_own_account {
                    <p class="help" data-testid="admin-user-own-role-help">
                        {"You cannot remove your own administrator role. Another administrator can do it."}
                    </p>
                }
                <Checkbox
                    label="Can sign in"
                    help="If this is off, the user is signed out and cannot sign in again. Nothing is deleted."
                    checked={*enabled}
                    onchange={Callback::from(move |on| enabled.set(on))}
                    test_id="admin-user-enabled"
                />
                { view_form_buttons(
                    html! {
                        <Button
                            kind={ButtonKind::Main}
                            submit=true
                            busy={*saving}
                            test_id="admin-user-submit"
                        >
                            { if *saving { "Saving..." } else { "Save user" } }
                        </Button>
                    },
                    on_cancel,
                    false,
                ) }
            </Form>
        </>
    }
}
