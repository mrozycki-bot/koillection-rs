use koillection_shared::{
    AlbumDto, DisplayConfigurationPatch, DisplayConfigurationSpaDto,
    RootDisplayConfigurationsResponse, WishlistDto,
};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::display_dialog::{DisplayDialog, DisplayPart, ModeSwitch};
use crate::components::entry_grid::view_round_grid;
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
use crate::logic::display_settings::{changed_mode_patch, ListOptions};
use crate::logic::paging::{filtered_page, Page};
use crate::pages::album_detail::{album_row, delete_album_request};
use crate::pages::wishlist_detail::{delete_wishlist_request, wishlist_row};
use crate::router::Route;

/// What an [`OverviewPage`] lists.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Overview {
    Wishlists,
    Albums,
}

/// Texts and names of an [`Overview`].
struct Names {
    title: &'static str,
    /// In sentences, and the start of the test ids.
    many: &'static str,
    add: &'static str,
    filter: &'static str,
    empty_title: &'static str,
    empty_text: &'static str,
    page: &'static str,
    add_button: &'static str,
    display_button: &'static str,
    display_form: &'static str,
    grid: &'static str,
    card: &'static str,
    list: &'static str,
    row: &'static str,
}

impl Overview {
    fn names(self) -> Names {
        match self {
            Self::Wishlists => Names {
                title: "Wishlists",
                many: "wishlists",
                add: "Add wishlist",
                filter: "Filter wishlists",
                empty_title: "No wishlists yet",
                empty_text: "Keep what you are looking for in one place. A wish can move into a \
                             collection once you have it.",
                page: "wishlists-page",
                add_button: "add-wishlist-btn",
                display_button: "wishlists-display-config-btn",
                display_form: "wishlists-display-config-form",
                grid: "wishlists-grid",
                card: "wishlist-card",
                list: "wishlists-list",
                row: "wishlist-row",
            },
            Self::Albums => Names {
                title: "Albums",
                many: "albums",
                add: "Add album",
                filter: "Filter albums",
                empty_title: "No albums yet",
                empty_text: "Albums hold photos that are not items: trips, fairs, your shelves \
                             over the years.",
                page: "albums-page",
                add_button: "add-album-btn",
                display_button: "albums-display-config-btn",
                display_form: "albums-display-config-form",
                grid: "albums-grid",
                card: "album-card",
                list: "albums-list",
                row: "album-row",
            },
        }
    }

    fn add_route(self) -> Route {
        match self {
            Self::Wishlists => Route::WishlistAdd,
            Self::Albums => Route::AlbumAdd,
        }
    }

    fn options(self) -> OptionsOf {
        match self {
            Self::Wishlists => OptionsOf::RootWishlists,
            Self::Albums => OptionsOf::RootAlbums,
        }
    }

    fn config(
        self,
        configs: RootDisplayConfigurationsResponse,
    ) -> Option<DisplayConfigurationSpaDto> {
        match self {
            Self::Wishlists => configs.wishlists,
            Self::Albums => configs.albums,
        }
    }

    async fn fetch(
        self,
        filter: String,
        config: Option<DisplayConfigurationSpaDto>,
        page: usize,
    ) -> Result<Page<EntryRow>, String> {
        let sort = config.as_ref().and_then(|c| c.sorting_property.as_deref());
        let direction = config.as_ref().map(|c| c.sorting_direction.as_str());
        Ok(match self {
            Self::Wishlists => {
                let fetch = |page| api::fetch_root_wishlists(sort, direction, page);
                let name: fn(&WishlistDto) -> &str = |wishlist| &wishlist.name;
                rows(
                    filtered_page(filter, page, name, fetch).await?,
                    wishlist_row,
                )
            }
            Self::Albums => {
                let fetch = |page| api::fetch_root_albums(sort, direction, page);
                let name: fn(&AlbumDto) -> &str = |album| &album.title;
                rows(filtered_page(filter, page, name, fetch).await?, album_row)
            }
        })
    }

    fn delete_request(self, row: &EntryRow, on_deleted: Callback<()>) -> ConfirmRequest {
        match self {
            Self::Wishlists => delete_wishlist_request(&row.id, &row.name, on_deleted),
            Self::Albums => delete_album_request(&row.id, &row.name, on_deleted),
        }
    }
}

fn rows<T>(page: Page<T>, row: fn(&T) -> EntryRow) -> Page<EntryRow> {
    Page {
        entries: page.entries.iter().map(row).collect(),
        total: page.total,
    }
}

#[derive(Properties, PartialEq)]
pub struct OverviewPageProps {
    pub of: Overview,
}

