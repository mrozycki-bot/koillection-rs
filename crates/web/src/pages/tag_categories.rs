use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{ButtonKind, LinkButton};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::page_head::PageHead;
use crate::components::paged_list::use_numbered_list;
use crate::components::states::Empty;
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

/// As in PHP
const CATEGORIES_PER_PAGE: usize = 15;

#[function_component(TagCategoriesPage)]
pub fn tag_categories_page() -> Html {
    let categories = use_numbered_list((), CATEGORIES_PER_PAGE, |(), page| {
        api::fetch_tag_categories(page, CATEGORIES_PER_PAGE)
    });
    let confirm = use_state(|| None::<ConfirmRequest>);

    html! {
        <AppLayout title="Tag categories">
            <div data-testid="tag-categories-page">
                <PageHead title="Tag categories" lead="A category gives its tags a color.">
                    <LinkButton
                        to={Route::TagCategoryAdd}
                        kind={ButtonKind::Main}
                        icon={Icon::Plus}
                        test_id="add-tag-category-btn"
                    >
                        {"Add tag category"}
                    </LinkButton>
                </PageHead>

                { categories.view(
                    "tag categories",
                    html! {
                        <Empty
                            title="No tag categories yet."
                            test_id="tag-categories-empty"
                        />
                    },
                    |entries| html! {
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
                                { for entries.iter().map(|cat| {
                                    let id = cat.id.clone();
                                    let del_id = cat.id.clone();
                                    let name = cat.label.clone();
                                    let confirm = confirm.clone();
                                    let reload = categories.on_reload();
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
                                                    reload.emit(());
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
                    },
                ) }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}
