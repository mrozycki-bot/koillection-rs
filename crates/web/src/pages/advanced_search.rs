use std::cell::Cell;
use std::rc::Rc;
use std::str::FromStr;

use koillection_shared::{
    CollectionDto, DatumLabelOptionDto, DisplayConfigurationDto, Feature, ItemDto, SearchBlockDto,
    SearchCreateRequest, SearchDto, SearchExecuteRequest, SearchFilterDto, SearchFilterType,
    SearchOperator, SearchUpdateRequest, TagDto,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::use_preferences;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::country_select::CountrySelect;
use crate::components::entry_grid::view_item_grid;
use crate::components::entry_table::EntryRow;
use crate::components::features::use_feature;
use crate::components::form_state::{
    list_or_warning, unlisted_option, use_page_open, view_load_error, view_loading, view_warnings,
    UNLISTED_ENTRY,
};
use crate::components::layout::AppLayout;
use crate::components::list_options::{ListOptionsFields, OptionsOf};
use crate::components::states::{Empty, Message, MessageKind};
use crate::formats::use_formats;
use crate::logic::display_settings::{changed_mode_patch, ListOptions, DEFAULT_DISPLAY_MODE};
use crate::logic::search_builder::{
    default_block, default_filter, effective_operator, loaded_blocks, offered_types, remove_block,
    remove_filter, set_datum_field, set_filter_type, set_operator,
};
use crate::pages::collection_detail::render_items_list;
use crate::pages::item_detail::delete_item_request;
use crate::router::Route;

/// The found items with the display settings that were chosen when the search was started.
#[derive(Clone, PartialEq)]
struct Results {
    items: Vec<ItemDto>,
    display_mode: String,
    options: ListOptions,
}

/// Searches with the columns that the display settings need.
async fn search_items(
    blocks: Vec<SearchBlockDto>,
    display_mode: String,
    options: ListOptions,
) -> Result<Results, String> {
    let columns = if display_mode == "list" {
        options.columns.clone()
    } else {
        Vec::new()
    };
    let found = api::execute_advanced_search(&SearchExecuteRequest { blocks, columns }).await?;
    Ok(Results {
        items: found.items,
        display_mode,
        options,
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
        let load_warnings = load_warnings.clone();

        use_effect_with((current_id.clone(), *load_attempt), move |(sid, _)| {
            let sid = sid.clone();
            loading.set(true);
            load_error.set(None);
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
                            let found =
                                search_items(loaded_blocks, config.display_mode, options).await;
                            if let Some(found) = found.ok().filter(|_| !outdated.get()) {
                                results.set(Some(found));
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
        Callback::from(move |e: InputEvent| {
            search_name.set(e.target_unchecked_into::<HtmlInputElement>().value());
        })
    };

    let on_add_block = {
        let blocks = blocks.clone();
        Callback::from(move |_| {
            let mut next = (*blocks).clone();
            let is_first = next.is_empty();
            next.push(default_block(is_first));
            blocks.set(next);
        })
    };

    let on_mode_change = {
        let display_mode = display_mode.clone();
        Callback::from(move |e: Event| {
            display_mode.set(e.target_unchecked_into::<HtmlSelectElement>().value());
        })
    };

    let on_execute = {
        let blocks = blocks.clone();
        let display_mode = display_mode.clone();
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
            let search = search_items(
                (*blocks).clone(),
                (*display_mode).clone(),
                (*options).clone(),
            );
            let results = results.clone();
            let error = error.clone();
            let running = running.clone();
            spawn_local(async move {
                match search.await {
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
        Callback::from(move |_| {
            let name = search_name.trim().to_string();
            if name.is_empty() {
                error.set(Some("Please enter a name to save this search.".to_string()));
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
                        if let Ok(found) = search_items(cur_blocks, cur_mode, cur_options).await {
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

    html! {
        <AppLayout title="Advanced Item Search">
            <div class="advanced-search-page" data-testid="advanced-search-page">
                <div class="page-header">
                    <h1>{"Advanced Item Search"}</h1>
                    <Link<Route> to={Route::AdvancedSearch} classes="btn btn-secondary btn-sm">
                        {"New Search"}
                    </Link<Route>>
                </div>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }
                if let Some(ref msg) = *notice {
                    <Message kind={MessageKind::Ok}>{ msg }</Message>
                }

                <div class="advanced-search-layout">
                    <aside class="card saved-searches-panel" data-testid="saved-searches-panel">
                        <h2>{"Saved Searches"}</h2>
                        if saved_searches.is_empty() {
                            <p class="text-muted">{"No saved searches yet."}</p>
                        } else {
                            <ul class="saved-searches-list">
                                { for saved_searches.iter().map(|s| {
                                    let to_delete = (s.id.clone(), s.name.clone());
                                    let on_del = on_delete_saved.clone();
                                    let is_active = current_id.as_deref() == Some(s.id.as_str());
                                    html! {
                                        <li class={if is_active { "saved-search-item active" } else { "saved-search-item" }}>
                                            <Link<Route> to={Route::AdvancedSearchDetail { id: s.id.clone() }}>
                                                <span>{ &s.name }</span>
                                                if let Some(cnt) = s.number_of_results {
                                                    <span class="badge">{ cnt }</span>
                                                }
                                            </Link<Route>>
                                            <button
                                                type="button"
                                                class="btn btn-danger btn-xs"
                                                aria-label={format!("Delete saved search {}", s.name)}
                                                data-testid="delete-saved-search-btn"
                                                onclick={Callback::from(move |_| on_del.emit(to_delete.clone()))}
                                            >
                                                {"×"}
                                            </button>
                                        </li>
                                    }
                                }) }
                            </ul>
                        }
                    </aside>

                    <div class="advanced-search-builder">
                        { view_warnings(&load_warnings) }
                        if *loading {
                            { view_loading() }
                        } else if let Some(ref err) = *load_error {
                            { view_load_error(err, {
                                let load_attempt = load_attempt.clone();
                                Callback::from(move |()| load_attempt.set(*load_attempt + 1))
                            }) }
                        } else {
                        <form class="card" onsubmit={on_execute} data-testid="advanced-search-form">
                            <div class="form-group">
                                <label>{"Search Name (optional for ad-hoc, required to save)"}</label>
                                <input
                                    type="text"
                                    class="form-input"
                                    data-testid="advanced-search-name-input"
                                    placeholder="e.g. High-rated Sci-Fi items"
                                    value={(*search_name).clone()}
                                    oninput={on_name_input}
                                />
                            </div>

                            { for blocks.iter().enumerate().map(|(b_idx, block)| {
                                render_block(
                                    b_idx,
                                    block,
                                    &blocks,
                                    &collections,
                                    &tags,
                                    tags_enabled,
                                    &datum_labels,
                                )
                            }) }

                            <div class="form-group">
                                <label for="advanced-search-mode">{"Display Mode"}</label>
                                <select id="advanced-search-mode" onchange={on_mode_change}>
                                    <option value="grid" selected={*display_mode == "grid"}>{"Grid"}</option>
                                    <option value="list" selected={*display_mode == "list"}>{"List"}</option>
                                </select>
                            </div>
                            <ListOptionsFields
                                title="Results List"
                                list={OptionsOf::SearchResults}
                                {options}
                            />

                            <div class="form-actions">
                                <button
                                    type="button"
                                    class="btn btn-secondary"
                                    data-testid="add-block-btn"
                                    onclick={on_add_block}
                                >
                                    {"+ Add Block"}
                                </button>
                                <button
                                    type="submit"
                                    class="btn btn-primary"
                                    data-testid="advanced-search-run-btn"
                                    disabled={*running}
                                >
                                    { if *running { "Searching..." } else { "Search" } }
                                </button>
                                <button
                                    type="button"
                                    class="btn btn-secondary"
                                    data-testid="advanced-search-save-btn"
                                    disabled={*running}
                                    onclick={on_save.clone()}
                                >
                                    {"Save & Search"}
                                </button>
                            </div>
                        </form>
                        }

                        if let Some(Results { items, display_mode, options }) = &*results {
                            <section class="search-results" data-testid="advanced-search-results">
                                <h2>{ format!("Results ({})", items.len()) }</h2>
                                if items.is_empty() {
                                    <Empty title="No items matched your filters." />
                                } else if display_mode == "list" {
                                    { render_items_list(
                                        items,
                                        options.clone(),
                                        |id| Route::ItemDetail { id },
                                        Some(on_delete_item),
                                    ) }
                                } else {
                                    { view_item_grid(items, options, preferences.names_in_grid, &formats) }
                                }
                            </section>
                        }
                    </div>
                </div>
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

fn render_block(
    b_idx: usize,
    block: &SearchBlockDto,
    blocks: &UseStateHandle<Vec<SearchBlockDto>>,
    collections: &[CollectionDto],
    tags: &[TagDto],
    tags_enabled: bool,
    datum_labels: &[DatumLabelOptionDto],
) -> Html {
    let on_block_cond_change = {
        let blocks = blocks.clone();
        Callback::from(move |e: Event| {
            let val = e.target_unchecked_into::<HtmlSelectElement>().value();
            let mut next = (*blocks).clone();
            if let Some(b) = next.get_mut(b_idx) {
                b.condition = Some(val);
            }
            blocks.set(next);
        })
    };

    let on_remove_block = {
        let blocks = blocks.clone();
        Callback::from(move |_| {
            let mut next = (*blocks).clone();
            remove_block(&mut next, b_idx);
            blocks.set(next);
        })
    };

    let on_add_filter = {
        let blocks = blocks.clone();
        Callback::from(move |_| {
            let mut next = (*blocks).clone();
            if let Some(b) = next.get_mut(b_idx) {
                let is_first = b.filters.is_empty();
                b.filters.push(default_filter(is_first));
            }
            blocks.set(next);
        })
    };

    html! {
        <div class="search-block" data-testid={format!("search-block-{b_idx}")}>
            <div class="search-block-header">
                if b_idx > 0 {
                    <select
                        class="condition-select"
                        value={block.condition.clone().unwrap_or_else(|| "and".to_string())}
                        onchange={on_block_cond_change}
                    >
                        <option value="and">{"AND"}</option>
                        <option value="or">{"OR"}</option>
                    </select>
                }
                <span class="block-title">{ format!("Block {}", b_idx + 1) }</span>
                if blocks.len() > 1 {
                    <button type="button" class="btn btn-danger btn-xs" onclick={on_remove_block}>
                        {"Remove Block"}
                    </button>
                }
            </div>

            { for block.filters.iter().enumerate().map(|(f_idx, filter)| {
                render_filter((b_idx, f_idx), filter, blocks, collections, tags, tags_enabled, datum_labels)
            }) }

            <button type="button" class="btn btn-secondary btn-xs" onclick={on_add_filter}>
                {"+ Add Filter"}
            </button>
        </div>
    }
}

fn render_filter(
    (b_idx, f_idx): (usize, usize),
    filter: &SearchFilterDto,
    blocks: &UseStateHandle<Vec<SearchBlockDto>>,
    collections: &[CollectionDto],
    tags: &[TagDto],
    tags_enabled: bool,
    datum_labels: &[DatumLabelOptionDto],
) -> Html {
    let filter_type =
        SearchFilterType::from_str(&filter.filter_type).unwrap_or(SearchFilterType::Name);
    let allowed_ops = SearchOperator::for_filter(filter_type, filter.datum_type.as_deref());
    let current_op = effective_operator(filter, &allowed_ops);

    let on_cond_change = {
        let blocks = blocks.clone();
        Callback::from(move |e: Event| {
            let val = e.target_unchecked_into::<HtmlSelectElement>().value();
            let mut next = (*blocks).clone();
            if let Some(f) = next.get_mut(b_idx).and_then(|b| b.filters.get_mut(f_idx)) {
                f.condition = Some(val);
            }
            blocks.set(next);
        })
    };

    let on_type_change = {
        let blocks = blocks.clone();
        let first_datum = datum_labels.first().cloned();
        Callback::from(move |e: Event| {
            let val = e.target_unchecked_into::<HtmlSelectElement>().value();
            let new_type = SearchFilterType::from_str(&val).unwrap_or(SearchFilterType::Name);
            let mut next = (*blocks).clone();
            if let Some(f) = next.get_mut(b_idx).and_then(|b| b.filters.get_mut(f_idx)) {
                set_filter_type(f, new_type, first_datum.as_ref());
            }
            blocks.set(next);
        })
    };

    let on_datum_change = {
        let blocks = blocks.clone();
        Callback::from(move |e: Event| {
            let val = e.target_unchecked_into::<HtmlSelectElement>().value();
            if let Some((label, dtype)) = val.split_once(":::") {
                let mut next = (*blocks).clone();
                if let Some(f) = next.get_mut(b_idx).and_then(|b| b.filters.get_mut(f_idx)) {
                    set_datum_field(f, label, dtype);
                }
                blocks.set(next);
            }
        })
    };

    let on_operator_change = {
        let blocks = blocks.clone();
        Callback::from(move |e: Event| {
            let val = e.target_unchecked_into::<HtmlSelectElement>().value();
            let mut next = (*blocks).clone();
            if let Some(f) = next.get_mut(b_idx).and_then(|b| b.filters.get_mut(f_idx)) {
                set_operator(f, &val);
            }
            blocks.set(next);
        })
    };

    let on_value_input = {
        let blocks = blocks.clone();
        Callback::from(move |e: InputEvent| {
            let val = e.target_unchecked_into::<HtmlInputElement>().value();
            let mut next = (*blocks).clone();
            if let Some(f) = next.get_mut(b_idx).and_then(|b| b.filters.get_mut(f_idx)) {
                f.value = Some(val);
            }
            blocks.set(next);
        })
    };

    let on_value_select = {
        let blocks = blocks.clone();
        Callback::from(move |e: Event| {
            let val = e.target_unchecked_into::<HtmlSelectElement>().value();
            let mut next = (*blocks).clone();
            if let Some(f) = next.get_mut(b_idx).and_then(|b| b.filters.get_mut(f_idx)) {
                f.value = Some(val);
            }
            blocks.set(next);
        })
    };

    let on_remove_filter = {
        let blocks = blocks.clone();
        Callback::from(move |_| {
            let mut next = (*blocks).clone();
            if let Some(b) = next.get_mut(b_idx) {
                remove_filter(&mut b.filters, f_idx);
            }
            blocks.set(next);
        })
    };

    let current_val = filter.value.clone().unwrap_or_default();
    let current_datum_key = format!(
        "{}:::{}",
        filter.datum_label.as_deref().unwrap_or(""),
        filter.datum_type.as_deref().unwrap_or("")
    );

    html! {
        <div class="search-filter-row">
            if f_idx > 0 {
                <select
                    class="condition-select"
                    value={filter.condition.clone().unwrap_or_else(|| "and".to_string())}
                    onchange={on_cond_change}
                >
                    <option value="and">{"AND"}</option>
                    <option value="or">{"OR"}</option>
                </select>
            }

            <select value={filter_type.as_str()} onchange={on_type_change}>
                { for offered_types(filter_type, tags_enabled).iter().map(|ft| {
                    html! {
                        <option value={ft.as_str()} selected={*ft == filter_type}>
                            { ft.display_label() }
                        </option>
                    }
                }) }
            </select>

            if filter_type == SearchFilterType::Datum {
                <select value={current_datum_key.clone()} onchange={on_datum_change}>
                    <option value="">{"Select field..."}</option>
                    { for datum_labels.iter().map(|dl| {
                        let key = format!("{}:::{}", dl.label, dl.datum_type);
                        html! {
                            <option value={key.clone()} selected={key == current_datum_key}>
                                { format!("{} ({})", dl.label, dl.datum_type) }
                            </option>
                        }
                    }) }
                </select>
            }

            <select value={current_op.as_str()} onchange={on_operator_change}>
                { for allowed_ops.iter().map(|op| {
                    html! {
                        <option value={op.as_str()} selected={*op == current_op}>
                            { op.display_label() }
                        </option>
                    }
                }) }
            </select>

            if current_op.requires_value() {
                if filter_type == SearchFilterType::Collection {
                    <select value={current_val.clone()} onchange={on_value_select}>
                        <option value="">{"Select collection..."}</option>
                        { for collections.iter().map(|c| {
                            html! {
                                <option value={c.id.clone()} selected={c.id == current_val}>
                                    { &c.title }
                                </option>
                            }
                        }) }
                    </select>
                } else if filter_type == SearchFilterType::Tag {
                    <select value={current_val.clone()} onchange={on_value_select}>
                        <option value="">{"Select tag..."}</option>
                        { unlisted_option(
                            current_val.as_str(),
                            tags.iter().map(|t| t.id.as_str()),
                            UNLISTED_ENTRY,
                        ) }
                        { for tags.iter().map(|t| {
                            html! {
                                <option value={t.id.clone()} selected={t.id == current_val}>
                                    { &t.label }
                                </option>
                            }
                        }) }
                    </select>
                } else if filter_type == SearchFilterType::Datum && filter.datum_type.as_deref() == Some("date") {
                    <input
                        type="date"
                        value={current_val}
                        oninput={on_value_input}
                    />
                } else if filter_type == SearchFilterType::Datum
                    && matches!(filter.datum_type.as_deref(), Some("number" | "rating" | "price"))
                {
                    <input
                        type="number"
                        step="any"
                        placeholder="Number..."
                        value={current_val}
                        oninput={on_value_input}
                    />
                } else if filter_type == SearchFilterType::Datum && filter.datum_type.as_deref() == Some("checkbox") {
                    <select value={current_val.clone()} onchange={on_value_select}>
                        <option value="1" selected={current_val == "1"}>{"Checked"}</option>
                        <option value="0" selected={current_val == "0"}>{"Unchecked"}</option>
                    </select>
                } else if filter_type == SearchFilterType::Datum && filter.datum_type.as_deref() == Some("country") {
                    <CountrySelect
                        value={current_val}
                        test_id={format!("search-country-{b_idx}-{f_idx}")}
                        empty_label="Select country..."
                        onchange={on_value_select}
                    />
                } else {
                    <input
                        type="text"
                        placeholder="Value..."
                        value={current_val}
                        oninput={on_value_input}
                    />
                }
            }

            <button type="button" class="btn btn-danger btn-xs" onclick={on_remove_filter}>
                {"×"}
            </button>
        </div>
    }
}
