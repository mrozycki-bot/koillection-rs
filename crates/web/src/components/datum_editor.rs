use koillection_shared::{
    collection_iri, entries_to_value, item_iri, list_entries, ChoiceListDto, DatumDto, DatumType,
    Feature, ScrapeResultDto, TemplateDto,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;

use crate::api;
use crate::components::country_select::CountrySelect;
use crate::components::features::IfFeature;
use crate::components::form_state::{
    list_or_warning, unlisted_option, use_edited, use_load, view_warnings, Edited, UNLISTED_ENTRY,
};
use crate::components::scraped_image::{
    apply_scraped_image, scraped_image, view_scraped_image, ScrapedImage, UploadChoice,
};
use crate::components::states::{Message, MessageKind};
use crate::logic::changes::{linked_id, non_blank};
use crate::logic::datum_draft::{self, NewField};
use crate::logic::datum_value::{choice_options, toggle_choice};

pub type DraftDatum = datum_draft::DraftDatum<File>;
pub type DraftList = datum_draft::DraftList<File>;

/// Applies scraped values to the form of an item or a collection.
pub fn apply_scraped(
    result: ScrapeResultDto,
    name: &UseStateHandle<String>,
    drafts: &Edited<DraftList>,
    image: &Edited<UploadChoice>,
    scraped_from_url: &UseStateHandle<Option<String>>,
) {
    if result.scraped_url.is_some() {
        scraped_from_url.set(result.scraped_url);
    }
    if let Some(scraped_name) = result.name.as_deref().and_then(non_blank) {
        name.set(scraped_name);
    }
    apply_scraped_image(result.image_data_url.as_deref(), image);
    let data = result.data;
    let images: Vec<(String, ScrapedImage)> = data
        .iter()
        .filter_map(|datum| {
            let image = scraped_image(datum.image_data_url.as_deref()?)?;
            Some((datum.label.clone(), image))
        })
        .collect();
    drafts.edit(move |list| {
        list.apply_scraped(data);
        for (label, image) in images {
            list.set_scraped_image(&label, image);
        }
    });
}

/// Lists to choose from in the editor.
struct EditorLists {
    templates: Vec<TemplateDto>,
    choice_lists: Vec<ChoiceListDto>,
    warnings: Vec<String>,
}

async fn load_editor_lists() -> Result<EditorLists, String> {
    let mut warnings = Vec::new();
    Ok(EditorLists {
        templates: list_or_warning(api::fetch_templates().await, "templates", &mut warnings),
        choice_lists: list_or_warning(
            api::fetch_choice_lists().await,
            "choice lists",
            &mut warnings,
        ),
        warnings,
    })
}

#[derive(Properties, PartialEq)]
pub struct DatumEditorProps {
    pub drafts: Edited<DraftList>,
    #[prop_or_default]
    pub collection_id_for_suggestions: Option<String>,
}

#[function_component(DatumEditor)]
pub fn datum_editor(props: &DatumEditorProps) -> Html {
    let lists = use_load(load_editor_lists);
    let selected_template = use_state(String::new);
    let new_type = use_state(|| "text".to_string());
    let errors = use_edited(Vec::<String>::new);

    let on_add_field = {
        let drafts = props.drafts.clone();
        let new_type = new_type.clone();
        Callback::from(move |_: MouseEvent| {
            let new_type = (*new_type).clone();
            drafts.edit(move |list| {
                list.add(&new_type);
            });
        })
    };

    // Adds loaded fields to those that the form has when the answer arrives
    let add_missing = {
        let drafts = props.drafts.clone();
        let errors = errors.clone();
        move |result: Result<Vec<NewField>, String>| match result {
            Ok(fields) => drafts.edit(move |list| list.add_missing(fields)),
            Err(err) => errors.edit(move |errors| {
                errors.push(format!("The fields could not be loaded: {err}"));
            }),
        }
    };

    let on_load_template = {
        let selected_template = selected_template.clone();
        let errors = errors.clone();
        let add_missing = add_missing.clone();
        Callback::from(move |_: MouseEvent| {
            let id = (*selected_template).clone();
            if id.is_empty() {
                return;
            }
            errors.edit(Vec::clear);
            let add_missing = add_missing.clone();
            spawn_local(async move {
                let fields = api::fetch_template_fields(&id).await;
                add_missing(fields.map(|f| f.into_iter().map(NewField::from).collect()));
            });
        })
    };

    let load_suggestions = |common: bool| {
        let collection_id = props
            .collection_id_for_suggestions
            .clone()
            .unwrap_or_default();
        let errors = errors.clone();
        let add_missing = add_missing.clone();
        Callback::from(move |_: MouseEvent| {
            let id = collection_id.clone();
            errors.edit(Vec::clear);
            let add_missing = add_missing.clone();
            spawn_local(async move {
                let fields = if common {
                    api::fetch_collection_common_fields(&id).await
                } else {
                    api::fetch_collection_fields(&id).await
                };
                add_missing(fields.map(|f| f.into_iter().map(NewField::from).collect()));
            });
        })
    };
    let on_load_common = load_suggestions(true);
    let on_load_collection_fields = load_suggestions(false);

    let templates = lists.ready().map_or(&[][..], |l| &l.templates);
    let choice_lists = lists.ready().map_or(&[][..], |l| &l.choice_lists);
    let total = props.drafts.rows().len();

    html! {
        <div class="datum-editor" data-testid="datum-editor">
            <div class="section-header">
                <h3>{"Additional Data"}</h3>
            </div>
            if let Some(lists) = lists.ready() {
                { view_warnings(&lists.warnings) }
            }
            { for errors.iter().map(|err| html! {
                <Message kind={MessageKind::Error} test_id="datum-editor-error">{ err }</Message>
            }) }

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

                <IfFeature feature={Feature::Templates}>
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
                </IfFeature>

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

            { for props.drafts.rows().iter().enumerate().map(|(idx, draft)| {
                render_draft_row(idx, total, draft, &props.drafts, choice_lists)
            }) }
        </div>
    }
}

/// Applies `edit` to a row with the text that `read` gets from the changed element.
fn on_change<E: 'static>(
    drafts: &Edited<DraftList>,
    key: u32,
    read: impl Fn(E) -> String + 'static,
    edit: impl Fn(&mut DraftDatum, String) + Clone + 'static,
) -> Callback<E> {
    let drafts = drafts.clone();
    Callback::from(move |event: E| {
        let text = read(event);
        let edit = edit.clone();
        drafts.edit(move |list| {
            if let Some(row) = list.row_mut(key) {
                edit(row, text);
            }
        });
    })
}

