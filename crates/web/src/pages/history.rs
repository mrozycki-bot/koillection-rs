use koillection_shared::Feature;
use web_sys::HtmlSelectElement;
use yew::prelude::*;

use crate::api;
use crate::components::features::IfFeature;
use crate::components::layout::AppLayout;
use crate::components::paged_list::use_numbered_list;
use crate::formats::use_formats;
use crate::logic::format::short_class_label;

const LOGS_PER_PAGE: usize = 50;

#[function_component(HistoryPage)]
pub fn history_page() -> Html {
    let formats = use_formats();
    let filter_type = use_state(String::new);
    let filter_class = use_state(String::new);
    let logs = use_numbered_list(
        ((*filter_type).clone(), (*filter_class).clone()),
        LOGS_PER_PAGE,
        |(log_type, class): (String, String), page| {
            api::fetch_logs(&log_type, &class, page, LOGS_PER_PAGE)
        },
    );

    html! {
        <AppLayout title="History">
            <div data-testid="history-page">
                <div class="page-header">
                    <h2>{"History"}</h2>
                    <div class="page-actions" style="display:flex;gap:0.5rem;">
                        <select
                            data-testid="history-type-filter"
                            value={(*filter_type).clone()}
                            onchange={{
                                let filter_type = filter_type.clone();
                                Callback::from(move |e: Event| {
                                    let sel: HtmlSelectElement = e.target_unchecked_into();
                                    filter_type.set(sel.value());
                                })
                            }}
                        >
                            <option value="">{"All actions"}</option>
                            <option value="create">{"Create"}</option>
                            <option value="delete">{"Delete"}</option>
                        </select>

                        <select
                            data-testid="history-class-filter"
                            value={(*filter_class).clone()}
                            onchange={{
                                let filter_class = filter_class.clone();
                                Callback::from(move |e: Event| {
                                    let sel: HtmlSelectElement = e.target_unchecked_into();
                                    filter_class.set(sel.value());
                                })
                            }}
                        >
                            <option value="">{"All entities"}</option>
                            <option value="collection">{"Collection"}</option>
                            <option value="item">{"Item"}</option>
                            <IfFeature feature={Feature::Tags}>
                                <option value="tag">{"Tag"}</option>
                                <option value="tag_category">{"Tag Category"}</option>
                            </IfFeature>
                            <IfFeature feature={Feature::Wishlists}>
                                <option value="wishlist">{"Wishlist"}</option>
                                <option value="wish">{"Wish"}</option>
                            </IfFeature>
                            <IfFeature feature={Feature::Albums}>
                                <option value="album">{"Album"}</option>
                                <option value="photo">{"Photo"}</option>
                            </IfFeature>
                            <option value="inventory">{"Inventory"}</option>
                            <option value="template">{"Template"}</option>
                            <option value="choice_list">{"Choice List"}</option>
                        </select>
                    </div>
                </div>

                { logs.view(
                    "history",
                    html! {
                        <div class="empty-state">{"No history entries found."}</div>
                    },
                    |entries| html! {
                        <div class="card">
                            <table class="data-table">
                                <thead>
                                    <tr>
                                        <th>{"Date"}</th>
                                        <th>{"Action"}</th>
                                        <th>{"Type"}</th>
                                        <th>{"Object"}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    { for entries.iter().map(|entry| {
                                        let action = entry.log_type.as_deref().unwrap_or("event");
                                        html! {
                                            <tr data-testid="history-row">
                                                <td>{ formats.timestamp(&entry.logged_at) }</td>
                                                <td>
                                                    <span class="badge">{ action }</span>
                                                </td>
                                                <td>{ short_class_label(&entry.object_class) }</td>
                                                <td>
                                                    { &entry.object_label }
                                                    if entry.object_deleted {
                                                        <span style="opacity:0.6;margin-left:0.4rem;">{"(deleted)"}</span>
                                                    }
                                                </td>
                                            </tr>
                                        }
                                    }) }
                                </tbody>
                            </table>
                        </div>
                    },
                ) }
            </div>
        </AppLayout>
    }
}
