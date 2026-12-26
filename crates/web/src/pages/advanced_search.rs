use std::cell::Cell;
use std::rc::Rc;
use std::str::FromStr;

use koillection_shared::{
    CollectionDto, DatumLabelOptionDto, DisplayConfigurationDto, Feature, ItemDto, SearchBlockDto,
    SearchCreateRequest, SearchDto, SearchExecuteRequest, SearchFilterDto, SearchFilterType,
    SearchOperator, SearchUpdateRequest, TagDto,
};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlElement, HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::use_preferences;
use crate::components::button::{Button, ButtonKind};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::country_select::CountrySelect;
use crate::components::dialog::Dialog;
use crate::components::display_dialog::ModeSwitch;
use crate::components::entry_grid::view_item_grid;
use crate::components::entry_table::EntryRow;
use crate::components::features::use_feature;
use crate::components::field::{Checkbox, TextField};
use crate::components::form_state::{
    list_or_warning, unlisted_option, use_page_open, view_load_error, view_loading, view_warnings,
    UNLISTED_ENTRY,
};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::list_options::{
    use_available_columns, ColumnPicker, OptionsOf, ACTIONS, QUANTITIES, VISIBILITY,
};
use crate::components::nav_link::NavLink;
use crate::components::page_head::{PageHead, SectionHead};
use crate::components::states::{Empty, Message, MessageKind};
use crate::formats::use_formats;
use crate::i18n::Counted;
use crate::logic::display_settings::{changed_mode_patch, ListOptions, DEFAULT_DISPLAY_MODE};
use crate::logic::format::format_count;
use crate::logic::search_builder::{
    default_block, default_filter, effective_operator, loaded_blocks, remove_block, remove_filter,
    set_operator, set_target, targets,
};
use crate::pages::collection_detail::render_items_list;
use crate::pages::item_detail::delete_item_request;
use crate::router::Route;

/// The found items with the conditions that found them.
#[derive(Clone, PartialEq)]
struct Results {
    items: Vec<ItemDto>,
    blocks: Vec<SearchBlockDto>,
}

/// Searches with the columns that the list and the grid show.
async fn search_items(
    blocks: Vec<SearchBlockDto>,
    options: &ListOptions,
) -> Result<Results, String> {
    let request = SearchExecuteRequest {
        blocks,
        columns: options.columns.clone(),
    };
    let found = api::execute_advanced_search(&request).await?;
    Ok(Results {
        items: found.items,
        blocks: request.blocks,
    })
}

#[derive(Properties, PartialEq, Default)]
pub struct AdvancedSearchProps {
    #[prop_or_default]
    pub search_id: Option<String>,
}

