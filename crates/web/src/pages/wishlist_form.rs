use koillection_shared::{wishlist_iri, WishlistCreateRequest, WishlistDto, WishlistUpdateRequest};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::form_state::{
    image_error, list_or_warning, unlisted_option, use_load, use_page_open, view_warnings,
    UNLISTED_ENTRY,
};
use crate::components::layout::AppLayout;
use crate::logic::changes::{changed, changed_color, changed_link, link, linked_id, non_blank};
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct WishlistFormProps {
    #[prop_or_default]
    pub id: Option<String>,
}

/// Everything that the form shows when it opens.
#[derive(Clone, PartialEq, Default)]
struct WishlistFormData {
    saved: Option<WishlistDto>,
    wishlists: Vec<WishlistDto>,
    warnings: Vec<String>,
}

async fn load_form(id: Option<String>) -> Result<WishlistFormData, String> {
    let mut data = WishlistFormData::default();
    if let Some(id) = id {
        data.saved = Some(api::fetch_wishlist(&id).await?);
    }
    data.wishlists = list_or_warning(
        api::fetch_all_wishlists().await,
        "wishlists",
        &mut data.warnings,
    );
    Ok(data)
}

#[function_component(WishlistFormPage)]
pub fn wishlist_form_page(props: &WishlistFormProps) -> Html {
    let loader = {
        let id = props.id.clone();
        use_load(move || load_form(id.clone()))
    };
    let title = if props.id.is_some() {
        "Edit Wishlist"
    } else {
        "Add Wishlist"
    };

    html! {
        <AppLayout {title}>
            { loader.view(|data| html! { <WishlistForm data={(*data).clone()} /> }) }
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct WishlistFormInnerProps {
    data: WishlistFormData,
}

#[function_component(WishlistForm)]
fn wishlist_form(props: &WishlistFormInnerProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let data = &props.data;
    let initial = |get: fn(&WishlistDto) -> &str, default: &str| {
        data.saved.as_ref().map_or(default, get).to_string()
    };

    // What the server has. A new wishlist gets it with the first successful request.
    let saved = use_state(|| data.saved.clone());
    let name = use_state(|| initial(|saved| &saved.name, ""));
    let parent_id = use_state(|| initial(|saved| linked_id(saved.parent.as_deref()), ""));
    let visibility = use_state(|| initial(|saved| &saved.visibility, "public"));
    let color = use_state(|| initial(|saved| &saved.color, ""));
    let delete_image = use_state(|| false);
    let selected_file = use_state(|| None::<File>);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    let on_submit = {
        let saved = saved.clone();
        let name = name.clone();
        let parent_id = parent_id.clone();
        let visibility = visibility.clone();
        let color = color.clone();
        let delete_image = delete_image.clone();
        let selected_file = selected_file.clone();
        let submitting = submitting.clone();
        let error = error.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let saved = saved.clone();
            let name = name.clone();
            let parent_id = parent_id.clone();
            let visibility = visibility.clone();
            let color = color.clone();
            let delete_image = delete_image.clone();
            let selected_file = selected_file.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();

            spawn_local(async move {
                let save = async {
                    let wishlist = if let Some(ref old) = *saved {
                        let req = WishlistUpdateRequest {
                            name: changed(&old.name, &*name),
                            parent: changed_link(old.parent.as_deref(), &parent_id, wishlist_iri),
                            color: changed_color(&old.color, &color),
                            visibility: changed(&old.visibility, &*visibility),
                            // A new image replaces the old one, which stays if the upload fails
                            delete_image: (*delete_image && selected_file.is_none())
                                .then_some(true),
                        };
                        api::update_wishlist(&old.id, &req).await?
                    } else {
                        let req = WishlistCreateRequest {
                            name: (*name).clone(),
                            parent: link(&parent_id, wishlist_iri),
                            color: non_blank(&color),
                            visibility: Some((*visibility).clone()),
                        };
                        api::create_wishlist(&req).await?
                    };
                    let id = wishlist.id.clone();
                    // A retry after a failed upload must not create the wishlist again
                    saved.set(Some(wishlist));
                    if let Some(ref file) = *selected_file {
                        api::upload_wishlist_image(&id, file)
                            .await
                            .map_err(|err| image_error("wishlist", &err))?;
                    }
                    Ok::<_, String>(id)
                };
                match save.await {
                    Ok(id) if page_open.get() => navigator.push(&Route::WishlistDetail { id }),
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
        "Edit Wishlist"
    } else {
        "Add Wishlist"
    };
    let saved_id = saved.as_ref().map(|saved| saved.id.as_str());
    let existing_image = saved.as_ref().and_then(|saved| saved.image.as_ref());

    html! {
        <>
            { view_warnings(&data.warnings) }
            <div class="form-container">
                <h2>{ heading }</h2>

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
                            { unlisted_option(
                                parent_id.as_str(),
                                data.wishlists.iter().map(|entry| entry.id.as_str()),
                                UNLISTED_ENTRY,
                            ) }
                            { for data.wishlists.iter().filter(|w| saved_id != Some(w.id.as_str())).map(|w| {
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
                        if let Some(img) = existing_image {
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
        </>
    }
}