fn input_text(e: InputEvent) -> String {
    e.target_unchecked_into::<HtmlInputElement>().value()
}

fn textarea_text(e: InputEvent) -> String {
    e.target_unchecked_into::<HtmlTextAreaElement>().value()
}

fn selected_value(e: Event) -> String {
    e.target_unchecked_into::<HtmlSelectElement>().value()
}

fn set_value(row: &mut DraftDatum, value: String) {
    row.value = value;
}

fn render_draft_row(
    idx: usize,
    total: usize,
    draft: &DraftDatum,
    drafts: &Edited<DraftList>,
    choice_lists: &[ChoiceListDto],
) -> Html {
    let key = draft.key;
    let on_click = |edit: fn(&mut DraftList, u32)| {
        let drafts = drafts.clone();
        Callback::from(move |_: MouseEvent| drafts.edit(move |list| edit(list, key)))
    };
    let is_blank = draft.datum_type == "blank-line";

    html! {
        <div class="datum-editor-row" {key} data-testid={format!("datum-row-{idx}")}>
            <div class="datum-editor-row-header">
                <span class="badge">{ &draft.datum_type }</span>
                <div class="datum-editor-row-actions">
                    <button type="button" class="btn btn-secondary btn-sm" disabled={idx == 0} onclick={on_click(DraftList::move_up)}>{"↑"}</button>
                    <button type="button" class="btn btn-secondary btn-sm" disabled={idx + 1 >= total} onclick={on_click(DraftList::move_down)}>{"↓"}</button>
                    <button type="button" class="btn btn-danger btn-sm" data-testid={format!("datum-remove-{idx}")} onclick={on_click(DraftList::remove)}>{"×"}</button>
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
                            oninput={on_change(drafts, key, input_text, |row, label| row.label = label)}
                        />
                    </div>
                }

                <div class="form-group">
                    <label>{"Visibility"}</label>
                    <select
                        value={draft.visibility.clone()}
                        onchange={on_change(drafts, key, selected_value, |row, visibility| row.visibility = visibility)}
                    >
                        <option value="public" selected={draft.visibility == "public"}>{"Public"}</option>
                        <option value="internal" selected={draft.visibility == "internal"}>{"Internal"}</option>
                        <option value="private" selected={draft.visibility == "private"}>{"Private"}</option>
                    </select>
                </div>
            </div>

            { render_value_input(idx, draft, drafts, choice_lists) }
        </div>
    }
}

