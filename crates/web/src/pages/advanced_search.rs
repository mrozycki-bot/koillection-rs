use std::str::FromStr;

use koillection_shared::{
    CollectionDto, DatumLabelOptionDto, ItemDto, SearchBlockDto, SearchCreateRequest, SearchDto,
    SearchExecuteRequest, SearchFilterDto, SearchFilterType, SearchOperator, SearchUpdateRequest,
    TagDto,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::layout::AppLayout;
use crate::router::Route;

#[derive(Properties, PartialEq, Default)]
pub struct AdvancedSearchProps {
    #[prop_or_default]
    pub search_id: Option<String>,
}

fn default_filter(is_first: bool) -> SearchFilterDto {
    SearchFilterDto {
        id: None,
        condition: if is_first {
            None
        } else {
            Some("and".to_string())
        },
        filter_type: "name".to_string(),
        datum_label: None,
        datum_type: None,
        operator: "contains".to_string(),
        value: Some(String::new()),
    }
}

fn default_block(is_first: bool) -> SearchBlockDto {
    SearchBlockDto {
        id: None,
        condition: if is_first {
            None
        } else {
            Some("and".to_string())
        },
        filters: vec![default_filter(true)],
    }
}

#[function_component(AdvancedSearchPage)]
pub fn advanced_search_page(props: &AdvancedSearchProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let current_id = props.search_id.clone();

    let saved_searches = use_state(Vec::<SearchDto>::new);
    let collections = use_state(Vec::<CollectionDto>::new);
    let tags = use_state(Vec::<TagDto>::new);
    let datum_labels = use_state(Vec::<DatumLabelOptionDto>::new);

    let search_name = use_state(String::new);
    let blocks = use_state(|| vec![default_block(true)]);
    let results = use_state(|| Option::<Vec<ItemDto>>::None);
    let error = use_state(|| Option::<String>::None);
    let notice = use_state(|| Option::<String>::None);
    let running = use_state(|| false);

    // Load saved searches, collections, tags, datum labels, and active saved search (if any)
    {
        let saved_searches = saved_searches.clone();
        let collections = collections.clone();
        let tags = tags.clone();
        let datum_labels = datum_labels.clone();
        let search_name = search_name.clone();
        let blocks = blocks.clone();
        let results = results.clone();
        let error = error.clone();
        let current_id = current_id.clone();

        use_effect_with(current_id, move |sid| {
            let sid = sid.clone();
            spawn_local(async move {
                if let Ok(list) = api::fetch_advanced_searches().await {
                    saved_searches.set(list);
                }
                if let Ok(cols) = api::fetch_all_collections().await {
                    collections.set(cols);
                }
                if let Ok(t) = api::fetch_tags(None).await {
                    tags.set(t);
                }
                if let Ok(dl) = api::fetch_datum_label_options().await {
                    datum_labels.set(dl);
                }

                if let Some(id) = sid {
                    match api::fetch_advanced_search(&id).await {
                        Ok(saved) => {
                            search_name.set(saved.name);
                            let loaded_blocks = if saved.blocks.is_empty() {
                                vec![default_block(true)]
                            } else {
                                saved.blocks.clone()
                            };
                            blocks.set(loaded_blocks.clone());
                            if let Ok(exec) = api::execute_advanced_search(&SearchExecuteRequest {
                                blocks: loaded_blocks,
                            })
                            .await
                            {
                                results.set(Some(exec.items));
                            }
                        }
                        Err(err) => error.set(Some(err)),
                    }
                } else {
                    search_name.set(String::new());
                    blocks.set(vec![default_block(true)]);
                    results.set(None);
                }
            });
            || ()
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

    let on_execute = {
        let blocks = blocks.clone();
        let results = results.clone();
        let error = error.clone();
        let notice = notice.clone();
        let running = running.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            running.set(true);
            error.set(None);
            notice.set(None);
            let payload = SearchExecuteRequest {
                blocks: (*blocks).clone(),
            };
            let results = results.clone();
            let error = error.clone();
            let running = running.clone();
            spawn_local(async move {
                match api::execute_advanced_search(&payload).await {
                    Ok(resp) => {
                        results.set(Some(resp.items));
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
            let cur_id = current_id.clone();
            let saved_searches = saved_searches.clone();
            let results = results.clone();
            let error = error.clone();
            let notice = notice.clone();
            let running = running.clone();
            let navigator = navigator.clone();
            spawn_local(async move {
                let save_res = if let Some(id) = cur_id {
                    api::update_advanced_search(
                        &id,
                        &SearchUpdateRequest {
                            name: Some(name),
                            blocks: Some(cur_blocks.clone()),
                        },
                    )
                    .await
                } else {
                    api::create_advanced_search(&SearchCreateRequest {
                        name,
                        blocks: cur_blocks.clone(),
                    })
                    .await
                };

                match save_res {
                    Ok(saved) => {
                        if let Ok(list) = api::fetch_advanced_searches().await {
                            saved_searches.set(list);
                        }
                        if let Ok(exec) = api::execute_advanced_search(&SearchExecuteRequest {
                            blocks: cur_blocks,
                        })
                        .await
                        {
                            results.set(Some(exec.items));
                        }
                        notice.set(Some(format!("Saved search \"{}\".", saved.name)));
                        running.set(false);
                        navigator.push(&Route::AdvancedSearchDetail { id: saved.id });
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
        let error = error.clone();
        Callback::from(move |id: String| {
            let saved_searches = saved_searches.clone();
            let current_id = current_id.clone();
            let navigator = navigator.clone();
            let error = error.clone();
            spawn_local(async move {
                match api::delete_advanced_search(&id).await {
                    Ok(()) => {
                        if let Ok(list) = api::fetch_advanced_searches().await {
                            saved_searches.set(list);
                        }
                        if current_id.as_deref() == Some(id.as_str()) {
                            navigator.push(&Route::AdvancedSearch);
                        }
                    }
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };

    html! {
        <AppLayout title="Advanced Item Search">
            <div class="advanced-search-page" data-testid="advanced-search-page">
                <div class="page-header">
                    <h2>{"Advanced Item Search"}</h2>
                    <Link<Route> to={Route::AdvancedSearch} classes="btn btn-secondary btn-sm">
                        {"New Search"}
                    </Link<Route>>
                </div>

                if let Some(ref err) = *error {
                    <div class="alert alert-error">{ err }</div>
                }
                if let Some(ref msg) = *notice {
                    <div class="alert alert-success">{ msg }</div>
                }

                <div class="advanced-search-layout">
                    <aside class="card saved-searches-panel" data-testid="saved-searches-panel">
                        <h3>{"Saved Searches"}</h3>
                        if saved_searches.is_empty() {
                            <p class="text-muted">{"No saved searches yet."}</p>
                        } else {
                            <ul class="saved-searches-list">
                                { for saved_searches.iter().map(|s| {
                                    let sid = s.id.clone();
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
                                                onclick={Callback::from(move |_| on_del.emit(sid.clone()))}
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
                                    &datum_labels,
                                )
                            }) }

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

                        if let Some(ref items) = *results {
                            <section class="search-results" data-testid="advanced-search-results">
                                <h3>{ format!("Results ({})", items.len()) }</h3>
                                if items.is_empty() {
                                    <div class="empty-state">{"No items matched your filters."}</div>
                                } else {
                                    <div class="card-grid">
                                        { for items.iter().map(|item| {
                                            html! {
                                                <Link<Route> to={Route::ItemDetail { id: item.id.clone() }} classes="entity-card">
                                                    <div class="entity-card-title">{ &item.name }</div>
                                                    <div class="entity-card-meta">{ format!("Qty: {}", item.quantity) }</div>
                                                </Link<Route>>
                                            }
                                        }) }
                                    </div>
                                }
                            </section>
                        }
                    </div>
                </div>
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
            if next.len() > 1 {
                next.remove(b_idx);
                if let Some(first) = next.first_mut() {
                    first.condition = None;
                }
                blocks.set(next);
            }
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
                render_filter(b_idx, f_idx, filter, blocks, collections, tags, datum_labels)
            }) }

            <button type="button" class="btn btn-secondary btn-xs" onclick={on_add_filter}>
                {"+ Add Filter"}
            </button>
        </div>
    }
}

fn render_filter(
    b_idx: usize,
    f_idx: usize,
    filter: &SearchFilterDto,
    blocks: &UseStateHandle<Vec<SearchBlockDto>>,
    collections: &[CollectionDto],
    tags: &[TagDto],
    datum_labels: &[DatumLabelOptionDto],
) -> Html {
    let filter_type =
        SearchFilterType::from_str(&filter.filter_type).unwrap_or(SearchFilterType::Name);
    let allowed_ops = SearchOperator::for_filter(filter_type, filter.datum_type.as_deref());
    let current_op = SearchOperator::from_str(&filter.operator)
        .ok()
        .filter(|op| allowed_ops.contains(op))
        .or_else(|| allowed_ops.first().copied())
        .unwrap_or(SearchOperator::Equal);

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
                f.filter_type = new_type.as_str().to_string();
                if new_type == SearchFilterType::Datum {
                    if let Some(ref dl) = first_datum {
                        f.datum_label = Some(dl.label.clone());
                        f.datum_type = Some(dl.datum_type.clone());
                    }
                } else {
                    f.datum_label = None;
                    f.datum_type = None;
                }
                let ops = SearchOperator::for_filter(new_type, f.datum_type.as_deref());
                f.operator = ops
                    .first()
                    .copied()
                    .unwrap_or(SearchOperator::Equal)
                    .as_str()
                    .to_string();
                f.value = Some(String::new());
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
                    f.datum_label = Some(label.to_string());
                    f.datum_type = Some(dtype.to_string());
                    let ops = SearchOperator::for_filter(SearchFilterType::Datum, Some(dtype));
                    f.operator = ops
                        .first()
                        .copied()
                        .unwrap_or(SearchOperator::Equal)
                        .as_str()
                        .to_string();
                    f.value = Some(String::new());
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
                f.operator = val;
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
                if b.filters.len() > 1 {
                    b.filters.remove(f_idx);
                    if let Some(first) = b.filters.first_mut() {
                        first.condition = None;
                    }
                }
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
                { for SearchFilterType::ALL.iter().map(|ft| {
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
