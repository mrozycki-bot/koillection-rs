use koillection_shared::{
    extract_id_from_iri, CollectionDto, Feature, ItemAutocompleteItem, ItemDto, ScrapeResultDto,
    TagAutocompleteItem, TagCreateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement, KeyboardEvent};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::datum_editor::{
    apply_scraped, save_drafts, DataOwner, DatumEditor, DraftList,
};
use crate::components::features::{use_feature, IfFeature};
use crate::components::form_state::{
    image_error, list_or_warning, unlisted_option, use_edited, use_load, use_page_open,
    view_warnings, Edited, UNLISTED_ENTRY,
};
use crate::components::layout::AppLayout;
use crate::components::scrape_panel::ScrapePanel;
use crate::components::scraped_image::{view_scraped_image, UploadChoice};
use crate::logic::datum_draft::NewField;
use crate::logic::item_changes::{ItemInput, SavedItem};
use crate::logic::new_visibility::NewVisibility;
use crate::router::Route;

#[derive(Clone, PartialEq, Eq)]
struct SelectedTag {
    id: Option<String>,
    label: String,
}

#[derive(Clone, PartialEq, Eq)]
struct SelectedRelatedItem {
    id: String,
    name: String,
}

#[derive(Properties, PartialEq)]
pub struct ItemFormProps {
    #[prop_or_default]
    pub item_id: Option<String>,
    #[prop_or_default]
    pub default_collection_id: Option<String>,
}

/// Everything that the form shows when it opens.
#[derive(Clone, PartialEq, Default)]
struct ItemFormData {
    saved: Option<SavedItem>,
    name: String,
    collection_id: String,
    /// Of the item, or of the collection for a new item.
    visibility: String,
    tags: Vec<SelectedTag>,
    related: Vec<SelectedRelatedItem>,
    drafts: DraftList,
    collections: Vec<CollectionDto>,
    warnings: Vec<String>,
}

async fn load_item(id: &str) -> Result<ItemFormData, String> {
    let item = api::fetch_item(id).await?;
    let data = api::fetch_item_data(id).await?;
    let tags = api::fetch_item_tags(id).await?;
    let related = api::fetch_item_related_items(id).await?;
    Ok(ItemFormData {
        name: item.name.clone(),
        collection_id: extract_id_from_iri(&item.collection).to_string(),
        visibility: item.visibility.clone(),
        drafts: DraftList::from_dtos(&data),
        saved: Some(SavedItem {
            item,
            tag_ids: tags.iter().map(|t| t.id.clone()).collect(),
            related_ids: related.iter().map(|r| r.id.clone()).collect(),
        }),
        tags: tags
            .into_iter()
            .map(|t| SelectedTag {
                id: Some(t.id),
                label: t.label,
            })
            .collect(),
        related: related
            .into_iter()
            .map(|r| SelectedRelatedItem {
                id: r.id,
                name: r.name,
            })
            .collect(),
        ..Default::default()
    })
}

/// A new item with the visibility of its collection, the suggested name and the fields of the
/// default template.
async fn prepare_item(collection_id: &str) -> Result<ItemFormData, String> {
    // Without the collection, the item could become more visible than the user expects
    let collection = api::fetch_collection(collection_id).await?;
    let mut data = ItemFormData {
        collection_id: collection_id.to_string(),
        visibility: collection.visibility.clone(),
        ..Default::default()
    };
    if let Ok(guess) = api::fetch_guess_item_name(collection_id).await {
        data.name = guess.suggestion.unwrap_or_default();
    }
    match default_fields(&collection).await {
        Ok(fields) => data.drafts.add_missing(fields),
        Err(err) => data.warnings.push(format!(
            "The default fields of the collection could not be loaded: {err}"
        )),
    }
    Ok(data)
}

async fn default_fields(collection: &CollectionDto) -> Result<Vec<NewField>, String> {
    let Some(ref template) = collection.items_default_template else {
        return Ok(Vec::new());
    };
    let fields = api::fetch_template_fields(extract_id_from_iri(template)).await?;
    Ok(fields.into_iter().map(NewField::from).collect())
}

