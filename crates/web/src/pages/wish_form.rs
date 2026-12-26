use koillection_shared::{
    wishlist_iri, Feature, ScrapeResultDto, WishCreateRequest, WishDto, WishUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::features::IfFeature;
use crate::components::form_state::{image_error, use_edited, use_load, use_page_open};
use crate::components::layout::AppLayout;
use crate::components::scrape_panel::ScrapePanel;
use crate::components::scraped_image::{apply_scraped_image, view_scraped_image, UploadChoice};
use crate::components::states::{Message, MessageKind};
use crate::logic::changes::{changed, changed_source, changed_text, linked_id, non_blank};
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
    let loader = {
        let id = props.wish_id.clone();
        let wishlist_id = props.default_wishlist_id.clone().unwrap_or_default();
        use_load(move || {
            let id = id.clone();
            let wishlist_id = wishlist_id.clone();
            async move {
                // A new wish starts with the visibility of its wishlist
                Ok(match id {
                    Some(id) => {
                        let wish = api::fetch_wish(&id).await?;
                        (wish.visibility.clone(), Some(wish))
                    }
                    None => (api::fetch_wishlist(&wishlist_id).await?.visibility, None),
                })
            }
        })
    };
    let title = if props.wish_id.is_some() {
        "Edit Wish"
    } else {
        "Add Wish"
    };

    html! {
        <AppLayout {title}>
            { loader.view(|data| {
                let (visibility, wish) = (*data).clone();
                let wishlist_id = props.default_wishlist_id.clone().unwrap_or_default();
                html! { <WishForm {wish} {wishlist_id} {visibility} /> }
            }) }
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct WishFormInnerProps {
    /// `None` for a new wish.
    wish: Option<WishDto>,
    wishlist_id: String,
    /// The visibility that the form shows at first.
    visibility: String,
}

#[function_component(WishForm)]
fn wish_form(props: &WishFormInnerProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let initial = |get: fn(&WishDto) -> &str, default: &str| {
        props.wish.as_ref().map_or(default, get).to_string()
    };

    // What the server has. A new wish gets it with the first successful request.
    let saved = use_state(|| props.wish.clone());
    let name = use_state(|| initial(|w| &w.name, ""));
    let wishlist_id = use_state(|| initial(|w| linked_id(Some(&w.wishlist)), &props.wishlist_id));
    let price = use_state(|| initial(|w| w.price.as_deref().unwrap_or_default(), ""));
    let currency = use_state(|| initial(|w| w.currency.as_deref().unwrap_or_default(), "EUR"));
    let url = use_state(|| initial(|w| w.url.as_deref().unwrap_or_default(), ""));
    let comment = use_state(|| initial(|w| w.comment.as_deref().unwrap_or_default(), ""));
    let visibility = use_state(|| props.visibility.clone());
    let delete_image = use_state(|| false);
    let image = use_edited(UploadChoice::default);
    // Only what was scraped in this form. The saved address stays without it.
    let scraped_from_url = use_state(|| None::<String>);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    let on_submit = {
        let saved = saved.clone();
        let name = name.clone();
        let wishlist_id = wishlist_id.clone();
        let price = price.clone();
        let currency = currency.clone();
        let url = url.clone();
        let comment = comment.clone();
        let visibility = visibility.clone();
        let delete_image = delete_image.clone();
        let image = image.clone();
        let scraped_from_url = scraped_from_url.clone();
        let submitting = submitting.clone();
        let error = error.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let saved = saved.clone();
            let name = name.clone();
            let wishlist_id = wishlist_id.clone();
            let price = price.clone();
            let currency = currency.clone();
            let url = url.clone();
            let comment = comment.clone();
            let visibility = visibility.clone();
            let delete_image = delete_image.clone();
            let image = image.clone();
            let scraped_from_url = scraped_from_url.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();

            spawn_local(async move {
                let save = async {
                    let wish = if let Some(ref old) = *saved {
                        let req = WishUpdateRequest {
                            name: changed(&old.name, &*name),
                            // The form cannot move a wish to another wishlist
                            wishlist: None,
                            price: changed_text(old.price.as_deref(), &price),
                            currency: changed_text(old.currency.as_deref(), &currency),
                            url: changed_text(old.url.as_deref(), &url),
                            comment: changed_text(old.comment.as_deref(), &comment),
                            visibility: changed(&old.visibility, &*visibility),
                            position: None,
                            // A new image replaces the old one, which stays if the upload fails
                            delete_image: (*delete_image && image.file().is_none()).then_some(true),
                            scraped_from_url: changed_source(
                                old.scraped_from_url.as_deref(),
                                scraped_from_url.as_deref(),
                            ),
                        };
                        api::update_wish(&old.id, &req).await?
                    } else {
                        let req = WishCreateRequest {
                            name: (*name).clone(),
                            wishlist: wishlist_iri(&wishlist_id),
                            price: non_blank(&price),
                            currency: non_blank(&currency),
                            url: non_blank(&url),
                            comment: non_blank(&comment),
                            visibility: Some((*visibility).clone()),
                            position: None,
                            scraped_from_url: (*scraped_from_url).clone(),
                        };
                        api::create_wish(&req).await?
                    };
                    let wishlist_id = linked_id(Some(&wish.wishlist)).to_string();
                    let id = wish.id.clone();
                    // A retry after a failed upload must not create the wish again
                    saved.set(Some(wish));
                    if let Some(file) = image.file() {
                        api::upload_wish_image(&id, file)
                            .await
                            .map_err(|err| image_error("wish", &err))?;
                    }
                    Ok::<_, String>(wishlist_id)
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
        "Edit Wish"
    } else {
        "Add Wish"
    };
    let existing_image = saved.as_ref().and_then(|saved| saved.image.as_ref());
    let cancel_route = if wishlist_id.is_empty() {
        Route::Wishlists
    } else {
        Route::WishlistDetail {
            id: (*wishlist_id).clone(),
        }
    };

    let source_address = (*scraped_from_url).clone().or_else(|| {
        saved
            .as_ref()
            .and_then(|saved| saved.scraped_from_url.clone())
    });
    let on_scraped = {
        let scraped_from_url = scraped_from_url.clone();
        let name = name.clone();
        let price = price.clone();
        let url = url.clone();
        let image = image.clone();
        Callback::from(move |res: ScrapeResultDto| {
            apply_scraped_image(res.image_data_url.as_deref(), &image);
            if let Some(scraped_name) = res.name.filter(|s| !s.trim().is_empty()) {
                name.set(scraped_name);
            }
            if let Some(scraped_price) = res.price.filter(|s| !s.trim().is_empty()) {
                price.set(scraped_price);
            }
            if let Some(scraped_url) = res.scraped_url.filter(|s| !s.trim().is_empty()) {
                scraped_from_url.set(Some(scraped_url.clone()));
                url.set(scraped_url);
            }
        })
    };

    html! {
        <>
            <IfFeature feature={Feature::Scraping}>
                <ScrapePanel
                    scraper_type="wish"
                    editing={props.wish.is_some()}
                    {on_scraped}
                    scraped_from_url={source_address}
                />
            </IfFeature>
            <div class="form-container">
                <h1>{ heading }</h1>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error} test_id="wish-form-error">{ err }</Message>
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
                        if let Some(img) = existing_image {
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
                                let image = image.clone();
                                Callback::from(move |e: Event| {
                                    let input: HtmlInputElement = e.target_unchecked_into();
                                    let file = input.files().and_then(|fl| fl.get(0));
                                    image.edit(move |image| image.choose(file));
                                })
                            }}
                        />
                        { view_scraped_image(&image, "wish-scraped-image", {
                            let image = image.clone();
                            Callback::from(move |()| image.edit(|image| image.set_scraped(None)))
                        }) }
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
        </>
    }
}
