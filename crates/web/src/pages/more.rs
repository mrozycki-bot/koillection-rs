use yew::prelude::*;

use crate::auth::AuthContext;
use crate::components::icon::Icon;
use crate::components::layout::{is_admin, AppLayout};
use crate::components::nav_link::NavLink;
use crate::components::page_head::PageHead;
use crate::components::sign_out::use_sign_out;
use crate::i18n::t;
use crate::navigation::{Section, MENU};

/// All entries of the menu as a page, for phones, which have no room for the menu itself.
#[function_component(MorePage)]
pub fn more_page() -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let sign_out = use_sign_out();
    let entries = auth.user.as_ref().map(|user| {
        let mut sections = MENU.concat();
        sections.extend([Section::Profile, Section::Settings]);
        if is_admin(user) {
            sections.push(Section::Admin);
        }
        let links = sections.into_iter().filter_map(|section| {
            let to = section.route(&user.features)?;
            Some(html! {
                <NavLink {to} test_id={format!("more-{}", section.id())}>
                    { section.icon() }
                    { t(&user.locale, section.label()) }
                    { Icon::Right }
                </NavLink>
            })
        });
        html! {
            <nav class="rows lines" aria-label="All pages" data-testid="more-page">
                { for links }
                <button type="button" data-testid="more-logout" onclick={sign_out.onclick.clone()}>
                    { Icon::Leave }
                    { t(&user.locale, "nav.logout") }
                </button>
            </nav>
        }
    });

    html! {
        <AppLayout title="More">
            <PageHead title="More" />
            { sign_out.view_error() }
            { for entries }
        </AppLayout>
    }
}
