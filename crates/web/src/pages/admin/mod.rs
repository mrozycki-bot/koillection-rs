//! The administration of the instance.

use yew::prelude::*;

use crate::auth::AuthContext;
use crate::components::layout::AppLayout;
use crate::components::states::{Message, MessageKind};
use crate::components::tabs::{Tab, Tabs};
use crate::router::Route;

mod configuration;
mod errors;
mod overview;
mod user_form;
mod users;

pub use configuration::AdminConfigurationPage;
pub use errors::{AdminErrorDetailPage, AdminErrorsPage};
pub use overview::AdminDashboardPage;
pub use user_form::AdminUserFormPage;
pub use users::AdminUsersPage;

#[derive(Properties, PartialEq)]
struct AdminPageProps {
    title: AttrValue,
    /// The tab that the page belongs to.
    tab: Route,
    test_id: &'static str,
    children: Html,
}

/// Shows its content only to administrators. The content must load its data itself, so that nothing
/// is requested for others.
#[function_component(AdminPage)]
fn admin_page(props: &AdminPageProps) -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let is_admin = auth
        .user
        .as_ref()
        .is_some_and(|user| user.roles.iter().any(|role| role == "ROLE_ADMIN"));
    let tab = |to, label, test_id| Tab { to, label, test_id };
    let tabs = vec![
        tab(Route::AdminDashboard, "Overview", "admin-tab-overview"),
        tab(Route::AdminUsers, "Users", "admin-tab-users"),
        tab(
            Route::AdminConfiguration,
            "Configuration",
            "admin-tab-configuration",
        ),
        tab(Route::AdminErrors, "Errors", "admin-tab-errors"),
    ];
    html! {
        <AppLayout title={props.title.clone()}>
            if is_admin {
                <Tabs
                    label="Administration"
                    {tabs}
                    current={props.tab.clone()}
                    test_id="admin-tabs"
                />
            }
            <div data-testid={props.test_id}>
                if is_admin {
                    { props.children.clone() }
                } else {
                    <h1>{ &props.title }</h1>
                    <Message kind={MessageKind::Error} test_id="admin-forbidden">
                        {"Only administrators can see this page."}
                    </Message>
                }
            </div>
        </AppLayout>
    }
}
