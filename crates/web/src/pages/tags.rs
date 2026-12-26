use koillection_shared::TagUsageDto;
use web_sys::HtmlInputElement;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::layout::AppLayout;
use crate::components::nav_link::NavLink;
use crate::components::paged_list::{title_with_count, use_numbered_list};
use crate::components::states::Empty;
use crate::logic::delete_texts::unused_tags_text;
use crate::logic::format::{format_percentage, truncate};
use crate::logic::paging::Page;
use crate::pages::tag_categories::css_hex_color;
use crate::router::Route;

/// As in PHP
const TAGS_PER_PAGE: usize = 15;

struct TagRow {
    tag: TagUsageDto,
    /// Share of all items that have the tag
    percentage: String,
}

#[function_component(TagsPage)]
pub fn tags_page() -> Html {
    let search = use_state(String::new);
    let tags = use_numbered_list(
        (*search).clone(),
        TAGS_PER_PAGE,
        |label: String, page| async move {
            let list = api::fetch_tag_usage(&label, page, TAGS_PER_PAGE).await?;
            let total_items = list.total_items;
            let rows = list.tags.into_iter().map(|tag| TagRow {
                percentage: format_percentage(tag.item_count, total_items),
                tag,
            });
            Ok(Page {
                entries: rows.collect(),
                total: usize::try_from(list.total).unwrap_or(usize::MAX),
            })
        },
    );
    let notice = use_state(|| None::<String>);
    let confirm = use_state(|| None::<ConfirmRequest>);

    let on_delete_unused = {
        let reload = tags.on_reload();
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
                        reload.emit(());
                        Ok(())
                    }
                },
            )
            .with_count(|| async { Ok(unused_tags_text(&api::fetch_unused_tags().await?)) });
            confirm.set(Some(request));
        })
    };

    html! {
        <AppLayout title="Tags">
            <div data-testid="tags-page">
                <div class="page-header">
                    <h1>{ title_with_count("Tags", tags.total()) }</h1>
                    <div class="page-actions">
                        <NavLink to={Route::TagCategories} class="btn" test_id="nav-tag-categories">
                            {"Tag categories"}
                        </NavLink>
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

                { tags.view(
                    "tags",
                    html! {
                        <Empty
                            title={if search.trim().is_empty() { "No tags yet." } else { "No tags match the filter." }}
                            test_id="tags-empty"
                        />
                    },
                    view_tags,
                ) }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

fn view_tags(rows: &[TagRow]) -> Html {
    html! {
        <table class="entity-table" data-testid="tags-list">
            <thead>
                <tr>
                    <th>{"Name"}</th>
                    <th>{"Category"}</th>
                    <th>{"Description"}</th>
                    <th>{"Items"}</th>
                </tr>
            </thead>
            <tbody>
                { for rows.iter().map(|TagRow { tag, percentage }| html! {
                    <tr key={tag.id.clone()} data-testid="tag-row">
                        <td>
                            <Link<Route> to={Route::TagDetail { id: tag.id.clone() }}>
                                <span data-testid={format!("tag-chip-{}", tag.id)}>{ &tag.label }</span>
                            </Link<Route>>
                        </td>
                        <td>
                            if let Some(ref category) = tag.category {
                                <span style={format!(
                                    "border-left:4px solid {};padding-left:0.4rem;",
                                    css_hex_color(&category.color)
                                )}>
                                    { &category.label }
                                </span>
                            }
                        </td>
                        <td>{ tag.description.as_deref().map(|text| truncate(text, 200)).unwrap_or_default() }</td>
                        <td>{ format!("{} ({percentage})", tag.item_count) }</td>
                    </tr>
                }) }
            </tbody>
        </table>
    }
}
