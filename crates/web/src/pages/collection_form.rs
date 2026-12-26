use koillection_shared::{
    collection_iri, extract_id_from_iri, template_iri, CollectionCreateRequest, CollectionDto,
    CollectionUpdateRequest, Feature, ScrapeResultDto, TemplateDto,
};
use serde::{Deserialize, Serialize};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::AuthContext;
use crate::components::datum_editor::{
    apply_scraped, save_drafts, DataOwner, DatumEditor, DraftList,
};
use crate::components::features::IfFeature;
use crate::components::form_state::{
    image_error, list_or_warning, unlisted_option, use_edited, use_load, use_page_open,
    view_warnings, UNLISTED_ENTRY,
};
use crate::components::layout::AppLayout;
use crate::components::scrape_panel::ScrapePanel;
use crate::components::scraped_image::{view_scraped_image, UploadChoice};
use crate::components::states::{Message, MessageKind};
use crate::logic::changes::{
    changed, changed_color, changed_link, changed_source, link, linked_id, non_blank,
};
use crate::logic::display_settings::{changed_mode_patch, DEFAULT_DISPLAY_MODE};
use crate::logic::new_visibility::NewVisibility;
use crate::router::Route;

/// The query of [`Route::CollectionAdd`], as in Legacy PHP.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewCollectionQuery {
    pub parent: Option<String>,
}

#[derive(Properties, PartialEq)]
pub struct CollectionFormProps {
    #[prop_or_default]
    pub id: Option<String>,
    /// Only for a new collection.
    #[prop_or_default]
    pub default_parent_id: Option<String>,
}

/// Everything that the form shows when it opens.
#[derive(Clone, PartialEq, Default)]
struct CollectionFormData {
    saved: Option<CollectionDto>,
    /// From the address of the page. It may belong to someone else.
    parent: Option<CollectionDto>,
    drafts: DraftList,
    collections: Vec<CollectionDto>,
    templates: Vec<TemplateDto>,
    warnings: Vec<String>,
}

async fn load_form(
    id: Option<String>,
    parent_id: Option<String>,
) -> Result<CollectionFormData, String> {
    let mut data = CollectionFormData::default();
    if let Some(id) = id {
        data.saved = Some(api::fetch_collection(&id).await?);
        data.drafts = DraftList::from_dtos(&api::fetch_collection_data(&id).await?);
    } else if let Some(id) = parent_id {
        // A failed request must not open the form without the parent and its visibility
        data.parent = api::fetch_collection_if_found(&id).await?;
    }
    let warnings = &mut data.warnings;
    data.collections = list_or_warning(api::fetch_all_collections().await, "collections", warnings);
    data.templates = list_or_warning(api::fetch_templates().await, "templates", warnings);
    Ok(data)
}

/// The form for a new collection, with the parent from the address.
#[function_component(CollectionAddPage)]
pub fn collection_add_page() -> Html {
    let parent_id = use_location()
        .and_then(|location| location.query::<NewCollectionQuery>().ok())
        .and_then(|query| query.parent)
        // Anything else is not an id and could change the address of the request
        .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    let key = parent_id.clone().unwrap_or_default();
    html! { <CollectionFormPage {key} default_parent_id={parent_id} /> }
}