/// All wishlists or all albums that are not inside another one.
#[function_component(OverviewPage)]
pub fn overview_page(props: &OverviewPageProps) -> Html {
    let of = props.of;
    let names = of.names();
    let formats = use_formats();
    let entries = use_paged_list::<EntryRow>();
    let display_config = use_state(|| None::<DisplayConfigurationSpaDto>);
    let filter = use_name_filter();
    // The number of entries without a filter
    let count = use_state(|| None::<usize>);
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
        let loaded = loaded.clone();
        use_effect_with(*reload_trigger, move |reload| {
            let reload = *reload;
            spawn_page_task(async move {
                // Without the settings the page uses the defaults
                let configs = api::fetch_root_display_configs().await;
                display_config.set(configs.ok().and_then(|configs| of.config(configs)));
                loaded.set(Some(reload));
            })
        });
    }

    {
        let entries = entries.clone();
        let display_config = display_config.clone();
        let loading = loading.clone();
        let count = count.clone();
        let is_loaded = *loaded == Some(*reload_trigger);
        use_effect_with(
            (is_loaded, *reload_trigger, filter.applied().to_string()),
            move |(is_loaded, _, filter)| {
                let filter = filter.clone();
                let task = is_loaded.then(|| {
                    spawn_page_task(async move {
                        let config = (*display_config).clone();
                        let text = filter.clone();
                        entries
                            .replace(move |page| of.fetch(text.clone(), config.clone(), page))
                            .await;
                        if filter.is_empty() {
                            count.set(entries.list().total());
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

    let on_delete = {
        let confirm = confirm.clone();
        let reload_trigger = reload_trigger.clone();
        Callback::from(move |row: EntryRow| {
            let reload_trigger = reload_trigger.clone();
            let on_deleted = Callback::from(move |()| reload_trigger.set(*reload_trigger + 1));
            confirm.set(Some(of.delete_request(&row, on_deleted)));
        })
    };

    let heading = display_config
        .as_ref()
        .and_then(|c| c.label.clone())
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| names.title.to_string());
    let mode = display_config
        .as_ref()
        .map_or("grid", |c| c.display_mode.as_str());
    let view_add = |test_id: Option<&'static str>| {
        html! {
            <LinkButton to={of.add_route()} kind={ButtonKind::Main} icon={Icon::Plus} {test_id}>
                { names.add }
            </LinkButton>
        }
    };

    html! {
        <AppLayout title={heading.clone()}>
            <div data-testid={names.page}>
                <PageHead title={names.title}>
                    { view_add(Some(names.add_button)) }
                    <Button
                        icon={Icon::Sliders}
                        disabled={display_config.is_none()}
                        onclick={set_config_open(true).reform(|_: MouseEvent| ())}
                        test_id={names.display_button}
                    >
                        {"Display"}
                    </Button>
                    if count.is_some_and(|count| count > 1) {
                        { filter.view(names.filter) }
                    }
                </PageHead>

                if let Some(ref err) = *error {
                    <Message
                        kind={MessageKind::Error}
                        test_id={format!("{}-error", names.many)}
                    >
                        { err }
                    </Message>
                }

                if let Some(ref config) = *display_config {
                    <DisplayDialog
                        open={*show_config}
                        parts={vec![DisplayPart {
                            name: names.title,
                            list: of.options(),
                            saved: config.into(),
                        }]}
                        saving={*saving}
                        error={(*save_error).clone()}
                        on_close={set_config_open(false)}
                        on_save={on_save_config}
                        test_id={names.display_form}
                    />
                }

                if *loading {
                    <Skeleton
                        outline={Outline::Grid}
                        label={format!("Loading {}...", names.many)}
                    />
                } else if *count == Some(0) {
                    <Empty
                        title={names.empty_title}
                        text={names.empty_text}
                        test_id={format!("{}-empty", names.many)}
                    >
                        { view_add(None) }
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
                        { entries.view(names.many, view_no_match(), |rows| {
                            let options = display_config
                                .as_ref()
                                .map(ListOptions::from)
                                .unwrap_or_default();
                            if mode == "list" {
                                html! {
                                    <EntryTable
                                        test_id={names.list}
                                        row_test_id={names.row}
                                        {options}
                                        rows={rows.to_vec()}
                                        {on_delete}
                                    />
                                }
                            } else {
                                view_round_grid(
                                    rows,
                                    options.show_visibility,
                                    names.grid,
                                    names.card,
                                    &formats,
                                )
                            }
                        }) }
                    </section>
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}