#[function_component(AdvancedSearchPage)]
pub fn advanced_search_page(props: &AdvancedSearchProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let tags_enabled = use_feature(Feature::Tags);
    let current_id = props.search_id.clone();

    // The builder is hidden until the saved search is loaded, so that it cannot be overwritten
    let preferences = use_preferences();
    let formats = use_formats();
    let loading = use_state(|| true);
    let load_error = use_state(|| Option::<String>::None);
    let load_attempt = use_state(|| 0u32);
    let load_warnings = use_state(Vec::<String>::new);
    let saved_searches = use_state(Vec::<SearchDto>::new);
    let collections = use_state(Vec::<CollectionDto>::new);
    let tags = use_state(Vec::<TagDto>::new);
    let datum_labels = use_state(Vec::<DatumLabelOptionDto>::new);

    let search_name = use_state(String::new);
    let blocks = use_state(|| vec![default_block(true)]);
    // As stored, to send only what was changed
    let saved_config = use_state(DisplayConfigurationDto::default);
    let display_mode = use_state(|| DEFAULT_DISPLAY_MODE.to_string());
    let options = use_state(|| ListOptions::from(&DisplayConfigurationDto::default()));
    let results = use_state(|| Option::<Results>::None);
    let error = use_state(|| Option::<String>::None);
    let notice = use_state(|| Option::<String>::None);
    let name_error = use_state(|| false);
    let columns_open = use_state(|| false);
    let running = use_state(|| false);
    let confirm = use_state(|| None::<ConfirmRequest>);

    // Load saved searches, collections, tags, datum labels, and active saved search (if any)
    {
        let saved_searches = saved_searches.clone();
        let collections = collections.clone();
        let tags = tags.clone();
        let datum_labels = datum_labels.clone();
        let search_name = search_name.clone();
        let blocks = blocks.clone();
        let saved_config = saved_config.clone();
        let display_mode = display_mode.clone();
        let options = options.clone();
        let results = results.clone();
        let loading = loading.clone();
        let load_error = load_error.clone();
        let error = error.clone();
        let load_warnings = load_warnings.clone();

        use_effect_with((current_id.clone(), *load_attempt), move |(sid, _)| {
            let sid = sid.clone();
            loading.set(true);
            load_error.set(None);
            error.set(None);
            // Set when another search is opened, whose answers must not be replaced
            let outdated = Rc::new(Cell::new(false));
            {
                let outdated = outdated.clone();
                spawn_local(async move {
                    let mut warnings = Vec::new();
                    let searches = api::fetch_advanced_searches().await;
                    let searches = list_or_warning(searches, "saved searches", &mut warnings);
                    let cols = api::fetch_all_collections().await;
                    let cols = list_or_warning(cols, "collections", &mut warnings);
                    let all_tags = api::fetch_all_tags().await;
                    let all_tags = list_or_warning(all_tags, "tags", &mut warnings);
                    let labels = api::fetch_datum_label_options().await;
                    let labels = list_or_warning(labels, "fields", &mut warnings);
                    let saved = match sid {
                        Some(id) => api::fetch_advanced_search(&id).await.map(Some),
                        None => Ok(None),
                    };
                    if outdated.get() {
                        return;
                    }

                    saved_searches.set(searches);
                    collections.set(cols);
                    tags.set(all_tags);
                    datum_labels.set(labels);
                    load_warnings.set(warnings);
                    let config = match &saved {
                        Ok(Some(saved)) => saved.display_configuration.clone(),
                        _ => DisplayConfigurationDto::default(),
                    };
                    display_mode.set(config.display_mode.clone());
                    options.set((&config).into());
                    saved_config.set(config.clone());
                    loading.set(false);
                    match saved {
                        Ok(Some(saved)) => {
                            search_name.set(saved.name);
                            let loaded_blocks = loaded_blocks(saved.blocks);
                            blocks.set(loaded_blocks.clone());
                            let options = ListOptions::from(&config);
                            let found = search_items(loaded_blocks, &options).await;
                            if outdated.get() {
                                return;
                            }
                            match found {
                                Ok(found) => results.set(Some(found)),
                                Err(err) => {
                                    results.set(None);
                                    error.set(Some(err));
                                }
                            }
                        }
                        Ok(None) => {
                            search_name.set(String::new());
                            blocks.set(vec![default_block(true)]);
                            results.set(None);
                        }
                        Err(err) => load_error.set(Some(err)),
                    }
                });
            }
            move || outdated.set(true)
        });
    }

    let on_name_input = {
        let search_name = search_name.clone();
        let name_error = name_error.clone();
        Callback::from(move |name: String| {
            search_name.set(name);
            name_error.set(false);
        })
    };

    let on_add_block = {
        let blocks = blocks.clone();
        Callback::from(move |_: MouseEvent| {
            let mut next = (*blocks).clone();
            let is_first = next.is_empty();
            next.push(default_block(is_first));
            blocks.set(next);
        })
    };

    let on_execute = {
        let blocks = blocks.clone();
        let options = options.clone();
        let results = results.clone();
        let error = error.clone();
        let notice = notice.clone();
        let running = running.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            running.set(true);
            error.set(None);
            notice.set(None);
            let (blocks, options) = ((*blocks).clone(), (*options).clone());
            let results = results.clone();
            let error = error.clone();
            let running = running.clone();
            spawn_local(async move {
                match search_items(blocks, &options).await {
                    Ok(found) => {
                        results.set(Some(found));
                        running.set(false);
                    }
                    Err(err) => {
                        error.set(Some(err));
                        running.set(false);
                    }
                }
            });
        })
    };

    let on_save = {
        let current_id = current_id.clone();
        let search_name = search_name.clone();
        let blocks = blocks.clone();
        let saved_config = saved_config.clone();
        let display_mode = display_mode.clone();
        let options = options.clone();
        let saved_searches = saved_searches.clone();
        let results = results.clone();
        let error = error.clone();
        let notice = notice.clone();
        let running = running.clone();
        let navigator = navigator.clone();
        let name_error = name_error.clone();
        Callback::from(move |_: MouseEvent| {
            let name = search_name.trim().to_string();
            if name.is_empty() {
                name_error.set(true);
                let field = gloo_utils::document().get_element_by_id("advanced-search-name");
                if let Some(field) = field.and_then(|field| field.dyn_into::<HtmlElement>().ok()) {
                    let _ = field.focus();
                }
                return;
            }
            running.set(true);
            error.set(None);
            notice.set(None);
            let cur_blocks = (*blocks).clone();
            let cur_mode = (*display_mode).clone();
            let cur_options = (*options).clone();
            let patch = cur_options.add_changes(
                &(&*saved_config).into(),
                changed_mode_patch(&saved_config.display_mode, &cur_mode).unwrap_or_default(),
            );
            let display_configuration = (patch != Default::default()).then_some(patch);
            let saved_config = saved_config.clone();
            let cur_id = current_id.clone();
            let saved_searches = saved_searches.clone();
            let results = results.clone();
            let error = error.clone();
            let notice = notice.clone();
            let running = running.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();
            spawn_local(async move {
                let save_res = if let Some(id) = cur_id {
                    api::update_advanced_search(
                        &id,
                        &SearchUpdateRequest {
                            name: Some(name),
                            blocks: Some(cur_blocks.clone()),
                            display_configuration,
                        },
                    )
                    .await
                } else {
                    api::create_advanced_search(&SearchCreateRequest {
                        name,
                        blocks: cur_blocks.clone(),
                        display_configuration,
                    })
                    .await
                };

                match save_res {
                    Ok(saved) => {
                        saved_config.set(saved.display_configuration);
                        if let Ok(list) = api::fetch_advanced_searches().await {
                            saved_searches.set(list);
                        }
                        if let Ok(found) = search_items(cur_blocks, &cur_options).await {
                            results.set(Some(found));
                        }
                        notice.set(Some(format!("Saved search \"{}\".", saved.name)));
                        running.set(false);
                        if page_open.get() {
                            navigator.push(&Route::AdvancedSearchDetail { id: saved.id });
                        }
                    }
                    Err(err) => {
                        error.set(Some(err));
                        running.set(false);
                    }
                }
            });
        })
    };

    let on_delete_saved = {
        let saved_searches = saved_searches.clone();
        let current_id = current_id.clone();
        let navigator = navigator.clone();
        let confirm = confirm.clone();
        Callback::from(move |(id, name): (String, String)| {
            let saved_searches = saved_searches.clone();
            let current_id = current_id.clone();
            let navigator = navigator.clone();
            confirm.set(Some(ConfirmRequest::delete(
                "saved search",
                &name,
                "Only the search is deleted, not the items it finds.",
                move || {
                    let id = id.clone();
                    let saved_searches = saved_searches.clone();
                    let current_id = current_id.clone();
                    let navigator = navigator.clone();
                    async move {
                        api::delete_advanced_search(&id).await?;
                        if let Ok(list) = api::fetch_advanced_searches().await {
                            saved_searches.set(list);
                        }
                        if current_id.as_deref() == Some(id.as_str()) {
                            navigator.push(&Route::AdvancedSearch);
                        }
                        Ok(())
                    }
                },
            )));
        })
    };

    let on_delete_item = {
        let results = results.clone();
        let confirm = confirm.clone();
        Callback::from(move |row: EntryRow| {
            let results = results.clone();
            let id = row.id.clone();
            let on_deleted = Callback::from(move |()| {
                let mut remaining = (*results).clone();
                if let Some(remaining) = &mut remaining {
                    remaining.items.retain(|item| item.id != id);
                }
                results.set(remaining);
            });
            confirm.set(Some(delete_item_request(&row.id, &row.name, on_deleted)));
        })
    };

    let on_run_again = {
        let (results, error, running) = (results.clone(), error.clone(), running.clone());
        // With the conditions of the shown results, not with those that were changed since
        Callback::from(move |options: ListOptions| {
            let Some(blocks) = results.as_ref().map(|shown| shown.blocks.clone()) else {
                return;
            };
            running.set(true);
            error.set(None);
            let (results, error, running) = (results.clone(), error.clone(), running.clone());
            spawn_local(async move {
                match search_items(blocks, &options).await {
                    Ok(found) => results.set(Some(found)),
                    Err(err) => error.set(Some(err)),
                }
                running.set(false);
            });
        })
    };
    let on_columns = {
        let (options, columns_open) = (options.clone(), columns_open.clone());
        Callback::from(move |chosen: ListOptions| {
            columns_open.set(false);
            on_run_again.emit(chosen.clone());
            options.set(chosen);
        })
    };
    let set_columns_open = |open: bool| {
        let columns_open = columns_open.clone();
        Callback::from(move |()| columns_open.set(open))
    };

    let lists = ValueLists {
        collections: &collections,
        tags: &tags,
        datum_labels: &datum_labels,
        tags_enabled,
    };

    let open_search = saved_searches
        .iter()
        .find(|s| current_id.as_ref() == Some(&s.id));
    let title = open_search.map_or("Advanced search".to_string(), |s| s.name.clone());

    let view_saved_searches = || {
        html! {
            <nav class="chips saved-searches" aria-label="Saved searches" data-testid="saved-searches-panel">
                { for saved_searches.iter().map(|s| html! {
                    <NavLink
                        key={s.id.clone()}
                        to={Route::AdvancedSearchDetail { id: s.id.clone() }}
                        class="chip"
                        current={current_id.as_ref() == Some(&s.id)}
                    >
                        <span>{ &s.name }</span>
                        if let Some(count) = s.number_of_results.and_then(|n| usize::try_from(n).ok()) {
                            <small title="Results when it was saved">{ format_count(count) }</small>
                        }
                    </NavLink>
                }) }
                <NavLink to={Route::AdvancedSearch} class="chip">{ Icon::Plus }{"New search"}</NavLink>
            </nav>
        }
    };

    let view_form = || {
        let current = open_search.map(|s| (s.id.clone(), s.name.clone()));
        html! {
            <form onsubmit={on_execute} data-testid="advanced-search-form">
                <TextField
                    id="advanced-search-name"
                    label="Name of this search"
                    optional=true
                    placeholder="Well rated books"
                    help="Needed only to save the search."
                    error={(*name_error).then_some("Enter a name to save the search.")}
                    value={(*search_name).clone()}
                    oninput={on_name_input}
                    test_id="advanced-search-name-input"
                />
                { for blocks.iter().enumerate().map(|(b_idx, block)| {
                    render_block(b_idx, block, &blocks, &lists)
                }) }
                <div class="act">
                    <Button
                        kind={ButtonKind::Main}
                        icon={Icon::Search}
                        submit=true
                        busy={*running}
                        test_id="advanced-search-run-btn"
                    >
                        { if *running { "Searching..." } else { "Search" } }
                    </Button>
                    <Button
                        disabled={*running}
                        onclick={on_save}
                        test_id="advanced-search-save-btn"
                    >
                        {"Save and search"}
                    </Button>
                    <Button icon={Icon::Plus} onclick={on_add_block} test_id="add-block-btn">
                        {"Add block"}
                    </Button>
                    if let Some(current) = current {
                        <Button
                            kind={ButtonKind::Text}
                            onclick={on_delete_saved.reform(move |_: MouseEvent| current.clone())}
                            test_id="delete-saved-search-btn"
                        >
                            {"Delete search"}
                        </Button>
                    }
                </div>
            </form>
        }
    };

    let view_results = |found: &Results| {
        let items = &found.items;
        let count = i64::try_from(items.len()).unwrap_or(i64::MAX);
        html! {
            <section data-testid="advanced-search-results">
                <SectionHead title={formats.count(Counted::Items, count)}>
                    <Button
                        small=true
                        icon={Icon::Sliders}
                        onclick={set_columns_open(true).reform(|_: MouseEvent| ())}
                        test_id="advanced-search-columns-btn"
                    >
                        {"Columns"}
                    </Button>
                    <ModeSwitch
                        label="Show items as"
                        mode={(*display_mode).clone()}
                        onchange={{
                            let display_mode = display_mode.clone();
                            Callback::from(move |mode: &'static str| display_mode.set(mode.to_string()))
                        }}
                    />
                </SectionHead>
                if items.is_empty() {
                    <Empty title="No items match" text="Loosen a condition or remove a block." />
                } else if *display_mode == "list" {
                    { render_items_list(
                        items,
                        (*options).clone(),
                        |id| Route::ItemDetail { id },
                        Some(on_delete_item),
                    ) }
                } else {
                    { view_item_grid(
                        items,
                        &options,
                        preferences.names_in_grid,
                        |id| Route::ItemDetail { id },
                        &formats,
                    ) }
                }
            </section>
        }
    };

    html! {
        <AppLayout {title}>
            <div data-testid="advanced-search-page">
                <PageHead
                    title="Advanced search"
                    lead="Find items by several conditions, and save the search to use it again."
                />
                { view_saved_searches() }
                { view_warnings(&load_warnings) }
                if *loading {
                    { view_loading() }
                } else if let Some(ref err) = *load_error {
                    { view_load_error(err, {
                        let load_attempt = load_attempt.clone();
                        Callback::from(move |()| load_attempt.set(*load_attempt + 1))
                    }) }
                } else {
                    { view_form() }
                    if let Some(ref err) = *error {
                        <Message kind={MessageKind::Error}>{ err }</Message>
                    }
                    if let Some(ref msg) = *notice {
                        <Message kind={MessageKind::Ok}>{ msg }</Message>
                    }
                    if let Some(ref found) = *results {
                        { view_results(found) }
                    }
                }
                <Dialog
                    id="search-columns"
                    title="Columns"
                    open={*columns_open}
                    on_close={set_columns_open(false)}
                    test_id="advanced-search-columns"
                >
                    <ColumnsForm
                        saved={(*options).clone()}
                        on_cancel={set_columns_open(false)}
                        on_use={on_columns}
                    />
                </Dialog>
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct ColumnsFormProps {
    saved: ListOptions,
    on_cancel: Callback<()>,
    on_use: Callback<ListOptions>,
}

/// Exists only while the dialog is open, so it always starts with the options in use.
#[function_component(ColumnsForm)]
fn columns_form(props: &ColumnsFormProps) -> Html {
    let draft = use_state(|| props.saved.clone());
    let available = use_available_columns(OptionsOf::SearchResults, &draft.columns);
    let on_submit = {
        let draft = draft.clone();
        props.on_use.reform(move |e: SubmitEvent| {
            e.prevent_default();
            (*draft).clone()
        })
    };
    html! {
        <form onsubmit={on_submit}>
            <p class="help">{"The grid shows the first two of them."}</p>
            <ColumnPicker
                chosen={draft.columns.clone()}
                {available}
                onchange={{
                    let draft = draft.clone();
                    Callback::from(move |columns| {
                        draft.set(ListOptions { columns, ..(*draft).clone() });
                    })
                }}
            />
            <fieldset class="group">
                <legend>{"In the list"}</legend>
                { for [VISIBILITY, ACTIONS, QUANTITIES].into_iter().map(|(label, field)| {
                    let draft = draft.clone();
                    html! {
                        <Checkbox
                            {label}
                            checked={*field(&mut (*draft).clone())}
                            onchange={Callback::from(move |on| {
                                let mut changed = (*draft).clone();
                                *field(&mut changed) = on;
                                draft.set(changed);
                            })}
                        />
                    }
                }) }
            </fieldset>
            <div class="act">
                <Button onclick={props.on_cancel.reform(|_: MouseEvent| ())}>{"Cancel"}</Button>
                <Button kind={ButtonKind::Main} submit=true>{"Use columns"}</Button>
            </div>
        </form>
    }
}

/// What the conditions can be about.
struct ValueLists<'a> {
    collections: &'a [CollectionDto],
    tags: &'a [TagDto],
    datum_labels: &'a [DatumLabelOptionDto],
    tags_enabled: bool,
}

type Blocks = UseStateHandle<Vec<SearchBlockDto>>;

/// Changes one block with what the event says.
fn edit_block<E: 'static>(
    blocks: &Blocks,
    b_idx: usize,
    edit: impl Fn(&mut SearchBlockDto, E) + 'static,
) -> Callback<E> {
    let blocks = blocks.clone();
    Callback::from(move |event: E| {
        let mut next = (*blocks).clone();
        if let Some(block) = next.get_mut(b_idx) {
            edit(block, event);
        }
        blocks.set(next);
    })
}