#[function_component(CollectionFormPage)]
pub fn collection_form_page(props: &CollectionFormProps) -> Html {
    let loader = {
        let id = props.id.clone();
        let parent_id = props.default_parent_id.clone();
        use_load(move || load_form(id.clone(), parent_id.clone()))
    };
    let title = if props.id.is_some() {
        "Edit Collection"
    } else {
        "Add Collection"
    };

    html! {
        <AppLayout {title}>
            { loader.view(|data| html! { <CollectionForm data={(*data).clone()} /> }) }
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct CollectionFormInnerProps {
    data: CollectionFormData,
}

#[function_component(CollectionForm)]
fn collection_form(props: &CollectionFormInnerProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let data = &props.data;
    let default_parent = data.parent.as_ref().filter(|parent| {
        let user = auth.user.as_ref();
        user.is_some_and(|user| user.id == extract_id_from_iri(&parent.owner))
    });
    let initial = |get: fn(&CollectionDto) -> &str, default: &str| {
        data.saved.as_ref().map_or(default, get).to_string()
    };

    // What the server has. A new collection gets it with the first successful request.
    let saved = use_state(|| data.saved.clone());
    let title = use_state(|| initial(|c| &c.title, ""));
    let parent_id = use_state(|| {
        let default = default_parent.map_or("", |parent| &parent.id);
        initial(|c| linked_id(c.parent.as_deref()), default)
    });
    let visibility = use_edited(|| match data.saved {
        Some(ref saved) => NewVisibility::from_saved(&saved.visibility),
        None => NewVisibility::from_parent(default_parent.map_or("public", |p| &p.visibility)),
    });
    let display_mode = use_state(|| {
        let mode = |c: &CollectionDto| c.items_display_configuration.display_mode.clone();
        let source = data.saved.as_ref().or(default_parent);
        source.map_or_else(|| DEFAULT_DISPLAY_MODE.to_string(), mode)
    });
    let color = use_state(|| initial(|c| &c.color, ""));
    let default_template_id =
        use_state(|| initial(|c| linked_id(c.items_default_template.as_deref()), ""));
    let delete_image = use_state(|| false);
    let image = use_edited(UploadChoice::default);
    let drafts = use_edited(|| data.drafts.clone());
    // Only what was scraped in this form. The saved address stays without it.
    let scraped_from_url = use_state(|| None::<String>);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    let on_submit = {
        let saved = saved.clone();
        let title = title.clone();
        let parent_id = parent_id.clone();
        let visibility = visibility.clone();
        let display_mode = display_mode.clone();
        let color = color.clone();
        let default_template_id = default_template_id.clone();
        let delete_image = delete_image.clone();
        let image = image.clone();
        let drafts = drafts.clone();
        let scraped_from_url = scraped_from_url.clone();
        let submitting = submitting.clone();
        let error = error.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let saved = saved.clone();
            let title = title.clone();
            let parent_id = parent_id.clone();
            let visibility = visibility.clone();
            let display_mode = display_mode.clone();
            let color = color.clone();
            let default_template_id = default_template_id.clone();
            let delete_image = delete_image.clone();
            let image = image.clone();
            let drafts = drafts.clone();
            let scraped_from_url = scraped_from_url.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();

            spawn_local(async move {
                // Every completed step is recorded, so that a retry continues after it
                let save = async {
                    let collection = if let Some(ref old) = *saved {
                        let req = CollectionUpdateRequest {
                            title: changed(&old.title, &*title),
                            parent: changed_link(old.parent.as_deref(), &parent_id, collection_iri),
                            items_default_template: changed_link(
                                old.items_default_template.as_deref(),
                                &default_template_id,
                                template_iri,
                            ),
                            color: changed_color(&old.color, &color),
                            visibility: changed(old.visibility.as_str(), visibility.get()),
                            // A new image replaces the old one, which stays if the upload fails
                            delete_image: (*delete_image && image.file().is_none()).then_some(true),
                            children_display_configuration: None,
                            items_display_configuration: changed_mode_patch(
                                &old.items_display_configuration.display_mode,
                                &display_mode,
                            ),
                            scraped_from_url: changed_source(
                                old.scraped_from_url.as_deref(),
                                scraped_from_url.as_deref(),
                            ),
                        };
                        api::update_collection(&old.id, &req).await?
                    } else {
                        let req = CollectionCreateRequest {
                            title: (*title).clone(),
                            parent: link(&parent_id, collection_iri),
                            items_default_template: link(&default_template_id, template_iri),
                            color: non_blank(&color),
                            visibility: Some(visibility.get().to_string()),
                            children_display_configuration: None,
                            items_display_configuration: changed_mode_patch(
                                DEFAULT_DISPLAY_MODE,
                                &display_mode,
                            ),
                            scraped_from_url: (*scraped_from_url).clone(),
                        };
                        api::create_collection(&req).await?
                    };
                    let id = collection.id.clone();
                    saved.set(Some(collection));
                    if let Some(file) = image.file() {
                        let uploaded = api::upload_collection_image(&id, file)
                            .await
                            .map_err(|err| image_error("collection", &err))?;
                        saved.set(Some(uploaded));
                        let uploaded = file.clone();
                        image.edit(move |image| image.mark_uploaded(&uploaded));
                    }
                    delete_image.set(false);
                    save_drafts(DataOwner::Collection(&id), &drafts)
                        .await
                        .map_err(|err| {
                            format!("The collection was saved, but not all of its fields: {err}")
                        })?;
                    Ok::<_, String>(id)
                };
                match save.await {
                    Ok(id) if page_open.get() => navigator.push(&Route::CollectionDetail { id }),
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
        "Edit Collection"
    } else {
        "Add Collection"
    };
    let saved_id = saved.as_ref().map(|c| c.id.as_str());
    let existing_image = saved.as_ref().and_then(|c| c.image.as_ref());

    let source_address = (*scraped_from_url).clone().or_else(|| {
        saved
            .as_ref()
            .and_then(|saved| saved.scraped_from_url.clone())
    });
    let on_scraped = {
        let scraped_from_url = scraped_from_url.clone();
        let title = title.clone();
        let drafts = drafts.clone();
        let image = image.clone();
        Callback::from(move |res: ScrapeResultDto| {
            apply_scraped(res, &title, &drafts, &image, &scraped_from_url)
        })
    };

    html! {
        <>
            <IfFeature feature={Feature::Scraping}>
                <ScrapePanel
                    scraper_type="collection"
                    editing={data.saved.is_some()}
                    {on_scraped}
                    scraped_from_url={source_address}
                />
            </IfFeature>
            { view_warnings(&data.warnings) }
            <div class="card">
                <h1>{ heading }</h1>
                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error} test_id="collection-form-error">{ err }</Message>
                }
                <form onsubmit={on_submit} data-testid="collection-form">
                    <div class="form-group">
                        <label for="collection-title">{"Title"}</label>
                        <input
                            id="collection-title"
                            type="text"
                            required=true
                            data-testid="collection-title-input"
                            value={(*title).clone()}
                            oninput={{
                                let title = title.clone();
                                Callback::from(move |e: InputEvent| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    title.set(input.value());
                                })
                            }}
                        />
                    </div>

                    <div class="form-row">
                        <div class="form-group">
                            <label for="collection-parent">{"Parent Collection"}</label>
                            <select
                                id="collection-parent"
                                data-testid="collection-parent-select"
                                value={(*parent_id).clone()}
                                onchange={{
                                    let parent_id = parent_id.clone();
                                    let collections = data.collections.clone();
                                    let visibility = visibility.clone();
                                    let is_new = saved.is_none();
                                    Callback::from(move |e: Event| {
                                        let sel: HtmlSelectElement = e.target_unchecked_into();
                                        let id = sel.value();
                                        if is_new {
                                            let parent = collections.iter().find(|c| c.id == id);
                                            let parent = parent
                                                .map_or("public", |c| &c.visibility)
                                                .to_string();
                                            visibility.edit(move |v| v.follow(&parent));
                                        }
                                        parent_id.set(id);
                                    })
                                }}
                            >
                                <option value="" selected={parent_id.is_empty()}>{"None (root)"}</option>
                                { unlisted_option(
                                    parent_id.as_str(),
                                    data.collections.iter().map(|c| c.id.as_str()),
                                    UNLISTED_ENTRY,
                                ) }
                                { for data.collections.iter().filter(|c| saved_id != Some(c.id.as_str())).map(|c| {
                                    let cid = c.id.clone();
                                    let selected = *parent_id == cid;
                                    html! {
                                        <option value={cid} selected={selected}>{ &c.title }</option>
                                    }
                                }) }
                            </select>
                        </div>

                        <div class="form-group">
                            <label for="collection-visibility">{"Visibility"}</label>
                            <select
                                id="collection-visibility"
                                data-testid="collection-visibility-select"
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

                        <div class="form-group">
                            <label for="collection-display-mode">{"Display Mode"}</label>
                            <select
                                id="collection-display-mode"
                                data-testid="collection-display-mode-select"
                                value={(*display_mode).clone()}
                                onchange={{
                                    let display_mode = display_mode.clone();
                                    Callback::from(move |e: Event| {
                                        let sel: HtmlSelectElement = e.target_unchecked_into();
                                        display_mode.set(sel.value());
                                    })
                                }}
                            >
                                <option value="grid" selected={*display_mode == "grid"}>{"Grid"}</option>
                                <option value="list" selected={*display_mode == "list"}>{"List"}</option>
                            </select>
                        </div>
                    </div>

                    <div class="form-row">
                        <div class="form-group">
                            <label for="collection-color">{"Color (6-char hex)"}</label>
                            <input
                                id="collection-color"
                                type="text"
                                placeholder="e.g. E3F2FD"
                                data-testid="collection-color-input"
                                value={(*color).clone()}
                                oninput={{
                                    let color = color.clone();
                                    Callback::from(move |e: InputEvent| {
                                        let input: HtmlInputElement = e.target_unchecked_into();
                                        color.set(input.value());
                                    })
                                }}
                            />
                        </div>

                        <div class="form-group">
                            <label for="collection-image">{"Cover Image"}</label>
                            <input
                                id="collection-image"
                                type="file"
                                accept="image/*"
                                data-testid="collection-image-input"
                                onchange={{
                                    let image = image.clone();
                                    Callback::from(move |e: Event| {
                                        let input: HtmlInputElement = e.target_unchecked_into();
                                        let file = input.files().and_then(|fl| fl.get(0));
                                        image.edit(move |image| image.choose(file));
                                    })
                                }}
                            />
                            { view_scraped_image(&image, "collection-scraped-image", {
                                let image = image.clone();
                                Callback::from(move |()| image.edit(|image| image.set_scraped(None)))
                            }) }
                        </div>
                        <IfFeature feature={Feature::Templates}>
                            <div class="form-group">
                                <label for="collection-template">{"Default Item Template"}</label>
                                <select
                                    id="collection-template"
                                    data-testid="collection-template-select"
                                    value={(*default_template_id).clone()}
                                    onchange={{
                                        let default_template_id = default_template_id.clone();
                                        Callback::from(move |e: Event| {
                                            let sel: HtmlSelectElement = e.target_unchecked_into();
                                            default_template_id.set(sel.value());
                                        })
                                    }}
                                >
                                    <option value="" selected={default_template_id.is_empty()}>{"None"}</option>
                                    { unlisted_option(
                                        default_template_id.as_str(),
                                        data.templates.iter().map(|t| t.id.as_str()),
                                        UNLISTED_ENTRY,
                                    ) }
                                    { for data.templates.iter().map(|t| {
                                        let tid = t.id.clone();
                                        html! {
                                            <option value={tid.clone()} selected={*default_template_id == tid}>
                                                { &t.name }
                                            </option>
                                        }
                                    }) }
                                </select>
                            </div>
                        </IfFeature>
                    </div>

                    if let Some(img) = existing_image {
                        <div class="form-group">
                            <img src={format!("/{img}")} alt="Current cover" style="max-width: 120px; border-radius: 6px; display: block; margin-bottom: 0.5rem;" />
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

                    <DatumEditor drafts={drafts.clone()} />

                    <div class="form-actions">
                        <button
                            type="submit"
                            class="btn btn-primary"
                            disabled={*submitting}
                            data-testid="collection-submit"
                        >
                            { if *submitting { "Saving..." } else { "Save Collection" } }
                        </button>
                        <Link<Route> to={Route::Collections} classes="btn btn-secondary">
                            {"Cancel"}
                        </Link<Route>>
                    </div>
                </form>
            </div>
        </>
    }
}