fn render_value_input(
    idx: usize,
    draft: &DraftDatum,
    drafts: &Edited<DraftList>,
    choice_lists: &[ChoiceListDto],
) -> Html {
    let key = draft.key;
    match draft.datum_type.as_str() {
        "blank-line" | "section" => Html::default(),
        "textarea" | "markdown" => html! {
            <div class="form-group">
                <label>{"Value"}</label>
                <textarea
                    rows="3"
                    data-testid={format!("datum-value-{idx}")}
                    value={draft.value.clone()}
                    oninput={on_change(drafts, key, textarea_text, set_value)}
                />
            </div>
        },
        "rating" => html! {
            <div class="form-group">
                <label>{"Rating (1-10)"}</label>
                <select
                    data-testid={format!("datum-value-{idx}")}
                    value={draft.value.clone()}
                    onchange={on_change(drafts, key, selected_value, set_value)}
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
            let read = |e: Event| {
                let checked = e.target_unchecked_into::<HtmlInputElement>().checked();
                if checked { "1" } else { "0" }.to_string()
            };
            html! {
                <div class="form-group">
                    <label>
                        <input
                            type="checkbox"
                            data-testid={format!("datum-value-{idx}")}
                            checked={draft.value == "1"}
                            onchange={on_change(drafts, key, read, set_value)}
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
                        oninput={on_change(drafts, key, input_text, set_value)}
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
                        oninput={on_change(drafts, key, input_text, |row, text| row.currency = text.to_uppercase())}
                    />
                </div>
            </div>
        },
        "country" => html! {
            <div class="form-group">
                <label>{"Value"}</label>
                <CountrySelect
                    value={draft.value.clone()}
                    test_id={format!("datum-value-{idx}")}
                    onchange={on_change(drafts, key, selected_value, set_value)}
                />
            </div>
        },
        "list" => render_list_input(idx, draft, drafts),
        "choice-list" => render_choices(idx, draft, drafts, choice_lists),
        "image" | "sign" | "file" | "video" => {
            let accept = match draft.datum_type.as_str() {
                "image" | "sign" => "image/*",
                "video" => "video/mp4,video/webm",
                _ => "*/*",
            };
            let on_file = {
                let drafts = drafts.clone();
                Callback::from(move |e: Event| {
                    let input: HtmlInputElement = e.target_unchecked_into();
                    let file = input.files().and_then(|fl| fl.get(0));
                    drafts.edit(move |list| {
                        if let Some(row) = list.row_mut(key) {
                            row.upload.choose(file);
                        }
                    });
                })
            };
            html! {
                <div class="form-group">
                    <label>{"Upload File"}</label>
                    <input
                        type="file"
                        accept={accept}
                        data-testid={format!("datum-file-{idx}")}
                        onchange={on_file}
                    />
                    { view_scraped_image(
                        &draft.upload,
                        &format!("datum-scraped-image-{idx}"),
                        {
                            let drafts = drafts.clone();
                            Callback::from(move |()| drafts.edit(move |list| {
                                if let Some(row) = list.row_mut(key) {
                                    row.upload.set_scraped(None);
                                }
                            }))
                        },
                    ) }
                    if let Some(media) = draft.existing_media() {
                        <small class="text-muted">{ format!("Current: {media}") }</small>
                    }
                </div>
            }
        }
        other => {
            let input_type = match other {
                "date" => "date",
                "link" => "url",
                _ => "text",
            };
            let placeholder = match other {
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
                        oninput={on_change(drafts, key, input_text, set_value)}
                    />
                </div>
            }
        }
    }
}

/// Changes the entries of a list. A value that is not an editable list stays as it is.
fn edit_entries(row: &mut DraftDatum, edit: impl FnOnce(&mut Vec<String>)) {
    if let Some(mut entries) = list_entries(&row.value) {
        edit(&mut entries);
        row.value = entries_to_value(&entries);
    }
}

fn render_read_only(idx: usize, value: &str) -> Html {
    html! {
        <div class="form-group">
            <label>{"Value"}</label>
            <pre class="code-block" data-testid={format!("datum-readonly-{idx}")}>{ value }</pre>
            <small class="text-muted">
                {"This value is not a list of texts, so it cannot be edited here. Saving keeps it unchanged."}
            </small>
        </div>
    }
}

/// One input per entry, so that entries may contain any text.
fn render_list_input(idx: usize, draft: &DraftDatum, drafts: &Edited<DraftList>) -> Html {
    let Some(entries) = list_entries(&draft.value) else {
        return render_read_only(idx, &draft.value);
    };
    let key = draft.key;
    let on_click = |edit: fn(&mut Vec<String>, usize), n: usize| {
        on_change(
            drafts,
            key,
            |_: MouseEvent| String::new(),
            move |row, _| edit_entries(row, |entries| edit(entries, n)),
        )
    };
    let count = entries.len();

    html! {
        <div class="form-group" data-testid={format!("datum-list-{idx}")}>
            <label>{"Entries"}</label>
            { for entries.iter().enumerate().map(|(n, entry)| html! {
                <div class="choice-row">
                    <input
                        type="text"
                        aria-label={format!("Entry {}", n + 1)}
                        data-testid={format!("datum-value-{idx}-{n}")}
                        value={entry.clone()}
                        oninput={on_change(drafts, key, input_text, move |row, text| {
                            edit_entries(row, |entries| {
                                if let Some(entry) = entries.get_mut(n) {
                                    *entry = text;
                                }
                            });
                        })}
                    />
                    <button
                        type="button"
                        class="btn btn-secondary btn-sm"
                        aria-label={format!("Move entry {} up", n + 1)}
                        data-testid={format!("datum-list-up-{idx}-{n}")}
                        disabled={n == 0}
                        onclick={on_click(|entries, n| {
                            if n > 0 && n < entries.len() {
                                entries.swap(n - 1, n);
                            }
                        }, n)}
                    >{"↑"}</button>
                    <button
                        type="button"
                        class="btn btn-secondary btn-sm"
                        aria-label={format!("Move entry {} down", n + 1)}
                        data-testid={format!("datum-list-down-{idx}-{n}")}
                        disabled={n + 1 >= count}
                        onclick={on_click(|entries, n| {
                            if n + 1 < entries.len() {
                                entries.swap(n, n + 1);
                            }
                        }, n)}
                    >{"↓"}</button>
                    <button
                        type="button"
                        class="btn btn-danger btn-sm"
                        aria-label={format!("Remove entry {}", n + 1)}
                        data-testid={format!("datum-list-remove-{idx}-{n}")}
                        onclick={on_click(|entries, n| {
                            if n < entries.len() {
                                entries.remove(n);
                            }
                        }, n)}
                    >{"×"}</button>
                </div>
            }) }
            <button
                type="button"
                class="btn btn-secondary btn-sm"
                data-testid={format!("datum-list-add-{idx}")}
                onclick={on_click(|entries, _| entries.push(String::new()), count)}
            >
                {"+ Add Entry"}
            </button>
        </div>
    }
}

fn render_choices(
    idx: usize,
    draft: &DraftDatum,
    drafts: &Edited<DraftList>,
    choice_lists: &[ChoiceListDto],
) -> Html {
    let key = draft.key;
    let choices = choice_lists
        .iter()
        .find(|cl| cl.id == draft.choice_list_id)
        .map_or(&[][..], |cl| &cl.choices);
    // Values of the saved choice list mean nothing in another one
    let saved = draft
        .saved
        .as_ref()
        .filter(|saved| {
            let id = linked_id(saved.choice_list.as_deref());
            id == draft.choice_list_id
        })
        .and_then(|saved| saved.value.as_deref());

    html! {
        <>
            <div class="form-group">
                <label>{"Choice List"}</label>
                <select
                    data-testid={format!("datum-choice-list-{idx}")}
                    value={draft.choice_list_id.clone()}
                    onchange={on_change(drafts, key, selected_value, DraftDatum::select_choice_list)}
                >
                    <option value="" selected={draft.choice_list_id.is_empty()}>{"Select a choice list..."}</option>
                    { unlisted_option(
                        draft.choice_list_id.as_str(),
                        choice_lists.iter().map(|cl| cl.id.as_str()),
                        UNLISTED_ENTRY,
                    ) }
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
            if let Some(options) = choice_options(choices, saved, &draft.value) {
                <div class="form-group datum-chips">
                    { for options.into_iter().map(|option| {
                        let choice = option.label.clone();
                        let read = |e: Event| {
                            let checked = e.target_unchecked_into::<HtmlInputElement>().checked();
                            if checked { "1" } else { "" }.to_string()
                        };
                        html! {
                            <label style="display: inline-flex; align-items: center; margin-right: 0.75rem;">
                                <input
                                    type="checkbox"
                                    checked={option.selected}
                                    onchange={on_change(drafts, key, read, move |row, checked| {
                                        row.value = toggle_choice(&row.value, &choice, !checked.is_empty());
                                    })}
                                />
                                { option.label }
                                if !option.in_list {
                                    <small class="text-muted" style="margin-left: 0.3rem;">{"(not in the list)"}</small>
                                }
                            </label>
                        }
                    }) }
                </div>
            } else {
                { render_read_only(idx, &draft.value) }
            }
        </>
    }
}

/// The entry that custom fields belong to.
#[derive(Clone, Copy)]
pub enum DataOwner<'a> {
    Item(&'a str),
    Collection(&'a str),
}

/// Saves the changed custom fields. Every completed step is recorded in `drafts`, so that a retry
/// after an error continues instead of creating fields twice.
pub async fn save_drafts(owner: DataOwner<'_>, drafts: &Edited<DraftList>) -> Result<(), String> {
    let list = (**drafts).clone();
    for id in list.removed() {
        api::delete_datum(id).await?;
        let id = id.clone();
        drafts.edit(move |list| list.mark_deleted(&id));
    }
    for (row, position) in list.rows().iter().zip(list.positions()) {
        save_draft(owner, row, position, drafts)
            .await
            .map_err(|err| match row.label.trim() {
                "" => err,
                label => format!("Field \"{label}\": {err}"),
            })?;
    }
    Ok(())
}

async fn save_draft(
    owner: DataOwner<'_>,
    row: &DraftDatum,
    position: i32,
    drafts: &Edited<DraftList>,
) -> Result<(), String> {
    let key = row.key;
    let mark_saved = |saved: DatumDto| drafts.edit(move |list| list.mark_saved(key, saved));

    let id = if let Some(ref saved) = row.saved {
        if let Some(req) = row.update_request(saved, position) {
            mark_saved(api::update_datum(&saved.id, &req).await?);
        }
        saved.id.clone()
    } else {
        let (item, collection) = match owner {
            DataOwner::Item(id) => (Some(item_iri(id)), None),
            DataOwner::Collection(id) => (None, Some(collection_iri(id))),
        };
        let created = api::create_datum(&row.create_request(position, item, collection)).await?;
        let id = created.id.clone();
        mark_saved(created);
        id
    };

    let Some(file) = row.upload.file() else {
        return Ok(());
    };
    let saved = match row.datum_type.as_str() {
        "image" | "sign" => api::upload_datum_image(&id, file).await?,
        "file" => api::upload_datum_file(&id, file).await?,
        "video" => api::upload_datum_video(&id, file).await?,
        _ => return Ok(()),
    };
    mark_saved(saved);
    let uploaded = file.clone();
    drafts.edit(move |list| {
        if let Some(row) = list.row_mut(key) {
            row.upload.mark_uploaded(&uploaded);
        }
    });
    Ok(())
}
