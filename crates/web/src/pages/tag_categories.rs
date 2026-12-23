use koillection_shared::TagCategoryDto;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::layout::AppLayout;
use crate::router::Route;

/// Formats a stored hex color (`rrggbb` or `#rrggbb`) as a valid CSS `#rrggbb` color.
pub fn css_hex_color(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('#') {
        trimmed.to_string()
    } else {
        format!("#{trimmed}")
    }
}

#[function_component(TagCategoriesPage)]
pub fn tag_categories_page() -> Html {
    let categories = use_state(Vec::<TagCategoryDto>::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let reload = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);

    {
        let categories = categories.clone();
        let loading = loading.clone();
        let error = error.clone();
        use_effect_with(*reload, move |_| {
            loading.set(true);
            spawn_local(async move {
                match api::fetch_tag_categories().await {
                    Ok(list) => {
                        categories.set(list);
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
        <AppLayout title="Tag Categories">
            <div data-testid="tag-categories-page">
                <div class="page-header">
                    <h2>{"Tag Categories"}</h2>
                    <div class="page-actions">
                        <Link<Route> to={Route::TagCategoryAdd} classes="btn btn-primary">
                            <span data-testid="add-tag-category-btn">{"+ Add Tag Category"}</span>
                        </Link<Route>>
                    </div>
                </div>

                if let Some(ref err) = *error {
                    <div class="alert-error">{ err }</div>
                }

                if *loading {
                    <div class="empty-state">{"Loading tag categories..."}</div>
                } else if categories.is_empty() {
                    <div class="empty-state" data-testid="tag-categories-empty">
                        {"No tag categories yet."}
                    </div>
                } else {
                    <table class="entity-table" data-testid="tag-categories-list">
                        <thead>
                            <tr>
                                <th>{"Color"}</th>
                                <th>{"Label"}</th>
                                <th>{"Description"}</th>
                                <th>{"Actions"}</th>
                            </tr>
                        </thead>
                        <tbody>
                            { for categories.iter().map(|cat| {
                                let id = cat.id.clone();
                                let del_id = cat.id.clone();
                                let name = cat.label.clone();
                                let confirm = confirm.clone();
                                let reload = reload.clone();
                                let css_color = css_hex_color(&cat.color);
                                let on_delete = Callback::from(move |_| {
                                    let del_id = del_id.clone();
                                    let reload = reload.clone();
                                    confirm.set(Some(ConfirmRequest::delete(
                                        "tag category",
                                        &name,
                                        "Tags in this category are kept, but become uncategorized.",
                                        move || {
                                            let del_id = del_id.clone();
                                            let reload = reload.clone();
                                            async move {
                                                api::delete_tag_category(&del_id).await?;
                                                reload.set(*reload + 1);
                                                Ok(())
                                            }
                                        },
                                    )));
                                });
                                html! {
                                    <tr data-testid={format!("tag-category-row-{}", cat.id)}>
                                        <td>
                                            <span
                                                style={format!(
                                                    "display:inline-block;width:20px;height:20px;border-radius:4px;background:{css_color};border:1px solid rgba(0,0,0,0.15);vertical-align:middle;"
                                                )}
                                                title={css_color.clone()}
                                            />
                                        </td>
                                        <td>
                                            <Link<Route> to={Route::TagCategoryEdit { id: id.clone() }}>
                                                { &cat.label }
                                            </Link<Route>>
                                        </td>
                                        <td>{ cat.description.as_deref().unwrap_or("") }</td>
                                        <td>
                                            <div class="page-actions">
                                                <Link<Route>
                                                    to={Route::TagCategoryEdit { id }}
                                                    classes="btn btn-secondary btn-sm"
                                                >
                                                    {"Edit"}
                                                </Link<Route>>
                                                <button
                                                    type="button"
                                                    class="btn btn-danger btn-sm"
                                                    data-testid={format!("delete-tag-category-{}", cat.id)}
                                                    onclick={on_delete}
                                                >
                                                    {"Delete"}
                                                </button>
                                            </div>
                                        </td>
                                    </tr>
                                }
                            }) }
                        </tbody>
                    </table>
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}
