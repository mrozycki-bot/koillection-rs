use std::future::Future;
use std::pin::Pin;

use gloo_timers::callback::Timeout;
use koillection_shared::{
    collection_iri, entries_to_value, item_iri, list_entries, ChoiceListDto, DatumDto, DatumType,
    Feature, ScrapeResultDto, TemplateDto,
};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{
    Element, File, HtmlElement, HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement,
};
use yew::prelude::*;

use crate::api;
use crate::components::country_select::CountrySelect;
use crate::components::features::IfFeature;
use crate::components::field::Checkbox;
use crate::components::form::{use_field_errors, FieldErrors};
use crate::components::form_state::{
    list_or_warning, unlisted_option, use_edited, use_load, view_warnings, Edited, UNLISTED_ENTRY,
};
use crate::components::icon::Icon;
use crate::components::menu::Menu;
use crate::components::page_head::SectionHead;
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
    pub title: AttrValue,
    pub drafts: Edited<DraftList>,
    #[prop_or_default]
    pub collection_id_for_suggestions: Option<String>,
}

type LoadingFields = Pin<Box<dyn Future<Output = Result<Vec<NewField>, String>>>>;

#[function_component(DatumEditor)]
pub fn datum_editor(props: &DatumEditorProps) -> Html {
    let lists = use_load(load_editor_lists);
    let errors = use_edited(Vec::<String>::new);
    let field_errors = use_field_errors();
    let total = props.drafts.rows().len();

    // The next row that appears was added by the user, who wants to fill it in
    let fill_next = use_mut_ref(|| false);
    {
        let fill_next = fill_next.clone();
        let last = props.drafts.rows().last().map(|row| row.key);
        use_effect_with(last, move |last| {
            if let Some(key) = last.filter(|_| fill_next.take()) {
                let label = gloo_utils::document().get_element_by_id(&label_id(key));
                if let Some(label) = label.and_then(|label| label.dyn_into::<HtmlElement>().ok()) {
                    let _ = label.focus();
                }
            }
        });
    }

    let on_add_field = |new_type: DatumType| {
        let drafts = props.drafts.clone();
        let fill_next = fill_next.clone();
        Callback::from(move |_: MouseEvent| {
            fill_next.replace(true);
            drafts.edit(move |list| {
                list.add(new_type.as_str());
            });
        })
    };

    // Adds loaded fields to those that the form has when the answer arrives
    let load_fields = {
        let drafts = props.drafts.clone();
        let errors = errors.clone();
        move |fields: LoadingFields| {
            errors.edit(Vec::clear);
            let (drafts, errors) = (drafts.clone(), errors.clone());
            spawn_local(async move {
                match fields.await {
                    Ok(fields) => drafts.edit(move |list| list.add_missing(fields)),
                    Err(err) => errors.edit(move |errors| {
                        errors.push(format!("The fields could not be loaded: {err}"));
                    }),
                }
            });
        }
    };

    let on_template = |id: &str| {
        let id = id.to_string();
        let load_fields = load_fields.clone();
        Callback::from(move |_: MouseEvent| {
            let id = id.clone();
            load_fields(Box::pin(async move {
                let fields = api::fetch_template_fields(&id).await?;
                Ok(fields.into_iter().map(NewField::from).collect())
            }));
        })
    };

    let on_suggestions = |common: bool| {
        let collection_id = props.collection_id_for_suggestions.clone();
        let load_fields = load_fields.clone();
        Callback::from(move |_: MouseEvent| {
            let id = collection_id.clone().unwrap_or_default();
            load_fields(Box::pin(async move {
                let fields = if common {
                    api::fetch_collection_common_fields(&id).await?
                } else {
                    api::fetch_collection_fields(&id).await?
                };
                Ok(fields.into_iter().map(NewField::from).collect())
            }));
        })
    };

    let templates = lists.ready().map_or(&[][..], |l| &l.templates);
    let choice_lists = lists.ready().map_or(&[][..], |l| &l.choice_lists);
    let has_collection = props
        .collection_id_for_suggestions
        .as_deref()
        .is_some_and(|id| !id.is_empty());

    html! {
        <section data-testid="datum-editor">
            <SectionHead title={props.title.clone()} />
            if let Some(lists) = lists.ready() {
                { view_warnings(&lists.warnings) }
            }

            // Rows keep their elements when they move only in a list without other elements
            <div>
            { for props.drafts.rows().iter().enumerate().map(|(idx, draft)| {
                render_draft_row(idx, total, draft, &props.drafts, choice_lists, &field_errors)
            }) }
            </div>

            { for errors.iter().map(|err| html! {
                <Message kind={MessageKind::Error} test_id="datum-editor-error">{ err }</Message>
            }) }
            <div class="act add-fields">
                <Menu
                    label={html! { <>{ Icon::Plus }{"Add field"}</> }}
                    from_left=true
                    test_id="datum-add-btn"
                >
                    { for DatumType::ALL.iter().map(|t| html! {
                        <button
                            type="button"
                            onclick={on_add_field(*t)}
                            data-testid={format!("datum-add-{}", t.as_str())}
                        >
                            { t.display_label() }
                        </button>
                    }) }
                </Menu>
                <IfFeature feature={Feature::Templates}>
                    if !templates.is_empty() {
                        <Menu
                            label={html! { {"From template"} }}
                            from_left=true
                            test_id="datum-load-template-btn"
                        >
                            { for templates.iter().map(|t| html! {
                                <button type="button" onclick={on_template(&t.id)}>{ &t.name }</button>
                            }) }
                        </Menu>
                    }
                </IfFeature>
                if has_collection {
                    <Menu label={html! { {"More"} }} from_left=true test_id="datum-more-btn">
                        <button
                            type="button"
                            data-testid="datum-load-common-btn"
                            onclick={on_suggestions(true)}
                        >
                            {"Fields shared by all items here"}
                        </button>
                        <button
                            type="button"
                            data-testid="datum-load-collection-fields-btn"
                            onclick={on_suggestions(false)}
                        >
                            {"Fields of the collection"}
                        </button>
                    </Menu>
                }
            </div>
        </section>
    }
}

