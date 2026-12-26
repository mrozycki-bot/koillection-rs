use koillection_shared::{
    collection_iri, extract_id_from_iri, template_iri, BreadcrumbItem, CollectionCreateRequest,
    CollectionDto, CollectionUpdateRequest, Feature, ScrapeResultDto, TemplateDto,
};
use serde::{Deserialize, Serialize};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::AuthContext;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::datum_editor::{
    apply_scraped, save_drafts, DataOwner, DatumEditor, DraftList,
};
use crate::components::drop_area::{DropArea, IMAGE_FORMATS, IMAGE_TYPES};
use crate::components::features::IfFeature;
use crate::components::field::{visibility_options, Checkbox, SaveBar, SelectField, TextField};
use crate::components::form::{Form, SaveError};
use crate::components::form_state::{
    image_error, list_or_warning, unlisted_option, use_edited, use_load, use_page_open,
    view_warnings, UNLISTED_ENTRY,
};
use crate::components::layout::AppLayout;
use crate::components::page_head::PageHead;
use crate::components::scrape_panel::ScrapePanel;
use crate::components::scraped_image::{view_scraped_image, UploadChoice};
use crate::logic::changes::{
    changed, changed_color, changed_link, changed_source, link, linked_id, non_blank,
};
use crate::logic::display_settings::{changed_mode_patch, DEFAULT_DISPLAY_MODE};
use crate::logic::new_visibility::NewVisibility;
use crate::navigation::{entry_crumbs, Crumb};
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
    /// The pages above the form.
    trail: Vec<BreadcrumbItem>,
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
    // Without the names, there is still the link to all collections
    if let Some(opened) = data.saved.as_ref().or(data.parent.as_ref()) {
        if let Ok(trail) = api::fetch_collection_breadcrumbs(&opened.id).await {
            data.trail = trail;
        }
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
        "Edit collection"
    } else {
        "Add collection"
    };

    let crumbs = entry_crumbs(
        Crumb::page("nav.collections", Route::Collections),
        loader.ready().map_or(&[][..], |data| &data.trail),
        None,
        |id| Route::CollectionDetail { id },
    );

    html! {
        <AppLayout {title} {crumbs}>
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

        Callback::from(move |()| {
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
        "Edit collection"
    } else {
        "Add collection"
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

    let on_parent = {
        let parent_id = parent_id.clone();
        let collections = data.collections.clone();
        let visibility = visibility.clone();
        let is_new = saved.is_none();
        Callback::from(move |id: String| {
            if is_new {
                let parent = collections.iter().find(|c| c.id == id);
                let parent = parent.map_or("public", |c| &c.visibility).to_string();
                visibility.edit(move |v| v.follow(&parent));
            }
            parent_id.set(id);
        })
    };
    // Back to where the form was opened
    let cancel_id = saved_id.or(default_parent.map(|parent| parent.id.as_str()));
    let cancel_route = cancel_id.map_or(Route::Collections, |id| Route::CollectionDetail {
        id: id.to_string(),
    });

    html! {
        <>
            <PageHead title={heading} />
            <IfFeature feature={Feature::Scraping}>
                <ScrapePanel
                    scraper_type="collection"
                    editing={data.saved.is_some()}
                    {on_scraped}
                    scraped_from_url={source_address}
                />
            </IfFeature>
            { view_warnings(&data.warnings) }
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="collection-form-error" />
            }
            <Form onsubmit={on_submit} test_id="collection-form">
                <TextField
                    id="collection-title"
                    label="Title"
                    required=true
                    value={(*title).clone()}
                    oninput={Callback::from(move |text| title.set(text))}
                    test_id="collection-title-input"
                />
                <DropArea
                    id="collection-image"
                    label="Cover"
                    accept={IMAGE_TYPES}
                    formats={IMAGE_FORMATS}
                    current={existing_image.map(|image| format!("/{image}"))}
                    onfile={{
                        let image = image.clone();
                        Callback::from(move |file| image.edit(move |image| image.choose(file)))
                    }}
                    test_id="collection-image-input"
                >
                    { view_scraped_image(&image, "collection-scraped-image", {
                        let image = image.clone();
                        Callback::from(move |()| image.edit(|image| image.set_scraped(None)))
                    }) }
                    if existing_image.is_some() {
                        <Checkbox
                            label="Delete current image"
                            checked={*delete_image}
                            onchange={Callback::from(move |on| delete_image.set(on))}
                            test_id="collection-delete-image"
                        />
                    }
                </DropArea>
                <div class="g2">
                    <SelectField
                        id="collection-parent"
                        label="Inside"
                        value={(*parent_id).clone()}
                        onchange={on_parent}
                        test_id="collection-parent-select"
                    >
                        <option value="" selected={parent_id.is_empty()}>{"No parent collection"}</option>
                        { unlisted_option(
                            parent_id.as_str(),
                            data.collections.iter().map(|c| c.id.as_str()),
                            UNLISTED_ENTRY,
                        ) }
                        { for data.collections.iter().filter(|c| saved_id != Some(c.id.as_str())).map(|c| {
                            html! {
                                <option value={c.id.clone()} selected={*parent_id == c.id}>
                                    { &c.title }
                                </option>
                            }
                        }) }
                    </SelectField>
                    <SelectField
                        id="collection-visibility"
                        label="Visibility"
                        value={visibility.get().to_string()}
                        onchange={{
                            let visibility = visibility.clone();
                            Callback::from(move |chosen| visibility.edit(move |v| v.choose(chosen)))
                        }}
                        test_id="collection-visibility-select"
                    >
                        { visibility_options(visibility.get()) }
                    </SelectField>
                    <TextField
                        id="collection-color"
                        label="Color"
                        optional=true
                        placeholder="3366ff"
                        help="Six digits from 0 to f, for example 3366ff. It is behind the first letter while there is no cover."
                        value={(*color).clone()}
                        oninput={Callback::from(move |text| color.set(text))}
                        test_id="collection-color-input"
                    />
                    <SelectField
                        id="collection-display-mode"
                        label="Show items as"
                        value={(*display_mode).clone()}
                        onchange={{
                            let display_mode = display_mode.clone();
                            Callback::from(move |mode| display_mode.set(mode))
                        }}
                        test_id="collection-display-mode-select"
                    >
                        <option value="grid" selected={*display_mode == "grid"}>{"Grid"}</option>
                        <option value="list" selected={*display_mode == "list"}>{"List"}</option>
                    </SelectField>
                    <IfFeature feature={Feature::Templates}>
                        <SelectField
                            id="collection-template"
                            label="Template for new items"
                            optional=true
                            value={(*default_template_id).clone()}
                            onchange={{
                                let default_template_id = default_template_id.clone();
                                Callback::from(move |id| default_template_id.set(id))
                            }}
                            test_id="collection-template-select"
                        >
                            <option value="" selected={default_template_id.is_empty()}>{"None"}</option>
                            { unlisted_option(
                                default_template_id.as_str(),
                                data.templates.iter().map(|t| t.id.as_str()),
                                UNLISTED_ENTRY,
                            ) }
                            { for data.templates.iter().map(|t| html! {
                                <option value={t.id.clone()} selected={*default_template_id == t.id}>
                                    { &t.name }
                                </option>
                            }) }
                        </SelectField>
                    </IfFeature>
                </div>

                <DatumEditor title="Fields of the collection" drafts={drafts.clone()} />

                <SaveBar>
                    <Button
                        kind={ButtonKind::Main}
                        submit=true
                        busy={*submitting}
                        test_id="collection-submit"
                    >
                        { if *submitting { "Saving..." } else { "Save collection" } }
                    </Button>
                    <LinkButton to={cancel_route}>{"Cancel"}</LinkButton>
                </SaveBar>
            </Form>
        </>
    }
}
