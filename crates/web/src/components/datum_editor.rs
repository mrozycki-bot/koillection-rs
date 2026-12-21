use std::collections::HashSet;

use koillection_shared::{
    choice_list_iri, collection_iri, extract_id_from_iri, item_iri, ChoiceListDto,
    DatumCreateRequest, DatumDto, DatumType, DatumUpdateRequest, TemplateDto,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;

use crate::api;

/// Editable in-memory representation of a `Datum` row in Item/Collection forms.
#[derive(Clone, PartialEq)]
pub struct DraftDatum {
    pub id: Option<String>,
    pub datum_type: String,
    pub label: String,
    pub value: String,
    pub currency: String,
    pub choice_list_id: String,
    pub visibility: String,
    pub pending_file: Option<File>,
    pub existing_media: Option<String>,
}

impl DraftDatum {
    pub fn from_dto(dto: &DatumDto) -> Self {
        let value = if dto.datum_type == "list" {
            dto.value
                .as_deref()
                .and_then(|v| serde_json::from_str::<Vec<String>>(v).ok())
                .map(|arr| arr.join(", "))
                .unwrap_or_else(|| dto.value.clone().unwrap_or_default())
        } else {
            dto.value.clone().unwrap_or_default()
        };

        let existing_media = dto
            .image
            .clone()
            .or_else(|| dto.file.clone())
            .or_else(|| dto.video.clone());

        Self {
            id: Some(dto.id.clone()),
            datum_type: dto.datum_type.clone(),
            label: dto.label.clone().unwrap_or_default(),
            value,
            currency: dto.currency.clone().unwrap_or_default(),
            choice_list_id: dto
                .choice_list
                .as_deref()
                .map(extract_id_from_iri)
                .unwrap_or("")
                .to_string(),
            visibility: dto.visibility.clone(),
            pending_file: None,
            existing_media,
        }
    }

    pub fn new_empty(datum_type: &str) -> Self {
        Self {
            id: None,
            datum_type: datum_type.to_string(),
            label: String::new(),
            value: if datum_type == "checkbox" {
                "0".to_string()
            } else {
                String::new()
            },
            currency: String::new(),
            choice_list_id: String::new(),
            visibility: "public".to_string(),
            pending_file: None,
            existing_media: None,
        }
    }

    fn serialized_value(&self) -> Option<String> {
        let is_media = matches!(
            self.datum_type.as_str(),
            "image" | "sign" | "file" | "video"
        );
        if is_media {
            return None;
        }
        if self.datum_type == "list" {
            let items: Vec<String> = self
                .value
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect();
            if items.is_empty() {
                return None;
            }
            return serde_json::to_string(&items).ok();
        }
        if self.value.is_empty() {
            None
        } else {
            Some(self.value.clone())
        }
    }
}

#[derive(Properties, PartialEq)]
pub struct DatumEditorProps {
    pub drafts: Vec<DraftDatum>,
    pub on_change: Callback<Vec<DraftDatum>>,
    #[prop_or_default]
    pub collection_id_for_suggestions: Option<String>,
}

#[function_component(DatumEditor)]
pub fn datum_editor(props: &DatumEditorProps) -> Html {
    let templates = use_state(Vec::<TemplateDto>::new);
    let choice_lists = use_state(Vec::<ChoiceListDto>::new);
    let selected_template = use_state(String::new);
    let new_type = use_state(|| "text".to_string());

    {
        let templates = templates.clone();
        let choice_lists = choice_lists.clone();
        use_effect_with((), move |_| {
            spawn_local(async move {
                if let Ok(list) = api::fetch_templates().await {
                    templates.set(list);
                }
                if let Ok(list) = api::fetch_choice_lists().await {
                    choice_lists.set(list);
                }
            });
            || ()
        });
    }

    let on_add_field = {
        let drafts = props.drafts.clone();
        let on_change = props.on_change.clone();
        let new_type = new_type.clone();
        Callback::from(move |_| {
            let mut next = drafts.clone();
            next.push(DraftDatum::new_empty(&new_type));
            on_change.emit(next);
        })
    };

    let on_load_template = {
        let drafts = props.drafts.clone();
        let on_change = props.on_change.clone();
        let selected_template = selected_template.clone();
        Callback::from(move |_| {
            let tid = (*selected_template).clone();
            if tid.is_empty() {
                return;
            }
            let drafts = drafts.clone();
            let on_change = on_change.clone();
            spawn_local(async move {
                if let Ok(fields) = api::fetch_template_fields(&tid).await {
                    let mut next = drafts.clone();
                    let existing_labels: HashSet<String> =
                        next.iter().map(|d| d.label.clone()).collect();
                    for f in fields {
                        if f.field_type != "blank-line" && existing_labels.contains(&f.name) {
                            continue;
                        }
                        let mut d = DraftDatum::new_empty(&f.field_type);
                        d.label = f.name;
                        d.visibility = f.visibility;
                        d.choice_list_id = f
                            .choice_list
                            .as_deref()
                            .map(extract_id_from_iri)
                            .unwrap_or("")
                            .to_string();
                        next.push(d);
                    }
                    on_change.emit(next);
                }
            });
        })
    };

    let on_load_common = {
        let drafts = props.drafts.clone();
        let on_change = props.on_change.clone();
        let col_id = props.collection_id_for_suggestions.clone();
        Callback::from(move |_| {
            let Some(cid) = col_id.clone().filter(|s| !s.is_empty()) else {
                return;
            };
            let drafts = drafts.clone();
            let on_change = on_change.clone();
            spawn_local(async move {
                if let Ok(fields) = api::fetch_collection_common_fields(&cid).await {
                    let mut next = drafts.clone();
                    let existing_labels: HashSet<String> =
                        next.iter().map(|d| d.label.clone()).collect();
                    for f in fields {
                        if existing_labels.contains(&f.label) {
                            continue;
                        }
                        let mut d = DraftDatum::new_empty(&f.datum_type);
                        d.label = f.label;
                        d.visibility = f.visibility;
                        d.choice_list_id = f
                            .choice_list
                            .as_deref()
                            .map(extract_id_from_iri)
                            .unwrap_or("")
                            .to_string();
                        next.push(d);
                    }
                    on_change.emit(next);
                }
            });
        })
    };

    let on_load_collection_fields = {
        let drafts = props.drafts.clone();
        let on_change = props.on_change.clone();
        let col_id = props.collection_id_for_suggestions.clone();
        Callback::from(move |_| {
            let Some(cid) = col_id.clone().filter(|s| !s.is_empty()) else {
                return;
            };
            let drafts = drafts.clone();
            let on_change = on_change.clone();
            spawn_local(async move {
                if let Ok(fields) = api::fetch_collection_fields(&cid).await {
                    let mut next = drafts.clone();
                    let existing_labels: HashSet<String> =
                        next.iter().map(|d| d.label.clone()).collect();
                    for f in fields {
                        if f.datum_type != "blank-line" && existing_labels.contains(&f.label) {
                            continue;
                        }
                        let mut d = DraftDatum::new_empty(&f.datum_type);
                        d.label = f.label;
                        d.visibility = f.visibility;
                        d.choice_list_id = f
                            .choice_list
                            .as_deref()
                            .map(extract_id_from_iri)
                            .unwrap_or("")
                            .to_string();
                        next.push(d);
                    }
                    on_change.emit(next);
                }
            });
        })
    };

    html! {
        <div class="datum-editor" data-testid="datum-editor">
            <div class="section-header">
                <h3>{"Additional Data"}</h3>
            </div>

            <div class="datum-toolbar">
                <div class="datum-toolbar-group">
                    <select
                        data-testid="datum-new-type-select"
                        value={(*new_type).clone()}
                        onchange={{
                            let new_type = new_type.clone();
                            Callback::from(move |e: Event| {
                                let sel: HtmlSelectElement = e.target_unchecked_into();
                                new_type.set(sel.value());
                            })
                        }}
                    >
                        { for DatumType::ALL.iter().map(|t| {
                            let val = t.as_str();
                            html! {
                                <option value={val} selected={*new_type == val}>
                                    { t.display_label() }
                                </option>
                            }
                        }) }
                    </select>
                    <button
                        type="button"
                        class="btn btn-secondary btn-sm"
                        data-testid="datum-add-btn"
                        onclick={on_add_field}
                    >
                        {"+ Add Field"}
                    </button>
                </div>

                if !templates.is_empty() {
                    <div class="datum-toolbar-group">
                        <select
                            data-testid="datum-load-template-select"
                            value={(*selected_template).clone()}
                            onchange={{
                                let selected_template = selected_template.clone();
                                Callback::from(move |e: Event| {
                                    let sel: HtmlSelectElement = e.target_unchecked_into();
                                    selected_template.set(sel.value());
                                })
                            }}
                        >
                            <option value="" selected={selected_template.is_empty()}>{"Load from template..."}</option>
                            { for templates.iter().map(|t| {
                                let tid = t.id.clone();
                                html! {
                                    <option value={tid.clone()} selected={*selected_template == tid}>
                                        { &t.name }
                                    </option>
                                }
                            }) }
                        </select>
                        <button
                            type="button"
                            class="btn btn-secondary btn-sm"
                            data-testid="datum-load-template-btn"
                            onclick={on_load_template}
                        >
                            {"Load"}
                        </button>
                    </div>
                }

                if props.collection_id_for_suggestions.as_deref().is_some_and(|s| !s.is_empty()) {
                    <div class="datum-toolbar-group">
                        <button
                            type="button"
                            class="btn btn-secondary btn-sm"
                            data-testid="datum-load-common-btn"
                            onclick={on_load_common}
                        >
                            {"Load Common Fields"}
                        </button>
                        <button
                            type="button"
                            class="btn btn-secondary btn-sm"
                            data-testid="datum-load-collection-fields-btn"
                            onclick={on_load_collection_fields}
                        >
                            {"Load Collection Fields"}
                        </button>
                    </div>
                }
            </div>

            { for props.drafts.iter().enumerate().map(|(idx, draft)| {
                render_draft_row(idx, draft, &props.drafts, &props.on_change, &choice_lists)
            }) }
        </div>
    }
}

fn render_draft_row(
    idx: usize,
    draft: &DraftDatum,
    all_drafts: &[DraftDatum],
    on_change: &Callback<Vec<DraftDatum>>,
    choice_lists: &[ChoiceListDto],
) -> Html {
    let total = all_drafts.len();

    let on_move_up = {
        let all = all_drafts.to_vec();
        let on_change = on_change.clone();
        Callback::from(move |_| {
            if idx > 0 {
                let mut next = all.clone();
                next.swap(idx - 1, idx);
                on_change.emit(next);
            }
        })
    };

    let on_move_down = {
        let all = all_drafts.to_vec();
        let on_change = on_change.clone();
        Callback::from(move |_| {
            if idx + 1 < total {
                let mut next = all.clone();
                next.swap(idx, idx + 1);
                on_change.emit(next);
            }
        })
    };

    let on_remove = {
        let all = all_drafts.to_vec();
        let on_change = on_change.clone();
        Callback::from(move |_| {
            let mut next = all.clone();
            next.remove(idx);
            on_change.emit(next);
        })
    };

    let is_blank = draft.datum_type == "blank-line";

    html! {
        <div class="datum-editor-row" data-testid={format!("datum-row-{idx}")}>
            <div class="datum-editor-row-header">
                <span class="badge">{ &draft.datum_type }</span>
                <div class="datum-editor-row-actions">
                    <button type="button" class="btn btn-secondary btn-sm" disabled={idx == 0} onclick={on_move_up}>{"↑"}</button>
                    <button type="button" class="btn btn-secondary btn-sm" disabled={idx + 1 >= total} onclick={on_move_down}>{"↓"}</button>
                    <button type="button" class="btn btn-danger btn-sm" data-testid={format!("datum-remove-{idx}")} onclick={on_remove}>{"×"}</button>
                </div>
            </div>

            <div class="form-row">
                if !is_blank {
                    <div class="form-group">
                        <label>{"Label"}</label>
                        <input
                            type="text"
                            required=true
                            data-testid={format!("datum-label-{idx}")}
                            value={draft.label.clone()}
                            oninput={{
                                let all = all_drafts.to_vec();
                                let on_change = on_change.clone();
                                Callback::from(move |e: InputEvent| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    let mut next = all.clone();
                                    if let Some(d) = next.get_mut(idx) {
                                        d.label = input.value();
                                    }
                                    on_change.emit(next);
                                })
                            }}
                        />
                    </div>
                }

                <div class="form-group">
                    <label>{"Visibility"}</label>
                    <select
                        value={draft.visibility.clone()}
                        onchange={{
                            let all = all_drafts.to_vec();
                            let on_change = on_change.clone();
                            Callback::from(move |e: Event| {
                                let sel: HtmlSelectElement = e.target_unchecked_into();
                                let mut next = all.clone();
                                if let Some(d) = next.get_mut(idx) {
                                    d.visibility = sel.value();
                                }
                                on_change.emit(next);
                            })
                        }}
                    >
                        <option value="public" selected={draft.visibility == "public"}>{"Public"}</option>
                        <option value="internal" selected={draft.visibility == "internal"}>{"Internal"}</option>
                        <option value="private" selected={draft.visibility == "private"}>{"Private"}</option>
                    </select>
                </div>
            </div>

            { render_value_input(idx, draft, all_drafts, on_change, choice_lists) }
        </div>
    }
}

