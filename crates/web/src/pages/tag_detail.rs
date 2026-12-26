use koillection_shared::{
    extract_id_from_iri, DisplayConfigurationPatch, DisplayConfigurationSpaDto, ItemDto,
    TagCategoryDto, TagDto,
};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::display_dialog::{DisplayDialog, DisplayPart, ModeSwitch};
use crate::components::entry_grid::{view_cover, view_item_grid};
use crate::components::entry_table::{EntryRow, EntryTable};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::list_options::OptionsOf;
use crate::components::marks::view_visibility;
use crate::components::menu::Menu;
use crate::components::name_table::view_delete_entry;
use crate::components::page_head::{PageHead, SectionHead};
use crate::components::page_task::spawn_page_task;
use crate::components::paged_list::use_paged_list;
use crate::components::states::{Empty, LoadError, Message, MessageKind, Outline, Skeleton};
use crate::formats::use_formats;
use crate::i18n::Counted;
use crate::logic::delete_texts::tag_text;
use crate::logic::display_settings::{changed_mode_patch, ListOptions};
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct TagDetailProps {
    pub id: String,
}

#[function_component(TagDetailPage)]
pub fn tag_detail_page(props: &TagDetailProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let formats = use_formats();
    let tag = use_state(|| None::<TagDto>);
    let category = use_state(|| None::<TagCategoryDto>);
    let items = use_paged_list::<ItemDto>();
    let display_config = use_state(|| None::<DisplayConfigurationSpaDto>);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let mode_error = use_state(|| None::<String>);
    let show_config = use_state(|| false);
    let saving = use_state(|| false);
    let save_error = use_state(|| None::<String>);
    let reload_trigger = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);

    {
        let tag = tag.clone();
        let category = category.clone();
        let items = items.clone();
        let display_config = display_config.clone();
        let loading = loading.clone();
        let error = error.clone();
        use_effect_with((props.id.clone(), *reload_trigger), move |(id, _)| {
            let id = id.clone();
            spawn_page_task(async move {
                let found = match api::fetch_tag(&id).await {
                    Ok(found) => found,
                    Err(err) => {
                        error.set(Some(err));
                        tag.set(None);
                        loading.set(false);
                        return;
                    }
                };
                // Without the category and the settings, the page still shows the items
                let of_tag = match found.category.as_deref().map(extract_id_from_iri) {
                    Some(id) => api::fetch_tag_category(id).await.ok(),
                    None => None,
                };
                category.set(of_tag);
                let config = api::fetch_tag_display_config(&id).await.ok();
                display_config.set(config.clone());
                tag.set(Some(found));
                error.set(None);
                items
                    .replace(move |page| {
                        api::fetch_tag_items(
                            &id,
                            config.as_ref().and_then(|c| c.sorting_property.as_deref()),
                            config.as_ref().map(|c| c.sorting_direction.as_str()),
                            page,
                        )
                    })
                    .await;
                loading.set(false);
            })
        });
    }

    let on_reload = {
        let reload_trigger = reload_trigger.clone();
        Callback::from(move |()| reload_trigger.set(*reload_trigger + 1))
    };
    let on_delete = {
        let tag = tag.clone();
        let items = items.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let Some(found) = &*tag else { return };
            let navigator = navigator.clone();
            confirm.set(Some(delete_tag_request(
                &found.id,
                &found.label,
                items.list().total().map(|total| total as i64),
                Callback::from(move |()| navigator.push(&Route::Tags)),
            )));
        })
    };

    let set_config_open = |open: bool| {
        let show_config = show_config.clone();
        let save_error = save_error.clone();
        Callback::from(move |()| {
            save_error.set(None);
            show_config.set(open);
        })
    };
    let on_save_config = {
        let display_config = display_config.clone();
        let show_config = show_config.clone();
        let saving = saving.clone();
        let save_error = save_error.clone();
        let on_reload = on_reload.clone();
        Callback::from(move |mut patches: Vec<DisplayConfigurationPatch>| {
            let (Some(config), Some(patch)) = (&*display_config, patches.pop()) else {
                return;
            };
            let id = config.id.clone();
            let show_config = show_config.clone();
            let saving = saving.clone();
            let save_error = save_error.clone();
            let on_reload = on_reload.clone();
            saving.set(true);
            spawn_local(async move {
                match api::update_display_config(&id, &patch).await {
                    Ok(_) => {
                        save_error.set(None);
                        show_config.set(false);
                        on_reload.emit(());
                    }
                    Err(err) => save_error.set(Some(err)),
                }
                saving.set(false);
            });
        })
    };
    let on_mode = {
        let display_config = display_config.clone();
        let mode_error = mode_error.clone();
        Callback::from(move |mode: &'static str| {
            let Some(saved) = (*display_config).clone() else {
                return;
            };
            let Some(patch) = changed_mode_patch(&saved.display_mode, mode) else {
                return;
            };
            display_config.set(Some(DisplayConfigurationSpaDto {
                display_mode: mode.to_string(),
                ..saved.clone()
            }));
            let display_config = display_config.clone();
            let mode_error = mode_error.clone();
            spawn_local(async move {
                match api::update_display_config(&saved.id, &patch).await {
                    Ok(_) => mode_error.set(None),
                    Err(err) => {
                        display_config.set(Some(saved));
                        mode_error.set(Some(err));
                    }
                }
            });
        })
    };

    let title = tag
        .as_ref()
        .map_or_else(|| "Tag".to_string(), |found| found.label.clone());
    let mode = display_config
        .as_ref()
        .map_or("grid", |config| config.display_mode.as_str());
    let heading = display_config
        .as_ref()
        .and_then(|config| config.label.clone())
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| "Items".to_string());

    let view_head = |found: &TagDto| {
        let mut facts = Vec::new();
        if let Some(total) = items.list().total() {
            facts.push(formats.count(Counted::Items, total as i64).to_html());
        }
        if let Some(category) = &*category {
            facts.push(html! {
                <span data-testid="tag-category-badge">
                    { format!("Category: {}", category.label) }
                </span>
            });
        }
        facts.push(view_visibility(&found.visibility));
        let image = found
            .image_small_thumbnail
            .as_deref()
            .or(found.image.as_deref());
        html! {
            <PageHead
                title={found.label.clone()}
                title_test_id="tag-label"
                cover={image.map(|image| view_cover(Some(image), &found.label, None))}
                {facts}
            >
                <LinkButton
                    to={Route::TagEdit { id: found.id.clone() }}
                    kind={ButtonKind::Main}
                    icon={Icon::Edit}
                    test_id="edit-tag-btn"
                >
                    {"Edit"}
                </LinkButton>
                <Button
                    icon={Icon::Sliders}
                    disabled={display_config.is_none()}
                    onclick={set_config_open(true).reform(|_: MouseEvent| ())}
                    test_id="tag-display-config-btn"
                >
                    {"Display"}
                </Button>
                <Menu
                    label={html! { <>{ Icon::More }<span class="sr">{"More actions"}</span></> }}
                    from_left=true
                    test_id="tag-menu"
                >
                    { view_delete_entry(on_delete, "delete-tag-btn") }
                </Menu>
            </PageHead>
        }
    };
    let view_items = |items: &[ItemDto]| {
        if mode == "list" {
            let row = |item: &ItemDto| {
                let route = Route::ItemDetail {
                    id: item.id.clone(),
                };
                EntryRow::item(item, route)
            };
            html! {
                <EntryTable
                    test_id="tag-items-list"
                    row_test_id="item-row"
                    options={ListOptions::default()}
                    rows={items.iter().map(row).collect::<Vec<_>>()}
                />
            }
        } else {
            let route = |id| Route::ItemDetail { id };
            html! {
                <div data-testid="tag-items-grid">
                    { view_item_grid(items, &ListOptions::default(), true, route, &formats) }
                </div>
            }
        }
    };

    html! {
        <AppLayout {title}>
            <div data-testid="tag-detail">
                if let Some(ref err) = *error {
                    <LoadError
                        text={format!("The tag could not be loaded: {err}")}
                        on_retry={on_reload}
                        test_id="tag-detail-error"
                    />
                } else if let Some(found) = (*tag).as_ref().filter(|_| !*loading) {
                    { view_head(found) }
                    if let Some(text) = found.description.as_ref().filter(|text| !text.trim().is_empty()) {
                        <p class="lead lines" data-testid="tag-description">{ text }</p>
                    }
                    if let Some(ref err) = *mode_error {
                        <Message kind={MessageKind::Error}>{ err }</Message>
                    }
                    <section>
                        <SectionHead title={heading.clone()}>
                            if display_config.is_some() && !items.list().is_known_empty() {
                                <ModeSwitch
                                    label={format!("Show {heading} as")}
                                    mode={mode.to_string()}
                                    onchange={on_mode}
                                />
                            }
                        </SectionHead>
                        { items.view(
                            "items",
                            html! {
                                <Empty
                                    title="No items with this tag"
                                    text="Add the tag when you edit an item."
                                    test_id="tag-items-empty"
                                />
                            },
                            view_items,
                        ) }
                    </section>
                } else {
                    <Skeleton outline={Outline::Grid} label="Loading tag..." />
                }
                if let Some(ref config) = *display_config {
                    <DisplayDialog
                        open={*show_config}
                        parts={vec![DisplayPart {
                            name: "Items",
                            list: OptionsOf::TagItems,
                            saved: config.into(),
                        }]}
                        saving={*saving}
                        error={(*save_error).clone()}
                        on_close={set_config_open(false)}
                        on_save={on_save_config}
                        test_id="tag-display-config-form"
                    />
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

/// `items` is the number of items with the tag, if it is known.
pub fn delete_tag_request(
    id: &str,
    label: &str,
    items: Option<i64>,
    on_deleted: Callback<()>,
) -> ConfirmRequest {
    let id = id.to_string();
    ConfirmRequest::delete("tag", label, tag_text(items), move || {
        let id = id.clone();
        let on_deleted = on_deleted.clone();
        async move {
            api::delete_tag(&id).await?;
            on_deleted.emit(());
            Ok(())
        }
    })
}
