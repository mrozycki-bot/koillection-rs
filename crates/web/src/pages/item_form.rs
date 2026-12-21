use koillection_shared::{
    collection_iri, extract_id_from_iri, CollectionDto, ItemCreateRequest, ItemUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::datum_editor::{sync_entity_data, DatumEditor, DraftDatum};
use crate::components::layout::AppLayout;
use crate::router::Route;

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
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();

            spawn_local(async move {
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

    html! {
        <AppLayout title={heading}>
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
