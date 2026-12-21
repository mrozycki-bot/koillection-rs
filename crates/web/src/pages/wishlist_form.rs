use koillection_shared::{
    extract_id_from_iri, wishlist_iri, WishlistCreateRequest, WishlistDto, WishlistUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::layout::AppLayout;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct WishlistFormProps {
    #[prop_or_default]
    pub id: Option<String>,
}

#[function_component(WishlistFormPage)]
pub fn wishlist_form_page(props: &WishlistFormProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let is_edit = props.id.is_some();

    let name = use_state(String::new);
    let parent_id = use_state(String::new);
    let visibility = use_state(|| "public".to_string());
    let color = use_state(String::new);
    let existing_image = use_state(|| None::<String>);
    let delete_image = use_state(|| false);
    let selected_file = use_state(|| None::<File>);
    let all_wishlists = use_state(Vec::<WishlistDto>::new);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    {
        let id = props.id.clone();
        let name = name.clone();
        let parent_id = parent_id.clone();
        let visibility = visibility.clone();
        let color = color.clone();
        let existing_image = existing_image.clone();
        let all_wishlists = all_wishlists.clone();
        let error = error.clone();

        use_effect_with(id, move |edit_id| {
            let edit_id = edit_id.clone();
            spawn_local(async move {
                if let Ok(list) = api::fetch_all_wishlists().await {
                    all_wishlists.set(list);
                }
                if let Some(ref wid) = edit_id {
                    match api::fetch_wishlist(wid).await {
                        Ok(wl) => {
                            name.set(wl.name);
                            parent_id.set(
                                wl.parent
                                    .as_deref()
                                    .map(extract_id_from_iri)
                                    .unwrap_or("")
                                    .to_string(),
                            );
                            visibility.set(wl.visibility);
                            color.set(wl.color);
                            existing_image.set(wl.image);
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
        let name = name.clone();
        let parent_id = parent_id.clone();
        let visibility = visibility.clone();
        let color = color.clone();
        let delete_image = delete_image.clone();
        let selected_file = selected_file.clone();
        let submitting = submitting.clone();
        let error = error.clone();
        let navigator = navigator.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let edit_id = edit_id.clone();
            let name_val = (*name).clone();
            let parent_val = (*parent_id).clone();
            let vis_val = (*visibility).clone();
            let color_val = (*color).clone();
            let del_img = *delete_image;
            let file_opt = (*selected_file).clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();

            spawn_local(async move {
                let result = if let Some(wid) = edit_id {
                    let req = WishlistUpdateRequest {
                        name: Some(name_val),
                        parent: Some(if parent_val.is_empty() {
                            None
                        } else {
                            Some(wishlist_iri(&parent_val))
                        }),
                        color: if color_val.trim().is_empty() {
                            None
                        } else {
                            Some(color_val)
                        },
                        visibility: Some(vis_val),
                        delete_image: if del_img { Some(true) } else { None },
                    };
                    api::update_wishlist(&wid, &req).await
                } else {
                    let req = WishlistCreateRequest {
                        name: name_val,
                        parent: if parent_val.is_empty() {
                            None
                        } else {
                            Some(wishlist_iri(&parent_val))
                        },
                        color: if color_val.trim().is_empty() {
                            None
                        } else {
                            Some(color_val)
                        },
                        visibility: Some(vis_val),
                    };
                    api::create_wishlist(&req).await
                };

                match result {
                    Ok(saved) => {
                        if let Some(ref f) = file_opt {
                            let _ = api::upload_wishlist_image(&saved.id, f).await;
                        }
                        navigator.push(&Route::WishlistDetail { id: saved.id });
                    }
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let page_title = if is_edit {
        "Edit Wishlist"
    } else {
        "Add Wishlist"
    };

    html! {
        <AppLayout title={page_title}>
            <div class="form-container">
                <h2>{ page_title }</h2>

                if let Some(ref err) = *error {
                    <div class="alert-error" data-testid="wishlist-form-error">{ err }</div>
                }

                <form onsubmit={on_submit} data-testid="wishlist-form">
                    <div class="form-group">
                        <label for="wishlist-name">{"Name"}</label>
                        <input
                            id="wishlist-name"
                            type="text"
                            required=true
                            data-testid="wishlist-name-input"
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

                    <div class="form-group">
                        <label for="wishlist-parent">{"Parent Wishlist"}</label>
                        <select
                            id="wishlist-parent"
                            data-testid="wishlist-parent-select"
                            value={(*parent_id).clone()}
                            onchange={{
                                let parent_id = parent_id.clone();
                                Callback::from(move |e: Event| {
                                    let sel: HtmlSelectElement = e.target_unchecked_into();
                                    parent_id.set(sel.value());
                                })
                            }}
                        >
                            <option value="" selected={parent_id.is_empty()}>{"(None — Root)"}</option>
                            { for all_wishlists.iter().filter(|w| props.id.as_deref() != Some(w.id.as_str())).map(|w| {
                                html! {
                                    <option value={w.id.clone()} selected={*parent_id == w.id}>
                                        { &w.name }
                                    </option>
                                }
                            }) }
                        </select>
                    </div>

                    <div class="form-group">
                        <label for="wishlist-visibility">{"Visibility"}</label>
                        <select
                            id="wishlist-visibility"
                            data-testid="wishlist-visibility-select"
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
                        <label for="wishlist-color">{"Color (6-char hex, optional)"}</label>
                        <input
                            id="wishlist-color"
                            type="text"
                            placeholder="e.g. 3366ff"
                            data-testid="wishlist-color-input"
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
                        <label for="wishlist-image">{"Cover Image"}</label>
                        if let Some(ref img) = *existing_image {
                            <div class="existing-image-preview">
                                <img src={format!("/{img}")} alt="Current cover" class="thumb-preview" />
                                <label class="checkbox-inline">
                                    <input
                                        type="checkbox"
                                        checked={*delete_image}
                                        data-testid="wishlist-delete-image"
                                        onchange={{
                                            let delete_image = delete_image.clone();
                                            Callback::from(move |e: Event| {
                                                let input: HtmlInputElement = e.target_unchecked_into();
                                                delete_image.set(input.checked());
                                            })
                                        }}
                                    />
                                    {" Delete current image"}
                                </label>
                            </div>
                        }
                        <input
                            id="wishlist-image"
                            type="file"
                            accept="image/png,image/jpeg,image/webp,image/avif"
                            data-testid="wishlist-image-input"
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

                    <div class="form-actions">
                        <button
                            type="submit"
                            class="btn btn-primary"
                            disabled={*submitting}
                            data-testid="wishlist-submit"
                        >
                            { if *submitting { "Saving..." } else { "Save Wishlist" } }
                        </button>
                        <Link<Route> to={Route::Wishlists} classes="btn btn-secondary">
                            {"Cancel"}
                        </Link<Route>>
                    </div>
                </form>
            </div>
        </AppLayout>
    }
}
