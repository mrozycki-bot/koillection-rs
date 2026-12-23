use std::collections::HashMap;

use koillection_shared::{extract_id_from_iri, TagCategoryDto, TagDto};
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::layout::AppLayout;
use crate::logic::delete_texts::unused_tags_text;
use crate::pages::tag_categories::css_hex_color;
use crate::router::Route;

#[function_component(TagsPage)]
pub fn tags_page() -> Html {
    let tags = use_state(Vec::<TagDto>::new);
    let categories = use_state(Vec::<TagCategoryDto>::new);
    let search = use_state(String::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let notice = use_state(|| None::<String>);
    let reload = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);

    {
        let tags = tags.clone();
        let categories = categories.clone();
        let search_val = (*search).clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with((*reload, search_val), move |(_, q)| {
            let q = q.clone();
            loading.set(true);
            spawn_local(async move {
                let cats_res = api::fetch_tag_categories().await;
                let tags_res = api::fetch_tags(if q.is_empty() { None } else { Some(&q) }).await;

                if let Ok(cats) = cats_res {
                    categories.set(cats);
                }
                match tags_res {
                    Ok(list) => {
                        tags.set(list);
                        error.set(None);
                    }
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    let on_delete_unused = {
        let reload = reload.clone();
        let notice = notice.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let reload = reload.clone();
            let notice = notice.clone();
            let request = ConfirmRequest::new(
                "Delete unused tags?",
                "This deletes all tags that no item uses.",
                "Delete",
                move || {
                    let reload = reload.clone();
                    let notice = notice.clone();
                    async move {
                        let res = api::delete_unused_tags().await?;
                        notice.set(Some(format!("Deleted {} unused tag(s).", res.deleted)));
                        reload.set(*reload + 1);
                        Ok(())
                    }
                },
            )
            .with_count(|| async { Ok(unused_tags_text(&api::fetch_unused_tags().await?)) });
            confirm.set(Some(request));
        })
    };

    let cat_map: HashMap<String, &TagCategoryDto> =
        categories.iter().map(|c| (c.id.clone(), c)).collect();

    // Group tags by category (categorized first in category order, then uncategorized)
    let mut grouped: Vec<(Option<&TagCategoryDto>, Vec<&TagDto>)> = Vec::new();
    for cat in categories.iter() {
        let cat_tags: Vec<&TagDto> = tags
            .iter()
            .filter(|t| {
                t.category
                    .as_deref()
                    .map(extract_id_from_iri)
                    .is_some_and(|cid| cid == cat.id)
            })
            .collect();
        if !cat_tags.is_empty() {
            grouped.push((Some(cat), cat_tags));
        }
    }
    let uncategorized: Vec<&TagDto> = tags
        .iter()
        .filter(|t| {
            t.category
                .as_deref()
                .map(extract_id_from_iri)
                .is_none_or(|cid| !cat_map.contains_key(cid))
        })
        .collect();
    if !uncategorized.is_empty() {
        grouped.push((None, uncategorized));
    }

    html! {
        <AppLayout title="Tags">
            <div data-testid="tags-page">
                <div class="page-header">
                    <h2>{"Tags"}</h2>
                    <div class="page-actions">
                        <Link<Route> to={Route::TagCategories} classes="btn btn-secondary">
                            {"Manage Categories"}
                        </Link<Route>>
                        <button
                            type="button"
                            class="btn btn-secondary"
                            data-testid="delete-unused-tags-btn"
                            onclick={on_delete_unused}
                        >
                            {"Delete Unused Tags"}
                        </button>
                        <Link<Route> to={Route::TagAdd} classes="btn btn-primary">
                            <span data-testid="add-tag-btn">{"+ Add Tag"}</span>
                        </Link<Route>>
                    </div>
                </div>

                <div class="form-group" style="max-width:360px;margin-bottom:1rem;">
                    <input
                        type="text"
                        placeholder="Filter tags..."
                        data-testid="tags-search-input"
                        value={(*search).clone()}
                        oninput={{
                            let search = search.clone();
                            Callback::from(move |e: InputEvent| {
                                let input: HtmlInputElement = e.target_unchecked_into();
                                search.set(input.value());
                            })
                        }}
                    />
                </div>

                if let Some(ref msg) = *notice {
                    <div class="card" style="margin-bottom:1rem;padding:0.75rem 1rem;" data-testid="tags-notice">
                        { msg }
                    </div>
                }

                if let Some(ref err) = *error {
                    <div class="alert-error">{ err }</div>
                }

                if *loading {
                    <div class="empty-state">{"Loading tags..."}</div>
                } else if tags.is_empty() {
                    <div class="empty-state" data-testid="tags-empty">
                        {"No tags yet."}
                    </div>
                } else {
                    <div data-testid="tags-list">
                        { for grouped.into_iter().map(|(cat_opt, group_tags)| {
                            let (group_label, border_color) = match cat_opt {
                                Some(c) => (c.label.clone(), css_hex_color(&c.color)),
                                None => ("Uncategorized".to_string(), "#94a3b8".to_string()),
                            };
                            html! {
                                <div class="card" style="margin-bottom:1rem;">
                                    <h3 style="display:flex;align-items:center;gap:0.5rem;margin-bottom:0.75rem;">
                                        <span style={format!(
                                            "display:inline-block;width:12px;height:12px;border-radius:50%;background:{border_color};"
                                        )} />
                                        { group_label }
                                    </h3>
                                    <div style="display:flex;flex-wrap:wrap;gap:0.5rem;">
                                        { for group_tags.into_iter().map(|tag| {
                                            let tid = tag.id.clone();
                                            html! {
                                                <Link<Route>
                                                    to={Route::TagDetail { id: tid }}
                                                    classes="btn btn-secondary btn-sm"
                                                >
                                                    <span
                                                        data-testid={format!("tag-chip-{}", tag.id)}
                                                        style={format!(
                                                            "border-left:4px solid {border_color};padding-left:0.4rem;"
                                                        )}
                                                    >
                                                        { &tag.label }
                                                    </span>
                                                </Link<Route>>
                                            }
                                        }) }
                                    </div>
                                </div>
                            }
                        }) }
                    </div>
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}
