use koillection_shared::TagUsageDto;
use yew::prelude::*;

use crate::api;
use crate::components::button::{ButtonKind, LinkButton};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::marks::view_progress;
use crate::components::menu::Menu;
use crate::components::name_filter::{use_name_filter, view_no_match};
use crate::components::name_table::{view_delete_entry, view_row_menu, NameTable};
use crate::components::nav_link::NavLink;
use crate::components::page_head::PageHead;
use crate::components::paged_list::use_numbered_list;
use crate::components::states::Empty;
use crate::components::toast::use_toaster;
use crate::formats::use_formats;
use crate::i18n::Counted;
use crate::logic::delete_texts::unused_tags_text;
use crate::logic::format::{format_count, format_percentage, truncate};
use crate::logic::paging::Page;
use crate::pages::tag_categories::view_colour_dot;
use crate::pages::tag_detail::delete_tag_request;
use crate::router::Route;

/// As in PHP
const TAGS_PER_PAGE: usize = 15;

struct TagRow {
    tag: TagUsageDto,
    total_items: u64,
}

#[function_component(TagsPage)]
pub fn tags_page() -> Html {
    let formats = use_formats();
    let toaster = use_toaster();
    let filter = use_name_filter();
    // The number of tags without a filter
    let count = use_state_eq(|| None::<usize>);
    let tags = use_numbered_list(
        filter.applied().to_string(),
        TAGS_PER_PAGE,
        |label: String, page| async move {
            let list = api::fetch_tag_usage(&label, page, TAGS_PER_PAGE).await?;
            let total_items = list.total_items;
            let rows = list.tags.into_iter().map(|tag| TagRow { tag, total_items });
            Ok(Page {
                entries: rows.collect(),
                total: usize::try_from(list.total).unwrap_or(usize::MAX),
            })
        },
    );
    let confirm = use_state(|| None::<ConfirmRequest>);
    {
        let count = count.clone();
        let total = tags.total().filter(|_| filter.applied().is_empty());
        use_effect_with(total, move |total| {
            if total.is_some() {
                count.set(*total);
            }
        });
    }

    let on_delete_unused = {
        let reload = tags.on_reload();
        let confirm = confirm.clone();
        let formats = formats.clone();
        Callback::from(move |_: MouseEvent| {
            let reload = reload.clone();
            let toaster = toaster.clone();
            let formats = formats.clone();
            let request = ConfirmRequest::new(
                "Delete unused tags?",
                "This deletes all tags that no item uses.",
                "Delete",
                move || {
                    let reload = reload.clone();
                    let toaster = toaster.clone();
                    let formats = formats.clone();
                    async move {
                        let deleted = api::delete_unused_tags().await?.deleted;
                        let tags = formats.count(Counted::Tags, deleted as i64);
                        toaster.show(format!("{tags} deleted."));
                        reload.emit(());
                        Ok(())
                    }
                },
            )
            .with_count(|| async { Ok(unused_tags_text(&api::fetch_unused_tags().await?)) });
            confirm.set(Some(request));
        })
    };

    let view_add = |test_id: Option<&'static str>| {
        html! {
            <LinkButton to={Route::TagAdd} kind={ButtonKind::Main} icon={Icon::Plus} {test_id}>
                {"Add tag"}
            </LinkButton>
        }
    };
    let facts = count.map(|count| formats.count(Counted::Tags, count as i64).to_html());
    let is_empty = *count == Some(0);
    let empty = if is_empty {
        html! {
            <Empty
                title="No tags yet"
                text="Tags connect items across collections, like “signed” or “folk”."
                test_id="tags-empty"
            >
                { view_add(None) }
            </Empty>
        }
    } else {
        view_no_match()
    };
    let view_rows = |rows: &[TagRow]| {
        html! {
            <NameTable
                name="Tag"
                columns={vec![("Category", ""), ("Items", "r"), ("Share of all items", "hx")]}
                test_id="tags-list"
            >
                { for rows.iter().map(|row| {
                    let on_delete = {
                        let confirm = confirm.clone();
                        let on_deleted = tags.on_reload();
                        let tag = row.tag.clone();
                        Callback::from(move |_: MouseEvent| {
                            confirm.set(Some(delete_tag_request(
                                &tag.id,
                                &tag.label,
                                Some(tag.item_count as i64),
                                on_deleted.clone(),
                            )));
                        })
                    };
                    view_row(row, on_delete)
                }) }
            </NameTable>
        }
    };

    html! {
        <AppLayout title="Tags">
            <div data-testid="tags-page">
                <PageHead title="Tags" facts={facts.into_iter().collect::<Vec<_>>()}>
                    { view_add(Some("add-tag-btn")) }
                    <LinkButton
                        to={Route::TagCategories}
                        icon={Icon::Folder}
                        test_id="nav-tag-categories"
                    >
                        {"Categories"}
                    </LinkButton>
                    if !is_empty {
                        <Menu
                            label={html! { <>{ Icon::More }<span class="sr">{"More actions"}</span></> }}
                            from_left=true
                            test_id="tags-menu"
                        >
                            <button
                                type="button"
                                class="red"
                                onclick={on_delete_unused}
                                data-testid="delete-unused-tags-btn"
                            >
                                { Icon::Delete }{"Delete unused tags"}
                            </button>
                        </Menu>
                        { filter.view_with_test_id("Filter tags", "tags-search-input") }
                    }
                </PageHead>
                <section>{ tags.view("tags", empty, view_rows) }</section>
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

fn view_row(row: &TagRow, on_delete: Callback<MouseEvent>) -> Html {
    let TagRow { tag, total_items } = row;
    let description = tag.description.as_deref().filter(|text| !text.is_empty());
    html! {
        <tr key={tag.id.clone()} data-testid="tag-row">
            <td class="nm">
                <NavLink
                    to={Route::TagDetail { id: tag.id.clone() }}
                    test_id={format!("tag-chip-{}", tag.id)}
                >
                    { view_colour_dot(tag.category.as_ref().map(|category| &*category.color)) }
                    { &tag.label }
                </NavLink>
                if let Some(description) = description {
                    <small>{ truncate(description, 200) }</small>
                }
            </td>
            <td>{ for tag.category.as_ref().map(|category| &category.label) }</td>
            <td class="r" data-label="Items">{ format_count(tag.item_count as usize) }</td>
            <td class="hx">
                <span class="share">
                    { view_progress(
                        "Share of all items",
                        tag.item_count as f64,
                        *total_items as f64,
                    ) }
                    { format_percentage(tag.item_count, *total_items) }
                </span>
            </td>
            { view_row_menu(&tag.label, "tag-menu", html! {
                <>
                    <NavLink
                        to={Route::TagEdit { id: tag.id.clone() }}
                        test_id="edit-tag-btn"
                    >
                        { Icon::Edit }{"Edit"}
                    </NavLink>
                    <hr />
                    { view_delete_entry(on_delete, "delete-tag-btn") }
                </>
            }) }
        </tr>
    }
}
