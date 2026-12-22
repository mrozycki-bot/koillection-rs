use koillection_shared::{
    collection_iri, extract_id_from_iri, item_iri, tag_iri, CollectionDto, ItemAutocompleteItem,
    ItemCreateRequest, ItemUpdateRequest, ScrapeResultDto, TagAutocompleteItem, TagCreateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement, KeyboardEvent};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::datum_editor::{sync_entity_data, DatumEditor, DraftDatum};
use crate::components::layout::AppLayout;
use crate::components::scrape_panel::ScrapePanel;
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

#[function_component(ItemFormPage)]
pub fn item_form_page(props: &ItemFormProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let is_edit = props.item_id.is_some();

    let name = use_state(String::new);
    let quantity = use_state(|| "1".to_string());
    let description = use_state(String::new);
    let collection_id = use_state(|| props.default_collection_id.clone().unwrap_or_default());
    let visibility = use_state(|| "public".to_string());
    let existing_image = use_state(|| None::<String>);
    let delete_image = use_state(|| false);
    let selected_file = use_state(|| None::<File>);
    let all_collections = use_state(Vec::<CollectionDto>::new);
    let drafts = use_state(Vec::<DraftDatum>::new);
    let original_datum_ids = use_state(Vec::<String>::new);
    let selected_tags = use_state(Vec::<SelectedTag>::new);
    let tag_query = use_state(String::new);
    let tag_suggestions = use_state(Vec::<TagAutocompleteItem>::new);
    let selected_related = use_state(Vec::<SelectedRelatedItem>::new);
    let related_query = use_state(String::new);
    let related_suggestions = use_state(Vec::<ItemAutocompleteItem>::new);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    {
        let item_id = props.item_id.clone();
        let default_col_id = props.default_collection_id.clone();
        let name = name.clone();
        let quantity = quantity.clone();
        let description = description.clone();
        let collection_id = collection_id.clone();
        let visibility = visibility.clone();
        let existing_image = existing_image.clone();
        let all_collections = all_collections.clone();
        let drafts = drafts.clone();
        let original_datum_ids = original_datum_ids.clone();
        let selected_tags = selected_tags.clone();
        let selected_related = selected_related.clone();
        let error = error.clone();

        use_effect_with((item_id, default_col_id), move |(edit_id, def_col)| {
            let edit_id = edit_id.clone();
            let def_col = def_col.clone();
            spawn_local(async move {
                if let Ok(list) = api::fetch_all_collections().await {
                    all_collections.set(list);
                }

                if let Some(ref iid) = edit_id {
                    match api::fetch_item(iid).await {
                        Ok(item) => {
                            name.set(item.name);
                            quantity.set(item.quantity.to_string());
                            description.set(item.description.unwrap_or_default());
                            collection_id.set(extract_id_from_iri(&item.collection).to_string());
                            visibility.set(item.visibility);
                            existing_image.set(item.image);
                            if let Ok(existing_data) = api::fetch_item_data(iid).await {
                                original_datum_ids
                                    .set(existing_data.iter().map(|d| d.id.clone()).collect());
                                drafts
                                    .set(existing_data.iter().map(DraftDatum::from_dto).collect());
                            }
                            if let Ok(existing_tags) = api::fetch_item_tags(iid).await {
                                selected_tags.set(
                                    existing_tags
                                        .into_iter()
                                        .map(|t| SelectedTag {
                                            id: Some(t.id),
                                            label: t.label,
                                        })
                                        .collect(),
                                );
                            }
                            if let Ok(existing_rel) = api::fetch_item_related_items(iid).await {
                                selected_related.set(
                                    existing_rel
                                        .into_iter()
                                        .map(|r| SelectedRelatedItem {
                                            id: r.id,
                                            name: r.name,
                                        })
                                        .collect(),
                                );
                            }
                        }
                        Err(err) => error.set(Some(err)),
                    }
                } else if let Some(ref cid) = def_col {
                    collection_id.set(cid.clone());
                    if let Ok(res) = api::fetch_guess_item_name(cid).await {
                        if let Some(suggested) = res.suggestion {
                            name.set(suggested);
                        }
                    }
                    // Auto-load collection's itemsDefaultTemplate fields if configured
                    if let Ok(col) = api::fetch_collection(cid).await {
                        if let Some(ref tpl_iri) = col.items_default_template {
                            let tid = extract_id_from_iri(tpl_iri);
                            if let Ok(fields) = api::fetch_template_fields(tid).await {
                                let prefilled: Vec<DraftDatum> = fields
                                    .into_iter()
                                    .map(|f| {
                                        let mut d = DraftDatum::new_empty(&f.field_type);
                                        d.label = f.name;
                                        d.visibility = f.visibility;
                                        d.choice_list_id = f
                                            .choice_list
                                            .as_deref()
                                            .map(extract_id_from_iri)
                                            .unwrap_or("")
                                            .to_string();
                                        d
                                    })
                                    .collect();
                                drafts.set(prefilled);
                            }
                        }
                    }
                }
            });
            || ()
        });
    }

    let on_submit = {
        let edit_id = props.item_id.clone();
        let name = name.clone();
        let quantity = quantity.clone();
        let description = description.clone();
        let collection_id = collection_id.clone();
        let visibility = visibility.clone();
        let delete_image = delete_image.clone();
        let selected_file = selected_file.clone();
        let drafts = drafts.clone();
        let original_datum_ids = original_datum_ids.clone();
        let selected_tags = selected_tags.clone();
        let selected_related = selected_related.clone();
        let submitting = submitting.clone();
        let error = error.clone();
        let navigator = navigator.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let edit_id = edit_id.clone();
            let name_val = (*name).clone();
            let qty_val = quantity.parse::<i32>().unwrap_or(1).max(1);
            let desc_val = (*description).clone();
            let col_val = (*collection_id).clone();
            let vis_val = (*visibility).clone();
            let del_img = *delete_image;
            let file_opt = (*selected_file).clone();
            let draft_list = (*drafts).clone();
            let orig_ids = (*original_datum_ids).clone();
            let tag_list = (*selected_tags).clone();
            let related_list = (*selected_related).clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();

            spawn_local(async move {
                // Ensure any newly typed tags without an ID are created first
                let mut resolved_tag_iris: Vec<String> = Vec::with_capacity(tag_list.len());
                for t in tag_list {
                    if let Some(tid) = t.id {
                        resolved_tag_iris.push(tag_iri(&tid));
                    } else {
                        let req = TagCreateRequest {
                            label: t.label,
                            description: None,
                            category: None,
                            visibility: Some("public".to_string()),
                        };
                        match api::create_tag(&req).await {
                            Ok(created) => resolved_tag_iris.push(tag_iri(&created.id)),
                            Err(err) => {
                                error.set(Some(err));
                                submitting.set(false);
                                return;
                            }
                        }
                    }
                }

                let resolved_related_iris: Vec<String> =
                    related_list.into_iter().map(|r| item_iri(&r.id)).collect();

                let result = if let Some(iid) = edit_id {
                    let req = ItemUpdateRequest {
                        name: Some(name_val),
                        quantity: Some(qty_val),
                        description: Some(if desc_val.is_empty() {
                            None
                        } else {
                            Some(desc_val)
                        }),
                        collection: if col_val.is_empty() {
                            None
                        } else {
                            Some(collection_iri(&col_val))
                        },
                        visibility: Some(vis_val),
                        delete_image: if del_img { Some(true) } else { None },
                        tags: Some(resolved_tag_iris),
                        related_items: Some(resolved_related_iris),
                    };
                    api::update_item(&iid, &req).await
                } else {
                    let req = ItemCreateRequest {
                        name: name_val,
                        quantity: Some(qty_val),
                        description: if desc_val.is_empty() {
                            None
                        } else {
                            Some(desc_val)
                        },
                        collection: collection_iri(&col_val),
                        visibility: Some(vis_val),
                        tags: if resolved_tag_iris.is_empty() {
                            None
                        } else {
                            Some(resolved_tag_iris)
                        },
                        related_items: if resolved_related_iris.is_empty() {
                            None
                        } else {
                            Some(resolved_related_iris)
                        },
                    };
                    api::create_item(&req).await
                };

                match result {
                    Ok(saved) => {
                        if let Some(ref f) = file_opt {
                            let _ = api::upload_item_image(&saved.id, f).await;
                        }
                        if let Err(err) =
                            sync_entity_data(&saved.id, true, &orig_ids, &draft_list).await
                        {
                            error.set(Some(err));
                            submitting.set(false);
                            return;
                        }
                        submitting.set(false);
                        navigator.push(&Route::ItemDetail { id: saved.id });
                    }
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let heading = if is_edit { "Edit Item" } else { "Add Item" };
    let cancel_route = if !collection_id.is_empty() {
        Route::CollectionDetail {
            id: (*collection_id).clone(),
        }
    } else {
        Route::Collections
    };

    let on_scraped = {
        let name = name.clone();
        let drafts = drafts.clone();
        Callback::from(move |res: ScrapeResultDto| {
            if let Some(scraped_name) = res.name.filter(|s| !s.trim().is_empty()) {
                name.set(scraped_name);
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
            <ScrapePanel scraper_type="item" {on_scraped} />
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
                                    Callback::from(move |e: Event| {
                                        let sel: HtmlSelectElement = e.target_unchecked_into();
                                        collection_id.set(sel.value());
                                    })
                                }}
                            >
                                <option value="" disabled=true selected={collection_id.is_empty()}>{"Select a collection"}</option>
                                { for all_collections.iter().map(|c| {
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
                                let selected_file = selected_file.clone();
                                Callback::from(move |e: Event| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    let file = input.files().and_then(|fl| fl.get(0));
                                    selected_file.set(file);
                                })
                            }}
                        />
                    </div>

                    if let Some(ref img) = *existing_image {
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
                                    let tag_query = tag_query.clone();
                                    let selected_tags = selected_tags.clone();
                                    let tag_suggestions = tag_suggestions.clone();
                                    Callback::from(move |e: KeyboardEvent| {
                                        if e.key() == "Enter" {
                                            e.prevent_default();
                                            let trimmed = tag_query.trim().to_string();
                                            if !trimmed.is_empty() {
                                                let mut next = (*selected_tags).clone();
                                                if !next.iter().any(|t| t.label.eq_ignore_ascii_case(&trimmed)) {
                                                    next.push(SelectedTag { id: None, label: trimmed });
                                                    selected_tags.set(next);
                                                }
                                            }
                                            tag_query.set(String::new());
                                            tag_suggestions.set(Vec::new());
                                        }
                                    })
                                }}
                            />
                            <button
                                type="button"
                                class="btn btn-secondary"
                                data-testid="item-tags-add-btn"
                                onclick={{
                                    let tag_query = tag_query.clone();
                                    let selected_tags = selected_tags.clone();
                                    let tag_suggestions = tag_suggestions.clone();
                                    Callback::from(move |_| {
                                        let trimmed = tag_query.trim().to_string();
                                        if !trimmed.is_empty() {
                                            let mut next = (*selected_tags).clone();
                                            if !next.iter().any(|t| t.label.eq_ignore_ascii_case(&trimmed)) {
                                                next.push(SelectedTag { id: None, label: trimmed });
                                                selected_tags.set(next);
                                            }
                                        }
                                        tag_query.set(String::new());
                                        tag_suggestions.set(Vec::new());
                                    })
                                }}
                            >
                                {"Add"}
                            </button>
                        </div>
                        if !tag_suggestions.is_empty() {
                            <div style="display:flex;flex-wrap:wrap;gap:0.25rem;margin-top:0.35rem;" data-testid="item-tag-suggestions">
                                { for tag_suggestions.iter().map(|s| {
                                    let sid = s.id.clone();
                                    let slabel = s.label.clone();
                                    let selected_tags = selected_tags.clone();
                                    let tag_query = tag_query.clone();
                                    let tag_suggestions = tag_suggestions.clone();
                                    html! {
                                        <button
                                            type="button"
                                            class="btn btn-secondary btn-sm"
                                            onclick={Callback::from(move |_| {
                                                let mut next = (*selected_tags).clone();
                                                if !next.iter().any(|t| t.id.as_deref() == Some(&sid) || t.label.eq_ignore_ascii_case(&slabel)) {
                                                    next.push(SelectedTag { id: Some(sid.clone()), label: slabel.clone() });
                                                    selected_tags.set(next);
                                                }
                                                tag_query.set(String::new());
                                                tag_suggestions.set(Vec::new());
                                            })}
                                        >
                                            { &s.label }
                                        </button>
                                    }
                                }) }
                            </div>
                        }
                        if !selected_tags.is_empty() {
                            <div style="display:flex;flex-wrap:wrap;gap:0.4rem;margin-top:0.5rem;" data-testid="item-selected-tags">
                                { for selected_tags.iter().enumerate().map(|(idx, t)| {
                                    let selected_tags = selected_tags.clone();
                                    html! {
                                        <span class="badge" style="display:inline-flex;align-items:center;gap:0.3rem;">
                                            { &t.label }
                                            <button
                                                type="button"
                                                style="background:none;border:none;cursor:pointer;font-weight:bold;padding:0;"
                                                onclick={Callback::from(move |_| {
                                                    let mut next = (*selected_tags).clone();
                                                    if idx < next.len() {
                                                        next.remove(idx);
                                                        selected_tags.set(next);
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
                                let self_id = props.item_id.clone();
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
                        drafts={(*drafts).clone()}
                        on_change={{
                            let drafts = drafts.clone();
                            Callback::from(move |next| drafts.set(next))
                        }}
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
        </AppLayout>
    }
}
