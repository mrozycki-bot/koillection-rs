use koillection_shared::{
    CollectionCountersDto, CollectionDto, DisplayConfigurationPatch, DisplayConfigurationSpaDto,
};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::collection_totals::view_count_facts;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::display_dialog::{DisplayDialog, DisplayPart, ModeSwitch};
use crate::components::entry_grid::view_collection_grid;
use crate::components::entry_table::{EntryRow, EntryTable};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::list_options::OptionsOf;
use crate::components::name_filter::{use_name_filter, view_no_match};
use crate::components::page_head::{PageHead, SectionHead};
use crate::components::page_task::spawn_page_task;
use crate::components::paged_list::use_paged_list;
use crate::components::states::{Empty, Message, MessageKind, Outline, Skeleton};
use crate::formats::use_formats;
use crate::i18n::Counted;
use crate::logic::delete_texts::collection_impact_text;
use crate::logic::display_settings::{changed_mode_patch, ListOptions};
use crate::router::Route;

#[function_component(CollectionsPage)]
pub fn collections_page() -> Html {
    let collections = use_paged_list::<CollectionDto>();
    let display_config = use_state(|| None::<DisplayConfigurationSpaDto>);
    let counters = use_state(|| None::<CollectionCountersDto>);
    let formats = use_formats();
    let filter = use_name_filter();
    // The number of entries without a filter
    let root_count = use_state(|| None::<usize>);
    // The value of `reload_trigger` that the display configuration was loaded for
    let loaded = use_state(|| None::<u32>);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let show_config = use_state(|| false);
    let saving = use_state(|| false);
    let save_error = use_state(|| None::<String>);
    let reload_trigger = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);

    {
        let display_config = display_config.clone();
        let counters = counters.clone();
        let loaded = loaded.clone();
        use_effect_with(*reload_trigger, move |reload| {
            let reload = *reload;
            spawn_page_task(async move {
                // Without the settings the page uses the defaults
                let configs = api::fetch_root_display_configs().await;
                display_config.set(configs.ok().and_then(|configs| configs.collections));
                // Only a decoration, so the page works without them
                counters.set(api::fetch_all_counters().await.ok());
                loaded.set(Some(reload));
            })
        });
    }

    {
        let collections = collections.clone();
        let display_config = display_config.clone();
        let loading = loading.clone();
        let root_count = root_count.clone();
        let is_loaded = *loaded == Some(*reload_trigger);

        use_effect_with(
            (is_loaded, *reload_trigger, filter.applied().to_string()),
            move |(is_loaded, _, filter)| {
                let filter = filter.clone();
                let task = is_loaded.then(|| {
                    spawn_page_task(async move {
                        let config = (*display_config).clone();
                        let title = filter.clone();
                        collections
                            .replace(move |page| {
                                api::fetch_root_collections(
                                    &title,
                                    config.as_ref().and_then(|c| c.sorting_property.as_deref()),
                                    config.as_ref().map(|c| c.sorting_direction.as_str()),
                                    page,
                                )
                            })
                            .await;
                        if filter.is_empty() {
                            root_count.set(collections.list().total());
                        }
                        loading.set(false);
                    })
                });
                move || {
                    if let Some(cancel) = task {
                        cancel();
                    }
                }
            },
        );
    }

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
        let reload_trigger = reload_trigger.clone();
        Callback::from(move |mut patches: Vec<DisplayConfigurationPatch>| {
            let (Some(config), Some(patch)) = (&*display_config, patches.pop()) else {
                return;
            };
            let id = config.id.clone();
            let show_config = show_config.clone();
            let saving = saving.clone();
            let save_error = save_error.clone();
            let reload_trigger = reload_trigger.clone();
            saving.set(true);
            spawn_local(async move {
                match api::update_display_config(&id, &patch).await {
                    Ok(_) => {
                        save_error.set(None);
                        show_config.set(false);
                        reload_trigger.set(*reload_trigger + 1);
                    }
                    Err(err) => save_error.set(Some(err)),
                }
                saving.set(false);
            });
        })
    };

    let on_mode = {
        let display_config = display_config.clone();
        let error = error.clone();
        Callback::from(move |mode: &'static str| {
            let Some(config) = &*display_config else {
                return;
            };
            let Some(patch) = changed_mode_patch(&config.display_mode, mode) else {
                return;
            };
            let saved = config.clone();
            display_config.set(Some(DisplayConfigurationSpaDto {
                display_mode: mode.to_string(),
                ..saved.clone()
            }));
            let display_config = display_config.clone();
            let error = error.clone();
            spawn_local(async move {
                match api::update_display_config(&saved.id, &patch).await {
                    Ok(_) => error.set(None),
                    Err(err) => {
                        display_config.set(Some(saved));
                        error.set(Some(err));
                    }
                }
            });
        })
    };

    let on_delete_row = {
        let confirm = confirm.clone();
        let reload_trigger = reload_trigger.clone();
        Callback::from(move |row: EntryRow| {
            let reload_trigger = reload_trigger.clone();
            let on_deleted = Callback::from(move |()| reload_trigger.set(*reload_trigger + 1));
            confirm.set(Some(delete_collection_request(
                &row.id, &row.name, on_deleted,
            )));
        })
    };

    let heading = display_config
        .as_ref()
        .and_then(|c| c.label.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Collections".to_string());
    let mode = display_config
        .as_ref()
        .map_or("grid", |c| c.display_mode.as_str());

    let facts = match (*counters, *root_count) {
        (Some(counters), Some(roots)) => vec![view_count_facts(
            &[
                (Counted::Collections, roots as i64),
                (Counted::Subcollections, counters.collections - roots as i64),
                (Counted::Items, counters.items),
            ],
            &formats,
        )],
        _ => Vec::new(),
    };
    let add_button = || {
        html! {
            <LinkButton
                to={Route::CollectionAdd}
                kind={ButtonKind::Main}
                icon={Icon::Plus}
                test_id="add-collection-btn"
            >
                {"Add collection"}
            </LinkButton>
        }
    };

    html! {
        <AppLayout title={heading.clone()}>
            <div data-testid="collections-dashboard">
                <PageHead title="Collections" {facts}>
                    { add_button() }
                    <Button
                        icon={Icon::Sliders}
                        disabled={display_config.is_none()}
                        onclick={set_config_open(true).reform(|_: MouseEvent| ())}
                        test_id="root-display-config-btn"
                    >
                        {"Display"}
                    </Button>
                    if root_count.is_some_and(|count| count > 1) {
                        { filter.view("Filter collections") }
                    }
                </PageHead>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error} test_id="collections-error">{ err }</Message>
                }

                if let Some(ref config) = *display_config {
                    <DisplayDialog
                        open={*show_config}
                        parts={vec![DisplayPart {
                            name: "Collections",
                            list: OptionsOf::RootCollections,
                            saved: config.into(),
                        }]}
                        saving={*saving}
                        error={(*save_error).clone()}
                        on_close={set_config_open(false)}
                        on_save={on_save_config}
                        test_id="root-display-config-form"
                    />
                }

                if *loading {
                    <Skeleton outline={Outline::Grid} label="Loading collections..." />
                } else if *root_count == Some(0) {
                    <Empty
                        title="Start your first collection"
                        text="A collection holds items, and other collections. Records, books, \
                              stones: anything you want to keep track of."
                        test_id="collections-empty"
                    >
                        <LinkButton to={Route::CollectionAdd} kind={ButtonKind::Main} icon={Icon::Plus}>
                            {"Add collection"}
                        </LinkButton>
                    </Empty>
                } else {
                    <section>
                        <SectionHead title={heading.clone()}>
                            <ModeSwitch
                                label={format!("Show {heading} as")}
                                mode={mode.to_string()}
                                onchange={on_mode}
                            />
                        </SectionHead>
                        { collections.view(
                            "collections",
                            view_no_match(),
                            |collections| {
                                let options = display_config
                                    .as_ref()
                                    .map(ListOptions::from)
                                    .unwrap_or_default();
                                if mode == "list" {
                                    render_collections_list(
                                        collections,
                                        options,
                                        |id| Route::CollectionDetail { id },
                                        Some(on_delete_row),
                                    )
                                } else {
                                    view_collection_grid(collections, &options, &formats)
                                }
                            },
                        ) }
                    </section>
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

/// `on_delete` is `None` on pages for visitors.
pub fn render_collections_list(
    collections: &[CollectionDto],
    options: ListOptions,
    route: impl Fn(String) -> Route,
    on_delete: Option<Callback<EntryRow>>,
) -> Html {
    let rows: Vec<EntryRow> = collections
        .iter()
        .map(|col| EntryRow::collection(col, route(col.id.clone())))
        .collect();
    html! {
        <EntryTable
            name_heading="Title"
            test_id="collections-list"
            row_test_id="collection-row"
            {options}
            {rows}
            {on_delete}
        />
    }
}

pub fn delete_collection_request(
    id: &str,
    title: &str,
    on_deleted: Callback<()>,
) -> ConfirmRequest {
    let id = id.to_string();
    ConfirmRequest::delete(
        "collection",
        title,
        "Everything inside it, at every level, is deleted too.",
        {
            let id = id.clone();
            move || {
                let id = id.clone();
                let on_deleted = on_deleted.clone();
                async move {
                    api::delete_collection(&id).await?;
                    on_deleted.emit(());
                    Ok(())
                }
            }
        },
    )
    .with_count(move || {
        let id = id.clone();
        async move {
            Ok(collection_impact_text(
                &api::fetch_collection_delete_impact(&id).await?,
            ))
        }
    })
}
