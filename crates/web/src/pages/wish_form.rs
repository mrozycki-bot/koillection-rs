use koillection_shared::{
    extract_id_from_iri, wishlist_iri, ScrapeResultDto, WishCreateRequest, WishUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::layout::AppLayout;
use crate::components::scrape_panel::ScrapePanel;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct WishFormProps {
    #[prop_or_default]
    pub default_wishlist_id: Option<String>,
    #[prop_or_default]
    pub wish_id: Option<String>,
}

#[function_component(WishFormPage)]
pub fn wish_form_page(props: &WishFormProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let is_edit = props.wish_id.is_some();

    let name = use_state(String::new);
    let wishlist_id = use_state(|| props.default_wishlist_id.clone().unwrap_or_default());
    let price = use_state(String::new);
    let currency = use_state(|| "EUR".to_string());
    let url = use_state(String::new);
    let comment = use_state(String::new);
    let visibility = use_state(|| "public".to_string());
    let existing_image = use_state(|| None::<String>);
    let delete_image = use_state(|| false);
    let selected_file = use_state(|| None::<File>);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    {
        let wish_id = props.wish_id.clone();
        let name = name.clone();
        let wishlist_id = wishlist_id.clone();
        let price = price.clone();
        let currency = currency.clone();
        let url = url.clone();
        let comment = comment.clone();
        let visibility = visibility.clone();
        let existing_image = existing_image.clone();
        let error = error.clone();

        use_effect_with(wish_id, move |edit_id| {
            if let Some(ref wid) = *edit_id {
                let wid = wid.clone();
                spawn_local(async move {
                    match api::fetch_wish(&wid).await {
                        Ok(wish) => {
                            name.set(wish.name);
                            wishlist_id.set(extract_id_from_iri(&wish.wishlist).to_string());
                            price.set(wish.price.unwrap_or_default());
                            currency.set(wish.currency.unwrap_or_default());
                            url.set(wish.url.unwrap_or_default());
                            comment.set(wish.comment.unwrap_or_default());
                            visibility.set(wish.visibility);
                            existing_image.set(wish.image);
                        }
                        Err(err) => error.set(Some(err)),
                    }
                });
            }
            || ()
        });
    }

    let on_submit = {
        let edit_id = props.wish_id.clone();
        let name = name.clone();
        let wishlist_id = wishlist_id.clone();
        let price = price.clone();
        let currency = currency.clone();
        let url = url.clone();
        let comment = comment.clone();
        let visibility = visibility.clone();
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
            let wl_id = (*wishlist_id).clone();
            let price_val = (*price).clone();
            let cur_val = (*currency).clone();
            let url_val = (*url).clone();
            let comment_val = (*comment).clone();
            let vis_val = (*visibility).clone();
            let del_img = *delete_image;
            let file_opt = (*selected_file).clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();

            spawn_local(async move {
                let result = if let Some(wid) = edit_id {
                    let req = WishUpdateRequest {
                        name: Some(name_val),
                        wishlist: Some(wishlist_iri(&wl_id)),
                        price: Some(if price_val.trim().is_empty() {
                            None
                        } else {
                            Some(price_val)
                        }),
                        currency: Some(if cur_val.trim().is_empty() {
                            None
                        } else {
                            Some(cur_val)
                        }),
                        url: Some(if url_val.trim().is_empty() {
                            None
                        } else {
                            Some(url_val)
                        }),
                        comment: Some(if comment_val.trim().is_empty() {
                            None
                        } else {
                            Some(comment_val)
                        }),
                        visibility: Some(vis_val),
                        position: None,
                        delete_image: if del_img { Some(true) } else { None },
                    };
                    api::update_wish(&wid, &req).await
                } else {
                    let req = WishCreateRequest {
                        name: name_val,
                        wishlist: wishlist_iri(&wl_id),
                        price: if price_val.trim().is_empty() {
                            None
                        } else {
                            Some(price_val)
                        },
                        currency: if cur_val.trim().is_empty() {
                            None
                        } else {
                            Some(cur_val)
                        },
                        url: if url_val.trim().is_empty() {
                            None
                        } else {
                            Some(url_val)
                        },
                        comment: if comment_val.trim().is_empty() {
                            None
                        } else {
                            Some(comment_val)
                        },
                        visibility: Some(vis_val),
                        position: None,
                    };
                    api::create_wish(&req).await
                };

                match result {
                    Ok(saved) => {
                        if let Some(ref f) = file_opt {
                            let _ = api::upload_wish_image(&saved.id, f).await;
                        }
                        let target_wl = extract_id_from_iri(&saved.wishlist).to_string();
                        navigator.push(&Route::WishlistDetail { id: target_wl });
                    }
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let page_title = if is_edit { "Edit Wish" } else { "Add Wish" };
    let cancel_route = if wishlist_id.is_empty() {
        Route::Wishlists
    } else {
        Route::WishlistDetail {
            id: (*wishlist_id).clone(),
        }
    };

    let on_scraped = {
        let name = name.clone();
        let price = price.clone();
        let url = url.clone();
        Callback::from(move |res: ScrapeResultDto| {
            if let Some(scraped_name) = res.name.filter(|s| !s.trim().is_empty()) {
                name.set(scraped_name);
            }
            if let Some(scraped_price) = res.price.filter(|s| !s.trim().is_empty()) {
                price.set(scraped_price);
            }
            if let Some(scraped_url) = res.scraped_url.filter(|s| !s.trim().is_empty()) {
                url.set(scraped_url);
            }
        })
    };

    html! {
        <AppLayout title={page_title}>
            <ScrapePanel scraper_type="wish" {on_scraped} />
            <div class="form-container">
                <h2>{ page_title }</h2>

                if let Some(ref err) = *error {
                    <div class="alert-error" data-testid="wish-form-error">{ err }</div>
                }

                <form onsubmit={on_submit} data-testid="wish-form">
                    <div class="form-group">
                        <label for="wish-name">{"Name"}</label>
                        <input
                            id="wish-name"
                            type="text"
                            required=true
                            data-testid="wish-name-input"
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
                            <label for="wish-price">{"Price"}</label>
                            <input
                                id="wish-price"
                                type="text"
                                data-testid="wish-price-input"
                                value={(*price).clone()}
                                oninput={{
                                    let price = price.clone();
                                    Callback::from(move |e: InputEvent| {
                                        let input: HtmlInputElement = e.target_unchecked_into();
                                        price.set(input.value());
                                    })
                                }}
                            />
                        </div>
                        <div class="form-group">
                            <label for="wish-currency">{"Currency"}</label>
                            <input
                                id="wish-currency"
                                type="text"
                                placeholder="EUR"
                                data-testid="wish-currency-input"
                                value={(*currency).clone()}
                                oninput={{
                                    let currency = currency.clone();
                                    Callback::from(move |e: InputEvent| {
                                        let input: HtmlInputElement = e.target_unchecked_into();
                                        currency.set(input.value());
                                    })
                                }}
                            />
                        </div>
                    </div>

                    <div class="form-group">
                        <label for="wish-url">{"URL"}</label>
                        <input
                            id="wish-url"
                            type="url"
                            data-testid="wish-url-input"
                            value={(*url).clone()}
                            oninput={{
                                let url = url.clone();
                                Callback::from(move |e: InputEvent| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    url.set(input.value());
                                })
                            }}
                        />
                    </div>

                    <div class="form-group">
                        <label for="wish-comment">{"Comment"}</label>
                        <textarea
                            id="wish-comment"
                            rows="3"
                            data-testid="wish-comment-input"
                            value={(*comment).clone()}
                            oninput={{
                                let comment = comment.clone();
                                Callback::from(move |e: InputEvent| {
                                    let ta: HtmlTextAreaElement = e.target_unchecked_into();
                                    comment.set(ta.value());
                                })
                            }}
                        />
                    </div>

                    <div class="form-group">
                        <label for="wish-visibility">{"Visibility"}</label>
                        <select
                            id="wish-visibility"
                            data-testid="wish-visibility-select"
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
                        <label for="wish-image">{"Image"}</label>
                        if let Some(ref img) = *existing_image {
                            <div class="existing-image-preview">
                                <img src={format!("/{img}")} alt="Current wish" class="thumb-preview" />
                                <label class="checkbox-inline">
                                    <input
                                        type="checkbox"
                                        checked={*delete_image}
                                        data-testid="wish-delete-image"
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
                            id="wish-image"
                            type="file"
                            accept="image/png,image/jpeg,image/webp,image/avif"
                            data-testid="wish-image-input"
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
                            data-testid="wish-submit"
                        >
                            { if *submitting { "Saving..." } else { "Save Wish" } }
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