fn selected(e: Event) -> String {
    e.target_unchecked_into::<HtmlSelectElement>().value()
}

fn typed(e: InputEvent) -> String {
    e.target_unchecked_into::<HtmlInputElement>().value()
}

fn view_condition(label: &'static str, condition: Option<&str>, onchange: Callback<Event>) -> Html {
    let is_or = condition == Some("or");
    html! {
        <select class="condition" aria-label={label} {onchange}>
            <option value="and" selected={!is_or}>{"AND"}</option>
            <option value="or" selected={is_or}>{"OR"}</option>
        </select>
    }
}

fn render_block(b_idx: usize, block: &SearchBlockDto, blocks: &Blocks, lists: &ValueLists) -> Html {
    let on_condition = edit_block(blocks, b_idx, |block, e| {
        block.condition = Some(selected(e))
    });
    let on_add_filter = edit_block(blocks, b_idx, |block, _: MouseEvent| {
        let is_first = block.filters.is_empty();
        block.filters.push(default_filter(is_first));
    });
    let on_remove_block = {
        let blocks = blocks.clone();
        Callback::from(move |_: MouseEvent| {
            let mut next = (*blocks).clone();
            remove_block(&mut next, b_idx);
            blocks.set(next);
        })
    };

    html! {
        <>
            if b_idx > 0 {
                <div class="fb-between">
                    { view_condition("Between the blocks", block.condition.as_deref(), on_condition) }
                </div>
            }
            <fieldset class="block" data-testid={format!("search-block-{b_idx}")}>
                <legend class="sr">{ format!("Block {}", b_idx + 1) }</legend>
                { for block.filters.iter().enumerate().map(|(f_idx, filter)| {
                    let is_only = block.filters.len() == 1;
                    render_filter((b_idx, f_idx), filter, is_only, blocks, lists)
                }) }
                <div class="act">
                    <Button
                        kind={ButtonKind::Text}
                        small=true
                        icon={Icon::Plus}
                        onclick={on_add_filter}
                    >
                        {"Add condition"}
                    </Button>
                    if blocks.len() > 1 {
                        <Button kind={ButtonKind::Text} small=true onclick={on_remove_block}>
                            {"Remove block"}
                        </Button>
                    }
                </div>
            </fieldset>
        </>
    }
}