#[function_component(ItemFormPage)]
pub fn item_form_page(props: &ItemFormProps) -> Html {
    let loader = {
        let item_id = props.item_id.clone();
        let collection_id = props.default_collection_id.clone();
        use_load(move || {
            let item_id = item_id.clone();
            let collection_id = collection_id.clone();
            async move {
                let mut data = match (item_id, collection_id) {
                    (Some(id), _) => load_item(&id).await?,
                    (None, Some(id)) => prepare_item(&id).await?,
                    (None, None) => ItemFormData::default(),
                };
                data.collections = list_or_warning(
                    api::fetch_all_collections().await,
                    "collections",
                    &mut data.warnings,
                );
                Ok(data)
            }
        })
    };
    let title = if props.item_id.is_some() {
        "Edit Item"
    } else {
        "Add Item"
    };

    html! {
        <AppLayout {title}>
            { loader.view(|data| html! { <ItemForm data={(*data).clone()} /> }) }
        </AppLayout>
    }
}

/// Creates the tags that were typed in and do not exist yet. Returns the ids of all tags.
async fn create_new_tags(tags: &Edited<Vec<SelectedTag>>) -> Result<Vec<String>, String> {
    let mut ids = Vec::with_capacity(tags.len());
    for tag in tags.iter() {
        if let Some(ref id) = tag.id {
            ids.push(id.clone());
            continue;
        }
        let created = api::create_tag(&TagCreateRequest {
            label: tag.label.clone(),
            description: None,
            category: None,
            visibility: Some("public".to_string()),
        })
        .await?;
        ids.push(created.id.clone());
        // Keep the id, so that a retry does not create the tag again
        let label = tag.label.clone();
        tags.edit(move |tags| {
            if let Some(tag) = tags.iter_mut().find(|t| t.id.is_none() && t.label == label) {
                tag.id = Some(created.id);
            }
        });
    }
    Ok(ids)
}

#[derive(Properties, PartialEq)]
struct ItemFormInnerProps {
    data: ItemFormData,
}

