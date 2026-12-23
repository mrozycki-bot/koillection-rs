use koillection_shared::{
    collection_iri, extract_id_from_iri, template_iri, CollectionCreateRequest, CollectionDto,
    CollectionUpdateRequest, ScrapeResultDto, TemplateDto,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::datum_editor::{sync_entity_data, DatumEditor, DraftDatum};
use crate::components::layout::AppLayout;
use crate::components::scrape_panel::ScrapePanel;
use crate::logic::display_settings::{changed_mode_patch, DEFAULT_DISPLAY_MODE};
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct CollectionFormProps {
    #[prop_or_default]
    pub id: Option<String>,
}

#[function_component(CollectionFormPage)]
pub fn collection_form_page(props: &CollectionFormProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let is_edit = props.id.is_some();

    let title = use_state(String::new);
    let parent_id = use_state(String::new);
    let visibility = use_state(|| "public".to_string());
    let display_mode = use_state(|| DEFAULT_DISPLAY_MODE.to_string());
    let saved_display_mode = use_state(|| DEFAULT_DISPLAY_MODE.to_string());
    let color = use_state(String::new);
    let default_template_id = use_state(String::new);
    let existing_image = use_state(|| None::<String>);
    let delete_image = use_state(|| false);
    let selected_file = use_state(|| None::<File>);
    let all_collections = use_state(Vec::<CollectionDto>::new);
    let all_templates = use_state(Vec::<TemplateDto>::new);
    let drafts = use_state(Vec::<DraftDatum>::new);
    let original_datum_ids = use_state(Vec::<String>::new);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    {
        let id = props.id.clone();
        let title = title.clone();
        let parent_id = parent_id.clone();
        let visibility = visibility.clone();
        let display_mode = display_mode.clone();
        let saved_display_mode = saved_display_mode.clone();
        let color = color.clone();
        let default_template_id = default_template_id.clone();
        let existing_image = existing_image.clone();
        let all_collections = all_collections.clone();
        let all_templates = all_templates.clone();
        let drafts = drafts.clone();
        let original_datum_ids = original_datum_ids.clone();
        let error = error.clone();

        use_effect_with(id, move |edit_id| {
            let edit_id = edit_id.clone();
            spawn_local(async move {
                if let Ok(list) = api::fetch_all_collections().await {
                    all_collections.set(list);
                }
                if let Ok(tpls) = api::fetch_templates().await {
                    all_templates.set(tpls);
                }
                if let Some(ref cid) = edit_id {
                    match api::fetch_collection(cid).await {
                        Ok(col) => {
                            title.set(col.title);
                            parent_id.set(
                                col.parent
                                    .as_deref()
                                    .map(extract_id_from_iri)
                                    .unwrap_or("")
                                    .to_string(),
                            );
                            visibility.set(col.visibility);
                            saved_display_mode
                                .set(col.items_display_configuration.display_mode.clone());
                            display_mode.set(col.items_display_configuration.display_mode);
                            color.set(col.color);
                            default_template_id.set(
                                col.items_default_template
                                    .as_deref()
                                    .map(extract_id_from_iri)
                                    .unwrap_or("")
                                    .to_string(),
                            );
                            existing_image.set(col.image);
                            if let Ok(existing_data) = api::fetch_collection_data(cid).await {
                                original_datum_ids
                                    .set(existing_data.iter().map(|d| d.id.clone()).collect());
                                drafts
                                    .set(existing_data.iter().map(DraftDatum::from_dto).collect());
                            }
                        }
                        Err(err) => error.set(Some(err)),
                    }
                }
            });
            || ()
        });
    }

    let on_submit = {
        let edit_id = props.id.clone();
        let title = title.clone();
        let parent_id = parent_id.clone();
        let visibility = visibility.clone();
        let display_mode = display_mode.clone();
        let saved_display_mode = saved_display_mode.clone();
        let color = color.clone();
        let default_template_id = default_template_id.clone();
        let delete_image = delete_image.clone();
        let selected_file = selected_file.clone();
        let drafts = drafts.clone();
        let original_datum_ids = original_datum_ids.clone();
        let submitting = submitting.clone();
        let error = error.clone();
        let navigator = navigator.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let edit_id = edit_id.clone();
            let title_val = (*title).clone();
            let parent_val = (*parent_id).clone();
            let vis_val = (*visibility).clone();
            let items_config = changed_mode_patch(&saved_display_mode, &display_mode);
            let color_val = (*color).clone();
            let tpl_val = (*default_template_id).clone();
            let del_img = *delete_image;
            let file_opt = (*selected_file).clone();
            let draft_list = (*drafts).clone();
            let orig_ids = (*original_datum_ids).clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();

            spawn_local(async move {
                let result = if let Some(cid) = edit_id {
                    let req = CollectionUpdateRequest {
                        title: Some(title_val),
                        parent: Some(if parent_val.is_empty() {
                            None
                        } else {
                            Some(collection_iri(&parent_val))
                        }),
                        items_default_template: Some(if tpl_val.is_empty() {
                            None
                        } else {
                            Some(template_iri(&tpl_val))
                        }),
                        color: if color_val.trim().is_empty() {
                            None
                        } else {
                            Some(color_val)
                        },
                        visibility: Some(vis_val),
                        delete_image: if del_img { Some(true) } else { None },
                        children_display_configuration: None,
                        items_display_configuration: items_config,
                    };
                    api::update_collection(&cid, &req).await
                } else {
                    let req = CollectionCreateRequest {
                        title: title_val,
                        parent: if parent_val.is_empty() {
                            None
                        } else {
                            Some(collection_iri(&parent_val))
                        },
                        items_default_template: if tpl_val.is_empty() {
                            None
                        } else {
                            Some(template_iri(&tpl_val))
                        },
                        color: if color_val.trim().is_empty() {
                            None
                        } else {
                            Some(color_val)
                        },
                        visibility: Some(vis_val),
                        children_display_configuration: None,
                        items_display_configuration: items_config,
                    };
                    api::create_collection(&req).await
                };

                match result {
                    Ok(saved) => {
                        if let Some(ref f) = file_opt {
                            let _ = api::upload_collection_image(&saved.id, f).await;
                        }
                        if let Err(err) =
                            sync_entity_data(&saved.id, false, &orig_ids, &draft_list).await
                        {
                            error.set(Some(err));
                            submitting.set(false);
                            return;
                        }
                        submitting.set(false);
                        navigator.push(&Route::CollectionDetail { id: saved.id });
                    }
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let heading = if is_edit {
        "Edit Collection"
    } else {
        "Add Collection"
    };

    let on_scraped = {
        let title = title.clone();
        let drafts = drafts.clone();
        Callback::from(move |res: ScrapeResultDto| {
            if let Some(scraped_name) = res.name.filter(|s| !s.trim().is_empty()) {
                title.set(scraped_name);
            }
            if !res.data.is_empty() {
                let mut next = (*drafts).clone();
                for d in res.data {
                    let val = if d.datum_type == "list" {
                        d.value
                            .as_deref()
                            .and_then(|v| serde_json::from_str::<Vec<String>>(v).ok())
                            .map(|arr| arr.join(", "))
                            .unwrap_or_else(|| d.value.unwrap_or_default())
                    } else {
                        d.value.unwrap_or_default()
                    };
                    if let Some(existing) = next
                        .iter_mut()
                        .find(|row| row.label.eq_ignore_ascii_case(&d.label))
                    {
                        existing.value = val;
                    } else {
                        let mut draft = DraftDatum::new_empty(&d.datum_type);
                        draft.label = d.label;
                        draft.value = val;
                        next.push(draft);
                    }
                }
                drafts.set(next);
            }
        })
    };

    html! {
        <AppLayout title={heading}>
            <ScrapePanel scraper_type="collection" {on_scraped} />
            <div class="card">
                <h2>{ heading }</h2>
                if let Some(ref err) = *error {
                    <div class="alert-error" data-testid="collection-form-error">{ err }</div>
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
                                    Callback::from(move |e: Event| {
                                        let sel: HtmlSelectElement = e.target_unchecked_into();
                                        parent_id.set(sel.value());
                                    })
                                }}
                            >
                                <option value="" selected={parent_id.is_empty()}>{"None (root)"}</option>
                                { for all_collections.iter().filter(|c| props.id.as_deref() != Some(c.id.as_str())).map(|c| {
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
                                value={(*visibility).clone()}
                                onchange={{
                                    let visibility = visibility.clone();
                                    Callback::from(move |e: Event| {
                                        let sel: HtmlSelectElement = e.target_unchecked_into();
                                        visibility.set(sel.value());
                                    })
                                }}
                            >
                                <option value="public" selected={*visibility == "public"}>{"Public"}</option>
                                <option value="internal" selected={*visibility == "internal"}>{"Internal"}</option>
                                <option value="private" selected={*visibility == "private"}>{"Private"}</option>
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
                                    let selected_file = selected_file.clone();
                                    Callback::from(move |e: Event| {
                                        let input: HtmlInputElement = e.target_unchecked_into();
                                        let file = input.files().and_then(|fl| fl.get(0));
                                        selected_file.set(file);
                                    })
                                }}
                            />
                        </div>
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
                                { for all_templates.iter().map(|t| {
                                    let tid = t.id.clone();
                                    html! {
                                        <option value={tid.clone()} selected={*default_template_id == tid}>
                                            { &t.name }
                                        </option>
                                    }
                                }) }
                            </select>
                        </div>
                    </div>

                    if let Some(ref img) = *existing_image {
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

                    <DatumEditor
                        drafts={(*drafts).clone()}
                        on_change={{
                            let drafts = drafts.clone();
                            Callback::from(move |next| drafts.set(next))
                        }}
                    />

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
        </AppLayout>
    }
}