fn render_filter(
    (b_idx, f_idx): (usize, usize),
    filter: &SearchFilterDto,
    is_only: bool,
    blocks: &Blocks,
    lists: &ValueLists,
) -> Html {
    let filter_type =
        SearchFilterType::from_str(&filter.filter_type).unwrap_or(SearchFilterType::Name);
    let allowed_ops = SearchOperator::for_filter(filter_type, filter.datum_type.as_deref());
    let current_op = effective_operator(filter, &allowed_ops);

    fn edit<E: 'static>(
        blocks: &Blocks,
        (b_idx, f_idx): (usize, usize),
        edit: impl Fn(&mut SearchFilterDto, E) + 'static,
    ) -> Callback<E> {
        edit_block(blocks, b_idx, move |block, event| {
            if let Some(filter) = block.filters.get_mut(f_idx) {
                edit(filter, event);
            }
        })
    }
    let place = (b_idx, f_idx);
    let on_condition = edit(blocks, place, |f, e| f.condition = Some(selected(e)));
    let on_target = edit(blocks, place, |f, e| set_target(f, &selected(e)));
    let on_operator = edit(blocks, place, |f, e| set_operator(f, &selected(e)));
    let on_remove_filter = edit_block(blocks, b_idx, move |block, _: MouseEvent| {
        remove_filter(&mut block.filters, f_idx);
    });

    html! {
        <div class="fb search-filter-row" role="group" aria-label={format!("Condition {}", f_idx + 1)}>
            if f_idx > 0 {
                { view_condition("Before this condition", filter.condition.as_deref(), on_condition) }
            } else {
                <span class="mute">{"Where"}</span>
            }
            <select aria-label="Search in" onchange={on_target}>
                { for targets(filter, lists.datum_labels, lists.tags_enabled).into_iter().map(|target| {
                    html! {
                        <option value={target.value} selected={target.selected}>{ target.label }</option>
                    }
                }) }
            </select>
            <select aria-label="Operator" onchange={on_operator}>
                { for allowed_ops.iter().map(|op| html! {
                    <option value={op.as_str()} selected={*op == current_op}>
                        { op.display_label() }
                    </option>
                }) }
            </select>
            if current_op.requires_value() {
                { view_value_input(
                    place,
                    filter,
                    lists,
                    edit(blocks, place, |f, e| f.value = Some(selected(e))),
                    edit(blocks, place, |f, e| f.value = Some(typed(e))),
                ) }
            } else {
                <span />
            }
            <Button
                icon={Icon::Close}
                icon_only=true
                disabled={is_only}
                onclick={on_remove_filter}
            >
                {"Remove condition"}
            </Button>
        </div>
    }
}