fn label_id(key: u32) -> String {
    format!("datum-{key}-label")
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

/// Moving a row takes the focus from the button, so that it could be pressed only once.
fn keep_focus(e: &MouseEvent) {
    let button = e.target_dyn_into::<Element>();
    let button = button.and_then(|target| target.closest("button").ok().flatten());
    if let Some(button) = button.and_then(|button| button.dyn_into::<HtmlElement>().ok()) {
        Timeout::new(0, move || {
            let _ = button.focus();
        })
        .forget();
    }
}

fn render_draft_row(
    idx: usize,
    total: usize,
    draft: &DraftDatum,
    drafts: &Edited<DraftList>,
    choice_lists: &[ChoiceListDto],
    errors: &FieldErrors,
) -> Html {
    let key = draft.key;
    let on_move = |edit: fn(&mut DraftList, u32)| {
        let drafts = drafts.clone();
        Callback::from(move |e: MouseEvent| {
            drafts.edit(move |list| edit(list, key));
            keep_focus(&e);
        })
    };
    let on_remove = {
        let drafts = drafts.clone();
        Callback::from(move |_: MouseEvent| drafts.edit(move |list| list.remove(key)))
    };
    let type_name = DatumType::ALL
        .iter()
        .find(|t| t.as_str() == draft.datum_type)
        .map_or(draft.datum_type.as_str(), |t| t.display_label());
    let is_blank = draft.datum_type == "blank-line";
    let is_layout = is_blank || draft.datum_type == "section";
    // For the labels of the controls, which have no visible ones
    let name = match draft.label.trim() {
        "" => type_name,
        label => label,
    };
    let id = label_id(key);

    html! {
        <div
            class={classes!("fr", is_layout.then_some("sec"))}
            {key}
            role="group"
            aria-label={format!("Field {}", idx + 1)}
            data-testid={format!("datum-row-{idx}")}
        >
            <div class="mv">
                <button
                    type="button"
                    aria-label={format!("Move {name} up")}
                    disabled={idx == 0}
                    onclick={on_move(DraftList::move_up)}
                    data-testid={format!("datum-up-{idx}")}
                >
                    { Html::from(Icon::Up) }
                </button>
                <button
                    type="button"
                    aria-label={format!("Move {name} down")}
                    disabled={idx + 1 >= total}
                    onclick={on_move(DraftList::move_down)}
                    data-testid={format!("datum-down-{idx}")}
                >
                    { Html::from(Icon::Down) }
                </button>
            </div>
            <div class="lb">
                if !is_blank {
                    <input
                        id={id.clone()}
                        type="text"
                        required=true
                        aria-label="Label"
                        aria-invalid={errors.invalid(&id)}
                        aria-describedby={format!("{id}-error {id}-type")}
                        data-testid={format!("datum-label-{idx}")}
                        value={draft.label.clone()}
                        oninput={on_change(drafts, key, input_text, |row, label| row.label = label)}
                    />
                }
                { errors.view(&id) }
                <span class="ty" id={format!("{id}-type")}>{ type_name }</span>
            </div>
            <div class="vl">{ render_value_input(idx, draft, name, drafts, choice_lists, errors) }</div>
            <select
                class="vs"
                aria-label={format!("Who can see {name}")}
                data-testid={format!("datum-visibility-{idx}")}
                value={draft.visibility.clone()}
                onchange={on_change(drafts, key, selected_value, |row, visibility| row.visibility = visibility)}
            >
                <option value="public" selected={draft.visibility == "public"}>{"Public"}</option>
                <option value="internal" selected={draft.visibility == "internal"}>{"Internal"}</option>
                <option value="private" selected={draft.visibility == "private"}>{"Private"}</option>
            </select>
            <button
                type="button"
                class="btn ic"
                aria-label={format!("Remove {name}")}
                data-testid={format!("datum-remove-{idx}")}
                onclick={on_remove}
            >
                { Html::from(Icon::Delete) }
            </button>
        </div>
    }
}

/// The control for the value. `name` is its label.
fn render_value_input(
    idx: usize,
    draft: &DraftDatum,
    name: &str,
    drafts: &Edited<DraftList>,
    choice_lists: &[ChoiceListDto],
    errors: &FieldErrors,
) -> Html {
    let key = draft.key;
    let name = name.to_string();
    let test_id = format!("datum-value-{idx}");
    match draft.datum_type.as_str() {
        "blank-line" => html! { <small class="mute">{"Leaves some space."}</small> },
        "section" => html! {
            <small class="mute">{"The fields below belong to this section."}</small>
        },
        "textarea" | "markdown" => html! {
            <textarea
                rows="3"
                aria-label={name}
                data-testid={test_id}
                value={draft.value.clone()}
                oninput={on_change(drafts, key, textarea_text, set_value)}
            />
        },
        // Nothing and 0 are the same place on the scale
        "rating" => html! {
            <div class="rate">
                <input
                    type="range"
                    min="0"
                    max="10"
                    aria-label={name}
                    aria-valuetext={rating_text(&draft.value)}
                    data-testid={test_id}
                    value={if draft.value.is_empty() { "0".to_string() } else { draft.value.clone() }}
                    oninput={on_change(drafts, key, input_text, |row, value| {
                        row.value = if value == "0" { String::new() } else { value };
                    })}
                />
                <span aria-hidden="true">{ rating_text(&draft.value) }</span>
            </div>
        },
        "checkbox" => {
            let read = |e: Event| {
                let checked = e.target_unchecked_into::<HtmlInputElement>().checked();
                if checked { "1" } else { "0" }.to_string()
            };
            html! {
                <label class="ck">
                    <input
                        type="checkbox"
                        aria-label={name}
                        data-testid={test_id}
                        checked={draft.value == "1"}
                        onchange={on_change(drafts, key, read, set_value)}
                    />
                    <span>{"Yes"}</span>
                </label>
            }
        }
        "price" => html! {
            <div class="money">
                <input
                    type="text"
                    inputmode="decimal"
                    placeholder="19.99"
                    aria-label={name.clone()}
                    data-testid={test_id}
                    value={draft.value.clone()}
                    oninput={on_change(drafts, key, input_text, set_value)}
                />
                <input
                    type="text"
                    maxlength="3"
                    placeholder="EUR"
                    aria-label={format!("Currency of {name}, three letters")}
                    data-testid={format!("datum-currency-{idx}")}
                    value={draft.currency.clone()}
                    oninput={on_change(drafts, key, input_text, |row, text| row.currency = text.to_uppercase())}
                />
            </div>
        },
        "country" => html! {
            <CountrySelect
                value={draft.value.clone()}
                label={name}
                {test_id}
                onchange={on_change(drafts, key, selected_value, set_value)}
            />
        },
        "list" => render_list_input(idx, draft, drafts),
        "choice-list" => render_choices(idx, draft, drafts, choice_lists),
        "image" | "sign" | "file" | "video" => render_file_input(idx, draft, &name, drafts),
        other => {
            let (input_type, mode, placeholder) = match other {
                "date" => ("date", None, None),
                "link" => ("url", None, Some("https://example.com")),
                // Not `number`, which hides stored values that are not numbers
                "number" => ("text", Some("decimal"), None),
                _ => ("text", None, None),
            };
            let id = format!("datum-{key}-value");
            html! {
                <>
                    <input
                        id={id.clone()}
                        type={input_type}
                        inputmode={mode}
                        {placeholder}
                        aria-label={name}
                        aria-invalid={errors.invalid(&id)}
                        aria-describedby={errors.get(&id).map(|_| format!("{id}-error"))}
                        data-testid={test_id}
                        value={draft.value.clone()}
                        oninput={on_change(drafts, key, input_text, set_value)}
                    />
                    { errors.view(&id) }
                </>
            }
        }
    }
}

fn rating_text(value: &str) -> String {
    match value {
        "" => "No rating".to_string(),
        value => format!("{value} of 10"),
    }
}

fn render_file_input(
    idx: usize,
    draft: &DraftDatum,
    name: &str,
    drafts: &Edited<DraftList>,
) -> Html {
    let key = draft.key;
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
    let on_discard = {
        let drafts = drafts.clone();
        Callback::from(move |()| {
            drafts.edit(move |list| {
                if let Some(row) = list.row_mut(key) {
                    row.upload.set_scraped(None);
                }
            });
        })
    };
    let id = format!("datum-{key}-file");
    let saved = draft.saved.as_ref();
    let stored_name = saved.and_then(|saved| saved.original_filename.as_deref());
    let stored_image = saved.and_then(|saved| {
        let small = saved.image_small_thumbnail.as_ref();
        small.or(saved.image.as_ref())
    });
    let chosen = draft
        .upload
        .file()
        .filter(|_| draft.upload.preview().is_none());
    let button = if draft.existing_media().is_some() {
        "Replace file"
    } else {
        "Choose file"
    };
    html! {
        <>
            <div class="file">
                if let Some(image) = stored_image.filter(|_| draft.upload.file().is_none()) {
                    <img class="cv" src={format!("/{image}")} alt="" />
                }
                <input
                    id={id.clone()}
                    class="sr"
                    type="file"
                    {accept}
                    aria-label={format!("{button} for {name}")}
                    data-testid={format!("datum-file-{idx}")}
                    onchange={on_file}
                />
                <label class="btn sm" for={id}>{ Icon::Upload }{ button }</label>
                if let Some(file) = chosen {
                    <small>{ format!("{} is uploaded when you save.", file.name()) }</small>
                } else if let Some(stored) = stored_name {
                    <small>{ stored }</small>
                }
            </div>
            { view_scraped_image(&draft.upload, &format!("datum-scraped-image-{idx}"), on_discard) }
        </>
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
        <div>
            <pre class="code-block" data-testid={format!("datum-readonly-{idx}")}>{ value }</pre>
            <small class="mute">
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
    let view_button = |icon: Icon, label: String, test_id: &str, n: usize, disabled, onclick| {
        html! {
            <button
                type="button"
                class="btn ic sm"
                aria-label={label}
                data-testid={format!("datum-list-{test_id}-{idx}-{n}")}
                {disabled}
                {onclick}
            >
                { Html::from(icon) }
            </button>
        }
    };
    let count = entries.len();

    html! {
        <div class="list-input" data-testid={format!("datum-list-{idx}")}>
            { for entries.iter().enumerate().map(|(n, entry)| html! {
                <div>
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
                    { view_button(
                        Icon::Up,
                        format!("Move entry {} up", n + 1),
                        "up",
                        n,
                        n == 0,
                        on_click(|entries, n| {
                            if n > 0 && n < entries.len() {
                                entries.swap(n - 1, n);
                            }
                        }, n),
                    ) }
                    { view_button(
                        Icon::Down,
                        format!("Move entry {} down", n + 1),
                        "down",
                        n,
                        n + 1 >= count,
                        on_click(|entries, n| {
                            if n + 1 < entries.len() {
                                entries.swap(n, n + 1);
                            }
                        }, n),
                    ) }
                    { view_button(
                        Icon::Close,
                        format!("Remove entry {}", n + 1),
                        "remove",
                        n,
                        false,
                        on_click(|entries, n| {
                            if n < entries.len() {
                                entries.remove(n);
                            }
                        }, n),
                    ) }
                </div>
            }) }
            <button
                type="button"
                class="btn sm txt"
                data-testid={format!("datum-list-add-{idx}")}
                onclick={on_click(|entries, _| entries.push(String::new()), count)}
            >
                {"Add entry"}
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
            <select
                aria-label="Choice list"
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
                { for choice_lists.iter().map(|cl| html! {
                    <option value={cl.id.clone()} selected={draft.choice_list_id == cl.id}>
                        { &cl.name }
                    </option>
                }) }
            </select>
            if let Some(options) = choice_options(choices, saved, &draft.value) {
                <div class="act">
                    { for options.into_iter().map(|option| {
                        let choice = option.label.clone();
                        html! {
                            <Checkbox
                                key={option.label.clone()}
                                label={option.label.clone()}
                                checked={option.selected}
                                help={(!option.in_list).then_some("Not in the list")}
                                onchange={on_change(
                                    drafts,
                                    key,
                                    |checked: bool| if checked { "1" } else { "" }.to_string(),
                                    move |row, checked| {
                                        row.value =
                                            toggle_choice(&row.value, &choice, !checked.is_empty());
                                    },
                                )}
                            />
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