#[function_component(ItemForm)]
fn item_form(props: &ItemFormInnerProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let tags_enabled = use_feature(Feature::Tags);
    let data = &props.data;
    let item = |get: fn(&ItemDto) -> String, default: &str| {
        let item = data.saved.as_ref().map(|saved| &saved.item);
        item.map_or_else(|| default.to_string(), get)
    };

    // What the server has. A new item gets it with the first successful request.
    let saved = use_state(|| data.saved.clone());
    let name = use_state(|| data.name.clone());
    let quantity = use_state(|| item(|i| i.quantity.to_string(), "1"));
    let description = use_state(|| item(|i| i.description.clone().unwrap_or_default(), ""));
    let collection_id = use_state(|| data.collection_id.clone());
    let visibility = use_edited(|| match data.saved {
        Some(_) => NewVisibility::from_saved(&data.visibility),
        None => NewVisibility::from_parent(&data.visibility),
    });
    let delete_image = use_state(|| false);
    let image = use_edited(UploadChoice::default);
    let drafts = use_edited(|| data.drafts.clone());
    let selected_tags = use_edited(|| data.tags.clone());
    let tag_query = use_state(String::new);
    let tag_suggestions = use_state(Vec::<TagAutocompleteItem>::new);
    let selected_related = use_state(|| data.related.clone());
    let related_query = use_state(String::new);
    let related_suggestions = use_state(Vec::<ItemAutocompleteItem>::new);
    // Only what was scraped in this form. The saved address stays without it.
    let scraped_from_url = use_state(|| None::<String>);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    let on_submit = {
        let saved = saved.clone();
        let name = name.clone();
        let quantity = quantity.clone();
        let description = description.clone();
        let collection_id = collection_id.clone();
        let visibility = visibility.clone();
        let delete_image = delete_image.clone();
        let image = image.clone();
        let drafts = drafts.clone();
        let selected_tags = selected_tags.clone();
        let selected_related = selected_related.clone();
        let scraped_from_url = scraped_from_url.clone();
        let submitting = submitting.clone();
        let error = error.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let mut input = ItemInput {
                name: (*name).clone(),
                quantity: quantity.parse::<i32>().unwrap_or(1).max(1),
                description: (*description).clone(),
                collection_id: (*collection_id).clone(),
                visibility: visibility.get().to_string(),
                // A new image replaces the old one, which stays if the upload fails
                delete_image: *delete_image && image.file().is_none(),
                tag_ids: None,
                related_ids: selected_related.iter().map(|r| r.id.clone()).collect(),
                scraped_from_url: (*scraped_from_url).clone(),
            };
            let saved = saved.clone();
            let delete_image = delete_image.clone();
            let image = image.clone();
            let drafts = drafts.clone();
            let selected_tags = selected_tags.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();

            spawn_local(async move {
                // Every completed step is recorded, so that a retry continues after it
                let save = async {
                    if tags_enabled {
                        input.tag_ids = Some(create_new_tags(&selected_tags).await?);
                    }
                    let old_tag_ids = saved.as_ref().map(|saved| saved.tag_ids.clone());
                    let item = match *saved {
                        Some(ref saved) => {
                            api::update_item(&saved.item.id, &input.update_request(saved)).await?
                        }
                        None => api::create_item(&input.create_request()).await?,
                    };
                    let id = item.id.clone();
                    let mut now_saved = SavedItem {
                        item,
                        tag_ids: input.tag_ids.or(old_tag_ids).unwrap_or_default(),
                        related_ids: input.related_ids,
                    };
                    saved.set(Some(now_saved.clone()));
                    if let Some(file) = image.file() {
                        now_saved.item = api::upload_item_image(&id, file)
                            .await
                            .map_err(|err| image_error("item", &err))?;
                        saved.set(Some(now_saved));
                        let uploaded = file.clone();
                        image.edit(move |image| image.mark_uploaded(&uploaded));
                    }
                    delete_image.set(false);
                    save_drafts(DataOwner::Item(&id), &drafts)
                        .await
                        .map_err(|err| {
                            format!("The item was saved, but not all of its fields: {err}")
                        })?;
                    Ok::<_, String>(id)
                };
                match save.await {
                    Ok(id) if page_open.get() => navigator.push(&Route::ItemDetail { id }),
                    Ok(_) => {}
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let heading = if saved.is_some() {
        "Edit Item"
    } else {
        "Add Item"
    };
    let item_id = saved.as_ref().map(|saved| saved.item.id.clone());
    let existing_image = saved.as_ref().and_then(|saved| saved.item.image.as_ref());
    let cancel_route = if !collection_id.is_empty() {
        Route::CollectionDetail {
            id: (*collection_id).clone(),
        }
    } else {
        Route::Collections
    };

    let add_tag = {
        let selected_tags = selected_tags.clone();
        let tag_query = tag_query.clone();
        let tag_suggestions = tag_suggestions.clone();
        Callback::from(move |tag: SelectedTag| {
            if !tag.label.is_empty() {
                selected_tags.edit(move |tags| {
                    let exists = tags.iter().any(|t| {
                        (t.id.is_some() && t.id == tag.id)
                            || t.label.eq_ignore_ascii_case(&tag.label)
                    });
                    if !exists {
                        tags.push(tag);
                    }
                });
            }
            tag_query.set(String::new());
            tag_suggestions.set(Vec::new());
        })
    };
    let add_typed_tag = {
        let add_tag = add_tag.clone();
        let tag_query = tag_query.clone();
        Callback::from(move |()| {
            add_tag.emit(SelectedTag {
                id: None,
                label: tag_query.trim().to_string(),
            });
        })
    };

    let source_address = (*scraped_from_url).clone().or_else(|| {
        saved
            .as_ref()
            .and_then(|saved| saved.item.scraped_from_url.clone())
    });
    let on_scraped = {
        let scraped_from_url = scraped_from_url.clone();
        let name = name.clone();
        let drafts = drafts.clone();
        let image = image.clone();
        Callback::from(move |res: ScrapeResultDto| {
            apply_scraped(res, &name, &drafts, &image, &scraped_from_url)
        })
    };

    html! {
        <>
            <IfFeature feature={Feature::Scraping}>
                <ScrapePanel
                    scraper_type="item"
                    editing={data.saved.is_some()}
                    {on_scraped}
                    scraped_from_url={source_address}
                />
            </IfFeature>
            { view_warnings(&data.warnings) }
            <div class="card">
                <h2>{ heading }</h2>
                if let Some(ref err) = *error {
                    <div class="alert-error" data-testid="item-form-error">{ err }</div>
                }
                <form onsubmit={on_submit} data-testid="item-form">
                    <div class="form-group">
                        <label for="item-name">{"Name"}</label>
                        <input
                            id="item-name"
                            type="text"
                            required=true
                            data-testid="item-name-input"
                            value={(*name).clone()}
                            oninput={{
                                let name = name.clone();
                                Callback::from(move |e: InputEvent| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    name.set(input.value());
                                })
                            }}
                        />
                    </div>

                    <div class="form-row">
                        <div class="form-group">
                            <label for="item-quantity">{"Quantity"}</label>
                            <input
                                id="item-quantity"
                                type="number"
                                min="1"
                                required=true
                                data-testid="item-quantity-input"
                                value={(*quantity).clone()}
                                oninput={{
                                    let quantity = quantity.clone();
                                    Callback::from(move |e: InputEvent| {
                                        let input: HtmlInputElement = e.target_unchecked_into();
                                        quantity.set(input.value());
                                    })
                                }}
                            />
                        </div>

                        <div class="form-group">
                            <label for="item-collection">{"Collection"}</label>
                            <select
                                id="item-collection"
                                required=true
                                data-testid="item-collection-select"
                                value={(*collection_id).clone()}
                                onchange={{
                                    let collection_id = collection_id.clone();
                                    let collections = data.collections.clone();
                                    let visibility = visibility.clone();
                                    let is_new = saved.is_none();
                                    Callback::from(move |e: Event| {
                                        let sel: HtmlSelectElement = e.target_unchecked_into();
                                        let id = sel.value();
                                        let parent = collections.iter().find(|c| c.id == id);
                                        if let Some(parent) = parent.filter(|_| is_new) {
                                            let parent = parent.visibility.clone();
                                            visibility.edit(move |v| v.follow(&parent));
                                        }
                                        collection_id.set(id);
                                    })
                                }}
                            >
                                <option value="" disabled=true selected={collection_id.is_empty()}>{"Select a collection"}</option>
                                { unlisted_option(
                                    collection_id.as_str(),
                                    data.collections.iter().map(|c| c.id.as_str()),
                                    UNLISTED_ENTRY,
                                ) }
                                { for data.collections.iter().map(|c| {
                                    let cid = c.id.clone();
                                    let selected = *collection_id == cid;
                                    html! {
                                        <option value={cid} selected={selected}>{ &c.title }</option>
                                    }
                                }) }
                            </select>
                        </div>

                        <div class="form-group">
                            <label for="item-visibility">{"Visibility"}</label>
                            <select
                                id="item-visibility"
                                data-testid="item-visibility-select"
                                value={visibility.get().to_string()}
                                onchange={{
                                    let visibility = visibility.clone();
                                    Callback::from(move |e: Event| {
                                        let sel: HtmlSelectElement = e.target_unchecked_into();
                                        let chosen = sel.value();
                                        visibility.edit(move |v| v.choose(chosen));
                                    })
                                }}
                            >
                                <option value="public" selected={visibility.get() == "public"}>{"Public"}</option>
                                <option value="internal" selected={visibility.get() == "internal"}>{"Internal"}</option>
                                <option value="private" selected={visibility.get() == "private"}>{"Private"}</option>
                            </select>
                        </div>
                    </div>

                    <div class="form-group">
                        <label for="item-description">{"Description"}</label>
                        <textarea
                            id="item-description"
                            rows="4"
                            data-testid="item-description-input"
                            value={(*description).clone()}
                            oninput={{
                                let description = description.clone();
                                Callback::from(move |e: InputEvent| {
                                    let ta: HtmlTextAreaElement = e.target_unchecked_into();
                                    description.set(ta.value());
                                })
                            }}
                        />
                    </div>

                    <div class="form-group">
                        <label for="item-image">{"Image"}</label>
                        <input
                            id="item-image"
                            type="file"
                            accept="image/*"
                            data-testid="item-image-input"
                            onchange={{
                                let image = image.clone();
                                Callback::from(move |e: Event| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    let file = input.files().and_then(|fl| fl.get(0));
                                    image.edit(move |image| image.choose(file));
                                })
                            }}
                        />
                        { view_scraped_image(&image, "item-scraped-image", {
                            let image = image.clone();
                            Callback::from(move |()| image.edit(|image| image.set_scraped(None)))
                        }) }
                    </div>

                    if let Some(img) = existing_image {
                        <div class="form-group">
                            <img src={format!("/{img}")} alt="Current item" style="max-width: 160px; border-radius: 6px; display: block; margin-bottom: 0.5rem;" />
                            <label>
                                <input
                                    type="checkbox"
                                    checked={*delete_image}
                                    onchange={{
                                        let delete_image = delete_image.clone();
                                        Callback::from(move |e: Event| {
                                            let input: HtmlInputElement = e.target_unchecked_into();
                                            delete_image.set(input.checked());
                                        })
                                    }}
                                />
                                {"Delete current image"}
                            </label>
                        </div>
                    }

                    if tags_enabled {
                        <div class="form-group">
                            <label for="item-tags-input">{"Tags"}</label>
                            <div style="display:flex;gap:0.5rem;">
                                <input
                                    id="item-tags-input"
                                    type="text"
                                    placeholder="Type tag name to search or create..."
                                    data-testid="item-tags-input"
                                    value={(*tag_query).clone()}
                                    oninput={{
                                        let tag_query = tag_query.clone();
                                        let tag_suggestions = tag_suggestions.clone();
                                        Callback::from(move |e: InputEvent| {
                                            let input: HtmlInputElement = e.target_unchecked_into();
                                            let val = input.value();
                                            tag_query.set(val.clone());
                                            let tag_suggestions = tag_suggestions.clone();
                                            if val.trim().is_empty() {
                                                tag_suggestions.set(Vec::new());
                                            } else {
                                                spawn_local(async move {
                                                    if let Ok(found) = api::autocomplete_tags(val.trim()).await {
                                                        tag_suggestions.set(found);
                                                    }
                                                });
                                            }
                                        })
                                    }}
                                    onkeydown={{
                                        let add_typed_tag = add_typed_tag.clone();
                                        Callback::from(move |e: KeyboardEvent| {
                                            if e.key() == "Enter" {
                                                e.prevent_default();
                                                add_typed_tag.emit(());
                                            }
                                        })
                                    }}
                                />
                                <button
                                    type="button"
                                    class="btn btn-secondary"
                                    data-testid="item-tags-add-btn"
                                    onclick={add_typed_tag.reform(|_: MouseEvent| ())}
                                >
                                    {"Add"}
                                </button>
                            </div>
                            if !tag_suggestions.is_empty() {
                                <div style="display:flex;flex-wrap:wrap;gap:0.25rem;margin-top:0.35rem;" data-testid="item-tag-suggestions">
                                    { for tag_suggestions.iter().map(|s| {
                                        let tag = SelectedTag {
                                            id: Some(s.id.clone()),
                                            label: s.label.clone(),
                                        };
                                        html! {
                                            <button
                                                type="button"
                                                class="btn btn-secondary btn-sm"
                                                onclick={add_tag.reform(move |_: MouseEvent| tag.clone())}
                                            >
                                                { &s.label }
                                            </button>
                                        }
                                    }) }
                                </div>
                            }
                            if !selected_tags.is_empty() {
                                <div style="display:flex;flex-wrap:wrap;gap:0.4rem;margin-top:0.5rem;" data-testid="item-selected-tags">
                                    { for selected_tags.iter().map(|t| {
                                        let tag = t.clone();
                                        let selected_tags = selected_tags.clone();
                                        html! {
                                            <span class="badge" style="display:inline-flex;align-items:center;gap:0.3rem;">
                                                { &t.label }
                                                <button
                                                    type="button"
                                                    style="background:none;border:none;cursor:pointer;font-weight:bold;padding:0;"
                                                    onclick={Callback::from(move |_| {
                                                        let tag = tag.clone();
                                                        selected_tags.edit(move |tags| tags.retain(|t| *t != tag));
                                                    })}
                                                >
                                                    {"×"}
                                                </button>
                                            </span>
                                        }
                                    }) }
                                </div>
                            }
                        </div>
                    }

                    <div class="form-group">
                        <label for="item-related-input">{"Related Items"}</label>
                        <input
                            id="item-related-input"
                            type="text"
                            placeholder="Search items to link..."
                            data-testid="item-related-input"
                            value={(*related_query).clone()}
                            oninput={{
                                let related_query = related_query.clone();
                                let related_suggestions = related_suggestions.clone();
                                let self_id = item_id.clone();
                                Callback::from(move |e: InputEvent| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    let val = input.value();
                                    related_query.set(val.clone());
                                    let related_suggestions = related_suggestions.clone();
                                    let self_id = self_id.clone();
                                    if val.trim().is_empty() {
                                        related_suggestions.set(Vec::new());
                                    } else {
                                        spawn_local(async move {
                                            if let Ok(found) = api::autocomplete_items(val.trim()).await {
                                                let filtered: Vec<_> = found
                                                    .into_iter()
                                                    .filter(|i| self_id.as_deref() != Some(i.id.as_str()))
                                                    .collect();
                                                related_suggestions.set(filtered);
                                            }
                                        });
                                    }
                                })
                            }}
                        />
                        if !related_suggestions.is_empty() {
                            <div style="display:flex;flex-wrap:wrap;gap:0.25rem;margin-top:0.35rem;" data-testid="item-related-suggestions">
                                { for related_suggestions.iter().map(|s| {
                                    let sid = s.id.clone();
                                    let sname = s.name.clone();
                                    let selected_related = selected_related.clone();
                                    let related_query = related_query.clone();
                                    let related_suggestions = related_suggestions.clone();
                                    html! {
                                        <button
                                            type="button"
                                            class="btn btn-secondary btn-sm"
                                            onclick={Callback::from(move |_| {
                                                let mut next = (*selected_related).clone();
                                                if !next.iter().any(|r| r.id == sid) {
                                                    next.push(SelectedRelatedItem { id: sid.clone(), name: sname.clone() });
                                                    selected_related.set(next);
                                                }
                                                related_query.set(String::new());
                                                related_suggestions.set(Vec::new());
                                            })}
                                        >
                                            { &s.name }
                                        </button>
                                    }
                                }) }
                            </div>
                        }
                        if !selected_related.is_empty() {
                            <div style="display:flex;flex-wrap:wrap;gap:0.4rem;margin-top:0.5rem;" data-testid="item-selected-related">
                                { for selected_related.iter().enumerate().map(|(idx, r)| {
                                    let selected_related = selected_related.clone();
                                    html! {
                                        <span class="badge" style="display:inline-flex;align-items:center;gap:0.3rem;">
                                            { &r.name }
                                            <button
                                                type="button"
                                                style="background:none;border:none;cursor:pointer;font-weight:bold;padding:0;"
                                                onclick={Callback::from(move |_| {
                                                    let mut next = (*selected_related).clone();
                                                    if idx < next.len() {
                                                        next.remove(idx);
                                                        selected_related.set(next);
                                                    }
                                                })}
                                            >
                                                {"×"}
                                            </button>
                                        </span>
                                    }
                                }) }
                            </div>
                        }
                    </div>

                    <DatumEditor
                        drafts={drafts.clone()}
                        collection_id_for_suggestions={Some((*collection_id).clone())}
                    />

                    <div class="form-actions">
                        <button
                            type="submit"
                            class="btn btn-primary"
                            disabled={*submitting}
                            data-testid="item-submit"
                        >
                            { if *submitting { "Saving..." } else { "Save Item" } }
                        </button>
                        <Link<Route> to={cancel_route} classes="btn btn-secondary">
                            {"Cancel"}
                        </Link<Route>>
                    </div>
                </form>
            </div>
        </>
    }
}
