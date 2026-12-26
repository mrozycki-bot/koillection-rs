use koillection_shared::{AdminDashboardDto, AdminRefreshCachesResultDto};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use super::AdminPage;
use crate::api;
use crate::components::button::Button;
use crate::components::form_state::use_load;
use crate::components::icon::Icon;
use crate::components::marks::view_progress;
use crate::components::page_head::PageHead;
use crate::components::states::{Message, MessageKind};
use crate::logic::format::format_bytes;
use crate::router::Route;

#[function_component(AdminDashboardPage)]
pub fn admin_dashboard_page() -> Html {
    html! {
        <AdminPage
            title="Administration"
            tab={Route::AdminDashboard}
            test_id="admin-dashboard-page"
        >
            <Overview />
        </AdminPage>
    }
}

#[function_component(Overview)]
fn overview() -> Html {
    let dashboard = use_load(api::fetch_admin_dashboard);
    let refreshing = use_state(|| false);
    let refreshed = use_state(|| None::<Result<AdminRefreshCachesResultDto, String>>);

    let on_refresh_caches = {
        let refreshing = refreshing.clone();
        let refreshed = refreshed.clone();
        Callback::from(move |_: MouseEvent| {
            refreshing.set(true);
            refreshed.set(None);
            let refreshing = refreshing.clone();
            let refreshed = refreshed.clone();
            spawn_local(async move {
                refreshed.set(Some(api::admin_refresh_caches().await));
                refreshing.set(false);
            });
        })
    };
    let version = dashboard.ready().map(|dashboard| {
        html! {
            <span data-testid="admin-version-card">
                { format!("Version: {}", dashboard.current_version) }
            </span>
        }
    });

    html! {
        <>
            <PageHead title="Administration" facts={version.into_iter().collect::<Vec<_>>()}>
                <Button
                    icon={Icon::Reload}
                    busy={*refreshing}
                    onclick={on_refresh_caches}
                    test_id="admin-refresh-caches-btn"
                >
                    { if *refreshing { "Refreshing..." } else { "Refresh caches" } }
                </Button>
                <a
                    class="btn"
                    href="/api/admin/export/images"
                    data-testid="admin-export-images-link"
                >
                    { Icon::Download }{"Export all images"}
                </a>
            </PageHead>
            { match &*refreshed {
                Some(Ok(result)) => html! {
                    <Message kind={MessageKind::Ok} test_id="admin-refresh-caches-success">
                        { format!(
                            "Caches refreshed. Users: {}, collections: {}, wishlists: {}, albums: {}.",
                            result.users_refreshed,
                            result.collections_refreshed,
                            result.wishlists_refreshed,
                            result.albums_refreshed
                        ) }
                    </Message>
                },
                Some(Err(err)) => html! {
                    <Message kind={MessageKind::Error}>
                        { format!("The caches could not be refreshed: {err}") }
                    </Message>
                },
                None => Html::default(),
            } }
            { dashboard.view(|dashboard| view_dashboard(&dashboard)) }
        </>
    }
}

fn view_dashboard(dashboard: &AdminDashboardDto) -> Html {
    let counts = [
        (dashboard.users_count, "user", "users"),
        (dashboard.collections_count, "collection", "collections"),
        (dashboard.items_count, "item", "items"),
        (dashboard.data_count, "field", "fields"),
        (dashboard.tags_count, "tag", "tags"),
        (
            dashboard.tag_categories_count,
            "tag category",
            "tag categories",
        ),
        (dashboard.wishlists_count, "wishlist", "wishlists"),
        (dashboard.wishes_count, "wish", "wishes"),
        (dashboard.albums_count, "album", "albums"),
        (dashboard.photos_count, "photo", "photos"),
        (dashboard.templates_count, "template", "templates"),
        (dashboard.scrapers_count, "scraper", "scrapers"),
        (dashboard.errors_count, "error", "errors"),
    ];
    let allowed = dashboard.available_disk_space_bytes.max(0);
    html! {
        <>
            <div class="kpi" data-testid="admin-counts-grid">
                { for counts.into_iter().map(|(count, one, many)| html! {
                    <div>
                        <b>{ count }</b>
                        <span>{ if count == 1 { one } else { many } }</span>
                    </div>
                }) }
            </div>
            <section class="narrow">
                <h2>{"Disk space"}</h2>
                { view_progress(
                    "Disk space used by uploads",
                    dashboard.used_disk_space_bytes as f64,
                    allowed as f64,
                ) }
                <p class="help">
                    { format!(
                        "The uploads of all users take {} of the {} that they may use together.",
                        format_bytes(dashboard.used_disk_space_bytes),
                        format_bytes(allowed as u64)
                    ) }
                </p>
            </section>
        </>
    }
}
