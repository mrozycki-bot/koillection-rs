use std::collections::HashMap;

use koillection_shared::{extract_id_from_iri, TagCategoryDto};
use yew::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::dialog::Dialog;
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::name_table::{view_delete_entry, view_row_menu, NameTable};
use crate::components::page_head::PageHead;
use crate::components::page_task::spawn_page_task;
use crate::components::paged_list::use_numbered_list;
use crate::components::states::Empty;
use crate::logic::delete_texts::tag_category_text;
use crate::logic::format::format_count;
use crate::pages::tag_category_form::TagCategoryForm;

/// Formats a stored hex color (`rrggbb` or `#rrggbb`) as a valid CSS `#rrggbb` color.
pub fn css_hex_color(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('#') {
        trimmed.to_string()
    } else {
        format!("#{trimmed}")
    }
}

/// The colour of a category in front of a name. Without a category there is only its place, so that
/// all names stand below each other.
pub fn view_colour_dot(colour: Option<&str>) -> Html {
    let style = colour.map(|colour| format!("background: {}", css_hex_color(colour)));
    html! { <i class={classes!("dot", colour.is_none().then_some("empty"))} {style} /> }
}

/// As in PHP
const CATEGORIES_PER_PAGE: usize = 15;

/// What the dialog edits.
#[derive(Clone, PartialEq)]
enum Draft {
    New,
    Saved(TagCategoryDto),
}

#[function_component(TagCategoriesPage)]
pub fn tag_categories_page() -> Html {
    let categories = use_numbered_list((), CATEGORIES_PER_PAGE, |(), page| {
        api::fetch_tag_categories(page, CATEGORIES_PER_PAGE)
    });
    // Number of tags by the id of their category, `None` until it is known
    let tag_counts = use_state(|| None::<HashMap<String, usize>>);
    let draft = use_state(|| None::<Draft>);
    let confirm = use_state(|| None::<ConfirmRequest>);

    {
        let tag_counts = tag_counts.clone();
        use_effect_with((), move |()| {
            spawn_page_task(async move {
                // Without them, the page just has no numbers
                if let Ok(tags) = api::fetch_all_tags().await {
                    let mut counts = HashMap::new();
                    for category in tags.iter().filter_map(|tag| tag.category.as_deref()) {
                        let id = extract_id_from_iri(category).to_string();
                        *counts.entry(id).or_default() += 1;
                    }
                    tag_counts.set(Some(counts));
                }
            })
        });
    }

    let on_open = |opened: Draft| {
        let draft = draft.clone();
        Callback::from(move |_: MouseEvent| draft.set(Some(opened.clone())))
    };
    let on_close = {
        let draft = draft.clone();
        Callback::from(move |()| draft.set(None))
    };
    let on_saved = {
        let on_close = on_close.clone();
        let on_reload = categories.on_reload();
        Callback::from(move |()| {
            on_close.emit(());
            on_reload.emit(());
        })
    };
    let view_add = |test_id: Option<&'static str>| {
        html! {
            <Button
                kind={ButtonKind::Main}
                icon={Icon::Plus}
                onclick={on_open(Draft::New)}
                {test_id}
            >
                {"Add category"}
            </Button>
        }
    };

    let view_row = |category: &TagCategoryDto| {
        let tags = tag_counts
            .as_ref()
            .map(|counts| counts.get(&category.id).copied().unwrap_or(0));
        let on_delete = {
            let confirm = confirm.clone();
            let on_reload = categories.on_reload();
            let category = category.clone();
            Callback::from(move |_: MouseEvent| {
                let on_reload = on_reload.clone();
                let id = category.id.clone();
                confirm.set(Some(ConfirmRequest::delete(
                    "category",
                    &category.label,
                    tag_category_text(tags),
                    move || {
                        let id = id.clone();
                        let on_reload = on_reload.clone();
                        async move {
                            api::delete_tag_category(&id).await?;
                            on_reload.emit(());
                            Ok(())
                        }
                    },
                )));
            })
        };
        html! {
            <tr key={category.id.clone()} data-testid={format!("tag-category-row-{}", category.id)}>
                <td class="nm">
                    <span class="dotted">
                        { view_colour_dot(Some(&category.color)) }
                        <span>{ &category.label }</span>
                    </span>
                </td>
                <td>{ category.description.as_deref().unwrap_or_default() }</td>
                <td class="r" data-label="Tags">{ for tags.map(format_count) }</td>
                { view_row_menu(&category.label, "tag-category-menu", html! {
                    <>
                        <button
                            type="button"
                            onclick={on_open(Draft::Saved(category.clone()))}
                            data-testid={format!("edit-tag-category-{}", category.id)}
                        >
                            { Icon::Edit }{"Edit"}
                        </button>
                        <hr />
                        { view_delete_entry(
                            on_delete,
                            format!("delete-tag-category-{}", category.id),
                        ) }
                    </>
                }) }
            </tr>
        }
    };

    html! {
        <AppLayout title="Tag categories">
            <div data-testid="tag-categories-page">
                <PageHead title="Tag categories" lead="A category gives its tags a color.">
                    { view_add(Some("add-tag-category-btn")) }
                </PageHead>
                <section>
                    { categories.view(
                        "tag categories",
                        html! {
                            <Empty
                                title="No categories yet"
                                text="Tags of the same kind can share a category, like “Genre” or “Condition”."
                                test_id="tag-categories-empty"
                            >
                                { view_add(None) }
                            </Empty>
                        },
                        |entries| html! {
                            <NameTable
                                name="Category"
                                columns={vec![("Description", ""), ("Tags", "r")]}
                                test_id="tag-categories-list"
                            >
                                { for entries.iter().map(view_row) }
                            </NameTable>
                        },
                    ) }
                </section>
                <Dialog
                    id="tag-category"
                    open={draft.is_some()}
                    title={if matches!(*draft, Some(Draft::Saved(_))) { "Edit category" } else { "Add category" }}
                    on_close={on_close.clone()}
                    test_id="tag-category-dialog"
                >
                    if let Some(ref opened) = *draft {
                        <TagCategoryForm
                            tag_category={match opened {
                                Draft::New => None,
                                Draft::Saved(category) => Some(category.clone()),
                            }}
                            in_dialog=true
                            {on_saved}
                            on_cancel={on_close}
                        />
                    }
                </Dialog>
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}