/// The control that fits what the condition compares with.
fn view_value_input(
    (b_idx, f_idx): (usize, usize),
    filter: &SearchFilterDto,
    lists: &ValueLists,
    onselect: Callback<Event>,
    oninput: Callback<InputEvent>,
) -> Html {
    let value = filter.value.clone().unwrap_or_default();
    let view_entries = |empty: &'static str, entries: Vec<(&str, &str)>, onselect| {
        html! {
            <select aria-label="Value" onchange={onselect}>
                <option value="" selected={value.is_empty()}>{ empty }</option>
                { unlisted_option(value.as_str(), entries.iter().map(|(id, _)| *id), UNLISTED_ENTRY) }
                { for entries.iter().map(|(id, name)| html! {
                    <option value={id.to_string()} selected={*id == value}>{ name }</option>
                }) }
            </select>
        }
    };
    match (filter.filter_type.as_str(), filter.datum_type.as_deref()) {
        ("collection", _) => {
            let entries = lists.collections.iter();
            let entries = entries.map(|c| (c.id.as_str(), c.title.as_str())).collect();
            view_entries("Select collection...", entries, onselect)
        }
        ("tag", _) => {
            let entries = lists.tags.iter();
            let entries = entries.map(|t| (t.id.as_str(), t.label.as_str())).collect();
            view_entries("Select tag...", entries, onselect)
        }
        ("datum", Some("checkbox")) => html! {
            <select aria-label="Value" onchange={onselect}>
                <option value="1" selected={value == "1"}>{"Checked"}</option>
                <option value="0" selected={value == "0"}>{"Unchecked"}</option>
            </select>
        },
        ("datum", Some("country")) => html! {
            <CountrySelect
                {value}
                label="Value"
                test_id={format!("search-country-{b_idx}-{f_idx}")}
                empty_label="Select country..."
                onchange={onselect}
            />
        },
        ("datum", Some("date")) => {
            html! { <input type="date" aria-label="Value" {value} {oninput} /> }
        }
        ("datum", Some("number" | "rating" | "price")) => html! {
            <input type="number" step="any" aria-label="Value" placeholder="Number" {value} {oninput} />
        },
        _ => {
            html! { <input type="text" aria-label="Value" placeholder="Value" {value} {oninput} /> }
        }
    }
}