fn render_value_input(
    idx: usize,
    draft: &DraftDatum,
    all_drafts: &[DraftDatum],
    on_change: &Callback<Vec<DraftDatum>>,
    choice_lists: &[ChoiceListDto],
) -> Html {
    match draft.datum_type.as_str() {
        "blank-line" | "section" => Html::default(),
        "textarea" | "markdown" => html! {
            <div class="form-group">
                <label>{"Value"}</label>
                <textarea
                    rows="3"
                    data-testid={format!("datum-value-{idx}")}
                    value={draft.value.clone()}
                    oninput={{
                        let all = all_drafts.to_vec();
                        let on_change = on_change.clone();
                        Callback::from(move |e: InputEvent| {
                            let ta: HtmlTextAreaElement = e.target_unchecked_into();
                            let mut next = all.clone();
                            if let Some(d) = next.get_mut(idx) {
                                d.value = ta.value();
                            }
                            on_change.emit(next);
                        })
                    }}
                />
            </div>
        },
        "rating" => html! {
            <div class="form-group">
                <label>{"Rating (1-10)"}</label>
                <select
                    data-testid={format!("datum-value-{idx}")}
                    value={draft.value.clone()}
                    onchange={{
                        let all = all_drafts.to_vec();
                        let on_change = on_change.clone();
                        Callback::from(move |e: Event| {
                            let sel: HtmlSelectElement = e.target_unchecked_into();
                            let mut next = all.clone();
                            if let Some(d) = next.get_mut(idx) {
                                d.value = sel.value();
                            }
                            on_change.emit(next);
                        })
                    }}
                >
                    <option value="" selected={draft.value.is_empty()}>{"None"}</option>
                    { for (1..=10).map(|n| {
                        let s = n.to_string();
                        html! { <option value={s.clone()} selected={draft.value == s}>{ s }</option> }
                    }) }
                </select>
            </div>
        },
        "checkbox" => {
            let checked = draft.value == "1";
            html! {
                <div class="form-group">
                    <label>
                        <input
                            type="checkbox"
                            data-testid={format!("datum-value-{idx}")}
                            checked={checked}
                            onchange={{
                                let all = all_drafts.to_vec();
                                let on_change = on_change.clone();
                                Callback::from(move |e: Event| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    let mut next = all.clone();
                                    if let Some(d) = next.get_mut(idx) {
                                        d.value = if input.checked() { "1".to_string() } else { "0".to_string() };
                                    }
                                    on_change.emit(next);
                                })
                            }}
                        />
                        {"Checked"}
                    </label>
                </div>
            }
        }
        "price" => html! {
            <div class="form-row">
                <div class="form-group">
                    <label>{"Price"}</label>
                    <input
                        type="text"
                        placeholder="19.99"
                        data-testid={format!("datum-value-{idx}")}
                        value={draft.value.clone()}
                        oninput={{
                            let all = all_drafts.to_vec();
                            let on_change = on_change.clone();
                            Callback::from(move |e: InputEvent| {
                                let input: HtmlInputElement = e.target_unchecked_into();
                                let mut next = all.clone();
                                if let Some(d) = next.get_mut(idx) {
                                    d.value = input.value();
                                }
                                on_change.emit(next);
                            })
                        }}
                    />
                </div>
                <div class="form-group">
                    <label>{"Currency (ISO 4217)"}</label>
                    <input
                        type="text"
                        maxlength="3"
                        placeholder="EUR"
                        data-testid={format!("datum-currency-{idx}")}
                        value={draft.currency.clone()}
                        oninput={{
                            let all = all_drafts.to_vec();
                            let on_change = on_change.clone();
                            Callback::from(move |e: InputEvent| {
                                let input: HtmlInputElement = e.target_unchecked_into();
                                let mut next = all.clone();
                                if let Some(d) = next.get_mut(idx) {
                                    d.currency = input.value().to_uppercase();
                                }
                                on_change.emit(next);
                            })
                        }}
                    />
                </div>
            </div>
        },
        "choice-list" => {
            let selected_cl = choice_lists.iter().find(|cl| cl.id == draft.choice_list_id);
            let selected_values: Vec<String> =
                serde_json::from_str(&draft.value).unwrap_or_default();
            html! {
                <>
                    <div class="form-group">
                        <label>{"Choice List"}</label>
                        <select
                            data-testid={format!("datum-choice-list-{idx}")}
                            value={draft.choice_list_id.clone()}
                            onchange={{
                                let all = all_drafts.to_vec();
                                let on_change = on_change.clone();
                                Callback::from(move |e: Event| {
                                    let sel: HtmlSelectElement = e.target_unchecked_into();
                                    let mut next = all.clone();
                                    if let Some(d) = next.get_mut(idx) {
                                        d.choice_list_id = sel.value();
                                        d.value.clear();
                                    }
                                    on_change.emit(next);
                                })
                            }}
                        >
                            <option value="" selected={draft.choice_list_id.is_empty()}>{"Select a choice list..."}</option>
                            { for choice_lists.iter().map(|cl| {
                                let cid = cl.id.clone();
                                html! {
                                    <option value={cid.clone()} selected={draft.choice_list_id == cid}>
                                        { &cl.name }
                                    </option>
                                }
                            }) }
                        </select>
                    </div>
                    if let Some(cl) = selected_cl {
                        <div class="form-group datum-chips">
                            { for cl.choices.iter().map(|choice| {
                                let is_sel = selected_values.contains(choice);
                                let choice_val = choice.clone();
                                let all = all_drafts.to_vec();
                                let on_change = on_change.clone();
                                let current_sel = selected_values.clone();
                                html! {
                                    <label style="display: inline-flex; align-items: center; margin-right: 0.75rem;">
                                        <input
                                            type="checkbox"
                                            checked={is_sel}
                                            onchange={Callback::from(move |e: Event| {
                                                let input: HtmlInputElement = e.target_unchecked_into();
                                                let mut vals = current_sel.clone();
                                                if input.checked() {
                                                    if !vals.contains(&choice_val) {
                                                        vals.push(choice_val.clone());
                                                    }
                                                } else {
                                                    vals.retain(|v| v != &choice_val);
                                                }
                                                let mut next = all.clone();
                                                if let Some(d) = next.get_mut(idx) {
                                                    d.value = serde_json::to_string(&vals).unwrap_or_default();
                                                }
                                                on_change.emit(next);
                                            })}
                                        />
                                        { choice }
                                    </label>
                                }
                            }) }
                        </div>
                    }
                </>
            }
        }
        "image" | "sign" | "file" | "video" => {
            let accept = match draft.datum_type.as_str() {
                "image" | "sign" => "image/*",
                "video" => "video/mp4,video/webm",
                _ => "*/*",
            };
            html! {
                <div class="form-group">
                    <label>{"Upload File"}</label>
                    <input
                        type="file"
                        accept={accept}
                        data-testid={format!("datum-file-{idx}")}
                        onchange={{
                            let all = all_drafts.to_vec();
                            let on_change = on_change.clone();
                            Callback::from(move |e: Event| {
                                let input: HtmlInputElement = e.target_unchecked_into();
                                let file = input.files().and_then(|fl| fl.get(0));
                                let mut next = all.clone();
                                if let Some(d) = next.get_mut(idx) {
                                    d.pending_file = file;
                                }
                                on_change.emit(next);
                            })
                        }}
                    />
                    if let Some(ref media) = draft.existing_media {
                        <small class="text-muted">{ format!("Current: {media}") }</small>
                    }
                </div>
            }
        }
        other => {
            let input_type = match other {
                "date" => "date",
                "link" => "url",
                "number" => "text",
                _ => "text",
            };
            let placeholder = match other {
                "country" => "2-letter ISO code (e.g. US, FR)",
                "list" => "Comma-separated values",
                "link" => "https://example.com",
                _ => "",
            };
            html! {
                <div class="form-group">
                    <label>{"Value"}</label>
                    <input
                        type={input_type}
                        placeholder={placeholder}
                        data-testid={format!("datum-value-{idx}")}
                        value={draft.value.clone()}
                        oninput={{
                            let all = all_drafts.to_vec();
                            let on_change = on_change.clone();
                            Callback::from(move |e: InputEvent| {
                                let input: HtmlInputElement = e.target_unchecked_into();
                                let mut next = all.clone();
                                if let Some(d) = next.get_mut(idx) {
                                    d.value = input.value();
                                }
                                on_change.emit(next);
                            })
                        }}
                    />
                </div>
            }
        }
    }
}

