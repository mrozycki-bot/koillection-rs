use koillection_shared::{Feature, LogDto};
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlSelectElement;
use yew::prelude::*;

use crate::api;
use crate::components::features::IfFeature;
use crate::components::layout::AppLayout;
use crate::logic::format::short_class_label;

#[function_component(HistoryPage)]
pub fn history_page() -> Html {
    let logs = use_state(Vec::<LogDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let filter_type = use_state(String::new);
    let filter_class = use_state(String::new);
    let page = use_state(|| 1u64);

    {
        let logs = logs.clone();
        let loading = loading.clone();
        let error = error.clone();
        let t = (*filter_type).clone();
        let c = (*filter_class).clone();
        let p = *page;

        use_effect_with((t, c, p), move |(t, c, p)| {
            let t = t.clone();
            let c = c.clone();
            let p = *p;
            loading.set(true);
            spawn_local(async move {
                match api::fetch_logs(
                    if t.is_empty() { None } else { Some(t.as_str()) },
                    if c.is_empty() { None } else { Some(c.as_str()) },
                    p,
                )
                .await
                {
                    Ok(list) => {
                        logs.set(list);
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
                                let page = page.clone();
                                Callback::from(move |e: Event| {
                                    let sel: HtmlSelectElement = e.target_unchecked_into();
                                    filter_type.set(sel.value());
                                    page.set(1);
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
                                let page = page.clone();
                                Callback::from(move |e: Event| {
                                    let sel: HtmlSelectElement = e.target_unchecked_into();
                                    filter_class.set(sel.value());
                                    page.set(1);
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

                if let Some(ref err) = *error {
                    <div class="alert-error">{ err }</div>
                }

                if *loading {
                    <div class="empty-state">{"Loading history..."}</div>
                } else if logs.is_empty() {
                    <div class="empty-state">{"No history entries found."}</div>
                } else {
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
                                { for logs.iter().map(|entry| {
                                    let action = entry.log_type.as_deref().unwrap_or("event");
                                    html! {
                                        <tr data-testid="history-row">
                                            <td>{ &entry.logged_at }</td>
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

                    <div style="display:flex;gap:0.5rem;margin-top:1rem;justify-content:flex-end;">
                        if *page > 1 {
                            <button
                                type="button"
                                class="btn btn-secondary btn-sm"
                                onclick={{
                                    let page = page.clone();
                                    Callback::from(move |_| page.set((*page).saturating_sub(1).max(1)))
                                }}
                            >
                                {"Previous"}
                            </button>
                        }
                        if logs.len() >= 50 {
                            <button
                                type="button"
                                class="btn btn-secondary btn-sm"
                                onclick={{
                                    let page = page.clone();
                                    Callback::from(move |_| page.set(*page + 1))
                                }}
                            >
                                {"Next"}
                            </button>
                        }
                    </div>
                }
            </div>
        </AppLayout>
    }
}
