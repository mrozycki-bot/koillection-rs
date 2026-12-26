use koillection_shared::{
    extract_id_from_iri, BreadcrumbItem, CollectionDto, Feature, ItemAutocompleteItem, ItemDto,
    ScrapeResultDto, TagAutocompleteItem, TagCreateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, KeyboardEvent};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::datum_editor::{
    apply_scraped, save_drafts, DataOwner, DatumEditor, DraftList,
};
use crate::components::drop_area::{DropArea, IMAGE_FORMATS, IMAGE_TYPES};
use crate::components::features::{use_feature, IfFeature};
use crate::components::field::{
    visibility_options, Checkbox, Field, SaveBar, SelectField, TextField,
};
use crate::components::form::{Form, SaveError};
use crate::components::form_state::{
    image_error, list_or_warning, unlisted_option, use_edited, use_load, use_page_open,
    view_warnings, Edited, UNLISTED_ENTRY,
};
use crate::components::layout::AppLayout;
use crate::components::marks::Chip;
use crate::components::page_head::PageHead;
use crate::components::scrape_panel::ScrapePanel;
use crate::components::scraped_image::{view_scraped_image, UploadChoice};
use crate::logic::datum_draft::NewField;
use crate::logic::item_changes::{ItemInput, SavedItem};
use crate::logic::new_visibility::NewVisibility;
use crate::navigation::{entry_crumbs, Crumb};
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
    /// The pages above the form.
    trail: Vec<BreadcrumbItem>,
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
                // Without the names, there is still the link to all collections
                if let Ok(trail) = api::fetch_collection_breadcrumbs(&data.collection_id).await {
                    data.trail = trail;
                }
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
        "Edit item"
    } else {
        "Add item"
    };

    let ready = loader.ready();
    let mut crumbs = entry_crumbs(
        Crumb::page("nav.collections", Route::Collections),
        ready.map_or(&[][..], |data| &data.trail),
        None,
        |id| Route::CollectionDetail { id },
    );
    if let Some(saved) = ready.and_then(|data| data.saved.as_ref()) {
        let id = saved.item.id.clone();
        crumbs.push(Crumb::entry(
            saved.item.name.clone(),
            Route::ItemDetail { id },
        ));
    }

    html! {
        <AppLayout {title} {crumbs}>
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

        Callback::from(move |()| {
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
        "Edit item"
    } else {
        "Add item"
    };
    let item_id = saved.as_ref().map(|saved| saved.item.id.clone());
    let existing_image = saved.as_ref().and_then(|saved| saved.item.image.as_ref());
    // Back to where the form was opened
    let cancel_route = if let Some(ref id) = item_id {
        Route::ItemDetail { id: id.clone() }
    } else if !collection_id.is_empty() {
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

    let on_collection = {
        let collection_id = collection_id.clone();
        let collections = data.collections.clone();
        let visibility = visibility.clone();
        let is_new = saved.is_none();
        Callback::from(move |id: String| {
            let parent = collections.iter().find(|c| c.id == id);
            if let Some(parent) = parent.filter(|_| is_new) {
                let parent = parent.visibility.clone();
                visibility.edit(move |v| v.follow(&parent));
            }
            collection_id.set(id);
        })
    };

    let on_tag_query = {
        let tag_query = tag_query.clone();
        let tag_suggestions = tag_suggestions.clone();
        Callback::from(move |text: String| {
            tag_query.set(text.clone());
            let tag_suggestions = tag_suggestions.clone();
            if text.trim().is_empty() {
                tag_suggestions.set(Vec::new());
            } else {
                spawn_local(async move {
                    if let Ok(found) = api::autocomplete_tags(text.trim()).await {
                        tag_suggestions.set(found);
                    }
                });
            }
        })
    };
    let view_tags = || {
        let on_enter = add_typed_tag.clone();
        html! {
            <Field id="item-tags-input" label="Tags" optional=true>
                if !selected_tags.is_empty() {
                    <div class="chips" data-testid="item-selected-tags">
                        { for selected_tags.iter().map(|t| {
                            let tag = t.clone();
                            let selected_tags = selected_tags.clone();
                            html! {
                                <Chip
                                    key={t.label.clone()}
                                    name={t.label.clone()}
                                    on_remove={Callback::from(move |()| {
                                        let tag = tag.clone();
                                        selected_tags.edit(move |tags| tags.retain(|t| *t != tag));
                                    })}
                                >
                                    { &t.label }
                                </Chip>
                            }
                        }) }
                    </div>
                }
                <div class="with-button">
                    <input
                        id="item-tags-input"
                        type="text"
                        autocomplete="off"
                        placeholder="Type to find or create a tag"
                        data-testid="item-tags-input"
                        value={(*tag_query).clone()}
                        oninput={on_tag_query.reform(|e: InputEvent| {
                            e.target_unchecked_into::<HtmlInputElement>().value()
                        })}
                        onkeydown={Callback::from(move |e: KeyboardEvent| {
                            if e.key() == "Enter" {
                                e.prevent_default();
                                on_enter.emit(());
                            }
                        })}
                    />
                    <Button
                        onclick={add_typed_tag.reform(|_: MouseEvent| ())}
                        test_id="item-tags-add-btn"
                    >
                        {"Add"}
                    </Button>
                </div>
                if !tag_suggestions.is_empty() {
                    <div class="suggestions" data-testid="item-tag-suggestions">
                        { for tag_suggestions.iter().map(|s| {
                            let tag = SelectedTag {
                                id: Some(s.id.clone()),
                                label: s.label.clone(),
                            };
                            html! {
                                <Button
                                    key={s.id.clone()}
                                    small=true
                                    onclick={add_tag.reform(move |_: MouseEvent| tag.clone())}
                                >
                                    { &s.label }
                                </Button>
                            }
                        }) }
                    </div>
                }
            </Field>
        }
    };

    let on_related_query = {
        let related_query = related_query.clone();
        let related_suggestions = related_suggestions.clone();
        let self_id = item_id.clone();
        Callback::from(move |e: InputEvent| {
            let text = e.target_unchecked_into::<HtmlInputElement>().value();
            related_query.set(text.clone());
            let related_suggestions = related_suggestions.clone();
            let self_id = self_id.clone();
            if text.trim().is_empty() {
                related_suggestions.set(Vec::new());
            } else {
                spawn_local(async move {
                    if let Ok(mut found) = api::autocomplete_items(text.trim()).await {
                        found.retain(|i| self_id.as_deref() != Some(i.id.as_str()));
                        related_suggestions.set(found);
                    }
                });
            }
        })
    };
    let view_related = || {
        html! {
            <Field id="item-related-input" label="Related items" optional=true>
                if !selected_related.is_empty() {
                    <div class="chips" data-testid="item-selected-related">
                        { for selected_related.iter().map(|r| {
                            let id = r.id.clone();
                            let selected_related = selected_related.clone();
                            html! {
                                <Chip
                                    key={r.id.clone()}
                                    name={r.name.clone()}
                                    on_remove={Callback::from(move |()| {
                                        let mut next = (*selected_related).clone();
                                        next.retain(|r| r.id != id);
                                        selected_related.set(next);
                                    })}
                                >
                                    { &r.name }
                                </Chip>
                            }
                        }) }
                    </div>
                }
                <input
                    id="item-related-input"
                    type="text"
                    autocomplete="off"
                    placeholder="Type to find an item"
                    data-testid="item-related-input"
                    value={(*related_query).clone()}
                    oninput={on_related_query}
                />
                if !related_suggestions.is_empty() {
                    <div class="suggestions" data-testid="item-related-suggestions">
                        { for related_suggestions.iter().map(|s| {
                            let found = SelectedRelatedItem {
                                id: s.id.clone(),
                                name: s.name.clone(),
                            };
                            let selected_related = selected_related.clone();
                            let related_query = related_query.clone();
                            let related_suggestions = related_suggestions.clone();
                            html! {
                                <Button
                                    key={s.id.clone()}
                                    small=true
                                    onclick={Callback::from(move |_: MouseEvent| {
                                        let mut next = (*selected_related).clone();
                                        if !next.iter().any(|r| r.id == found.id) {
                                            next.push(found.clone());
                                            selected_related.set(next);
                                        }
                                        related_query.set(String::new());
                                        related_suggestions.set(Vec::new());
                                    })}
                                >
                                    { &s.name }
                                </Button>
                            }
                        }) }
                    </div>
                }
            </Field>
        }
    };

    html! {
        <>
            <PageHead title={heading} />
            <IfFeature feature={Feature::Scraping}>
                <ScrapePanel
                    scraper_type="item"
                    editing={data.saved.is_some()}
                    {on_scraped}
                    scraped_from_url={source_address}
                />
            </IfFeature>
            { view_warnings(&data.warnings) }
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="item-form-error" />
            }
            <Form onsubmit={on_submit} test_id="item-form">
                <TextField
                    id="item-name"
                    label="Name"
                    required=true
                    value={(*name).clone()}
                    oninput={Callback::from(move |text| name.set(text))}
                    test_id="item-name-input"
                />
                <DropArea
                    id="item-image"
                    label="Image"
                    accept={IMAGE_TYPES}
                    formats={IMAGE_FORMATS}
                    current={existing_image.map(|image| format!("/{image}"))}
                    onfile={{
                        let image = image.clone();
                        Callback::from(move |file| image.edit(move |image| image.choose(file)))
                    }}
                    test_id="item-image-input"
                >
                    { view_scraped_image(&image, "item-scraped-image", {
                        let image = image.clone();
                        Callback::from(move |()| image.edit(|image| image.set_scraped(None)))
                    }) }
                    if existing_image.is_some() {
                        <Checkbox
                            label="Delete current image"
                            checked={*delete_image}
                            onchange={Callback::from(move |on| delete_image.set(on))}
                            test_id="item-delete-image"
                        />
                    }
                </DropArea>
                <div class="g3">
                    <TextField
                        id="item-quantity"
                        label="Quantity"
                        kind="number"
                        min="1"
                        required=true
                        value={(*quantity).clone()}
                        oninput={Callback::from(move |text| quantity.set(text))}
                        test_id="item-quantity-input"
                    />
                    <SelectField
                        id="item-visibility"
                        label="Visibility"
                        value={visibility.get().to_string()}
                        onchange={{
                            let visibility = visibility.clone();
                            Callback::from(move |chosen| visibility.edit(move |v| v.choose(chosen)))
                        }}
                        test_id="item-visibility-select"
                    >
                        { visibility_options(visibility.get()) }
                    </SelectField>
                    <SelectField
                        id="item-collection"
                        label="Collection"
                        required=true
                        value={(*collection_id).clone()}
                        onchange={on_collection}
                        test_id="item-collection-select"
                    >
                        <option value="" disabled=true selected={collection_id.is_empty()}>
                            {"Select a collection"}
                        </option>
                        { unlisted_option(
                            collection_id.as_str(),
                            data.collections.iter().map(|c| c.id.as_str()),
                            UNLISTED_ENTRY,
                        ) }
                        { for data.collections.iter().map(|c| html! {
                            <option value={c.id.clone()} selected={*collection_id == c.id}>
                                { &c.title }
                            </option>
                        }) }
                    </SelectField>
                </div>
                <TextField
                    id="item-description"
                    label="Description"
                    kind="textarea"
                    optional=true
                    value={(*description).clone()}
                    oninput={Callback::from(move |text| description.set(text))}
                    test_id="item-description-input"
                />
                if tags_enabled {
                    { view_tags() }
                }
                { view_related() }

                <DatumEditor
                    title="Fields"
                    drafts={drafts.clone()}
                    collection_id_for_suggestions={Some((*collection_id).clone())}
                />

                <SaveBar>
                    <Button
                        kind={ButtonKind::Main}
                        submit=true
                        busy={*submitting}
                        test_id="item-submit"
                    >
                        { if *submitting { "Saving..." } else { "Save item" } }
                    </Button>
                    <LinkButton to={cancel_route}>{"Cancel"}</LinkButton>
                </SaveBar>
            </Form>
        </>
    }
}