/// Synchronizes a list of `DraftDatum` against the backend for either an item (`is_item = true`)
/// or a collection (`is_item = false`).
pub async fn sync_entity_data(
    entity_id: &str,
    is_item: bool,
    original_ids: &[String],
    drafts: &[DraftDatum],
) -> Result<(), String> {
    let retained_ids: HashSet<&str> = drafts.iter().filter_map(|d| d.id.as_deref()).collect();

    for old_id in original_ids {
        if !retained_ids.contains(old_id.as_str()) {
            api::delete_datum(old_id).await?;
        }
    }

    for (pos, draft) in drafts.iter().enumerate() {
        let position = Some(pos as i32);
        let label = if draft.label.trim().is_empty() {
            None
        } else {
            Some(draft.label.trim().to_string())
        };
        let value = draft.serialized_value();
        let currency = if draft.currency.trim().is_empty() {
            None
        } else {
            Some(draft.currency.trim().to_string())
        };
        let choice_list = if draft.choice_list_id.trim().is_empty() {
            None
        } else {
            Some(choice_list_iri(draft.choice_list_id.trim()))
        };

        let saved = if let Some(ref existing_id) = draft.id {
            let req = DatumUpdateRequest {
                datum_type: Some(draft.datum_type.clone()),
                label: Some(label),
                value: Some(value),
                position: Some(position),
                currency: Some(currency),
                choice_list: Some(choice_list),
                visibility: Some(draft.visibility.clone()),
                ..Default::default()
            };
            api::update_datum(existing_id, &req).await?
        } else {
            let req = DatumCreateRequest {
                item: is_item.then(|| item_iri(entity_id)),
                collection: (!is_item).then(|| collection_iri(entity_id)),
                datum_type: draft.datum_type.clone(),
                label,
                value,
                position,
                currency,
                choice_list,
                visibility: Some(draft.visibility.clone()),
            };
            api::create_datum(&req).await?
        };

        if let Some(ref file) = draft.pending_file {
            match draft.datum_type.as_str() {
                "image" | "sign" => {
                    api::upload_datum_image(&saved.id, file).await?;
                }
                "file" => {
                    api::upload_datum_file(&saved.id, file).await?;
                }
                "video" => {
                    api::upload_datum_video(&saved.id, file).await?;
                }
                _ => {}
            }
        }
    }

    Ok(())
}
