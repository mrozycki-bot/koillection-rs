use koillection_shared::{
    wishlist_iri, BreadcrumbItem, Feature, ScrapeResultDto, WishCreateRequest, WishDto,
    WishUpdateRequest, WishlistDto,
};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind, LinkButton};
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
use crate::components::scraped_image::{apply_scraped_image, view_scraped_image, UploadChoice};
use crate::logic::changes::{changed, changed_source, changed_text, linked_id, non_blank};
use crate::navigation::{entry_crumbs, Crumb};
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct WishFormProps {
    #[prop_or_default]
    pub default_wishlist_id: Option<String>,
    #[prop_or_default]
    pub wish_id: Option<String>,
}

/// Everything that the form shows when it opens.
#[derive(Clone, PartialEq, Default)]
struct WishFormData {
    /// `None` for a new wish.
    saved: Option<WishDto>,
    wishlist_id: String,
    /// The visibility that the form shows at first.
    visibility: String,
    wishlists: Vec<WishlistDto>,
    /// The pages above the form.
    trail: Vec<BreadcrumbItem>,
    warnings: Vec<String>,
}

async fn load_form(
    id: Option<String>,
    wishlist_id: Option<String>,
) -> Result<WishFormData, String> {
    let mut data = WishFormData::default();
    if let Some(id) = id {
        let wish = api::fetch_wish(&id).await?;
        data.wishlist_id = linked_id(Some(&wish.wishlist)).to_string();
        data.visibility = wish.visibility.clone();
        data.saved = Some(wish);
    } else {
        data.wishlist_id = wishlist_id.unwrap_or_default();
        // A new wish starts with the visibility of its wishlist
        data.visibility = api::fetch_wishlist(&data.wishlist_id).await?.visibility;
    }
    // Without the names, there is still the link to all wishlists
    if let Ok(trail) = api::fetch_wishlist_breadcrumbs(&data.wishlist_id).await {
        data.trail = trail;
    }
    data.wishlists = list_or_warning(
        api::fetch_all_wishlists().await,
        "wishlists",
        &mut data.warnings,
    );
    Ok(data)
}

#[function_component(WishFormPage)]
pub fn wish_form_page(props: &WishFormProps) -> Html {
    let loader = {
        let id = props.wish_id.clone();
        let wishlist_id = props.default_wishlist_id.clone();
        use_load(move || load_form(id.clone(), wishlist_id.clone()))
    };
    let title = if props.wish_id.is_some() {
        "Edit wish"
    } else {
        "Add wish"
    };
    let crumbs = entry_crumbs(
        Crumb::page("nav.wishlists", Route::Wishlists),
        loader.ready().map_or(&[][..], |data| &data.trail),
        None,
        |id| Route::WishlistDetail { id },
    );

    html! {
        <AppLayout {title} {crumbs}>
            { loader.view(|data| html! { <WishForm data={(*data).clone()} /> }) }
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct WishFormInnerProps {
    data: WishFormData,
}

#[function_component(WishForm)]
fn wish_form(props: &WishFormInnerProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let data = &props.data;
    let initial = |get: fn(&WishDto) -> &str, default: &str| {
        data.saved.as_ref().map_or(default, get).to_string()
    };

    // What the server has. A new wish gets it with the first successful request.
    let saved = use_state(|| data.saved.clone());
    let name = use_state(|| initial(|w| &w.name, ""));
    let wishlist_id = use_state(|| data.wishlist_id.clone());
    let price = use_state(|| initial(|w| w.price.as_deref().unwrap_or_default(), ""));
    let currency = use_state(|| initial(|w| w.currency.as_deref().unwrap_or_default(), "EUR"));
    let url = use_state(|| initial(|w| w.url.as_deref().unwrap_or_default(), ""));
    let comment = use_state(|| initial(|w| w.comment.as_deref().unwrap_or_default(), ""));
    let visibility = use_state(|| data.visibility.clone());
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

        Callback::from(move |()| {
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
                            wishlist: changed(linked_id(Some(&old.wishlist)), &*wishlist_id)
                                .map(|id| wishlist_iri(&id)),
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
        "Edit wish"
    } else {
        "Add wish"
    };
    let existing_image = saved.as_ref().and_then(|saved| saved.image.as_ref());
    // Back to where the form was opened
    let cancel_route = Route::WishlistDetail {
        id: data.wishlist_id.clone(),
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

    let set = |state: &UseStateHandle<String>| {
        let state = state.clone();
        Callback::from(move |text: String| state.set(text))
    };

    html! {
        <>
            <PageHead title={heading} />
            <IfFeature feature={Feature::Scraping}>
                <ScrapePanel
                    scraper_type="wish"
                    editing={data.saved.is_some()}
                    {on_scraped}
                    scraped_from_url={source_address}
                />
            </IfFeature>
            { view_warnings(&data.warnings) }
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="wish-form-error" />
            }
            <Form onsubmit={on_submit} test_id="wish-form">
                <TextField
                    id="wish-name"
                    label="Name"
                    required=true
                    value={(*name).clone()}
                    oninput={set(&name)}
                    test_id="wish-name-input"
                />
                <DropArea
                    id="wish-image"
                    label="Image"
                    accept={IMAGE_TYPES}
                    formats={IMAGE_FORMATS}
                    current={existing_image.map(|image| format!("/{image}"))}
                    onfile={{
                        let image = image.clone();
                        Callback::from(move |file| image.edit(move |image| image.choose(file)))
                    }}
                    test_id="wish-image-input"
                >
                    { view_scraped_image(&image, "wish-scraped-image", {
                        let image = image.clone();
                        Callback::from(move |()| image.edit(|image| image.set_scraped(None)))
                    }) }
                    if existing_image.is_some() {
                        <Checkbox
                            label="Delete current image"
                            checked={*delete_image}
                            onchange={Callback::from(move |on| delete_image.set(on))}
                            test_id="wish-delete-image"
                        />
                    }
                </DropArea>
                <div class="g3 k">
                    <TextField
                        id="wish-price"
                        label="Price"
                        optional=true
                        value={(*price).clone()}
                        oninput={set(&price)}
                        test_id="wish-price-input"
                    />
                    <TextField
                        id="wish-currency"
                        label="Currency"
                        placeholder="EUR"
                        value={(*currency).clone()}
                        oninput={set(&currency)}
                        test_id="wish-currency-input"
                    />
                    <SelectField
                        id="wish-wishlist"
                        label="Wishlist"
                        value={(*wishlist_id).clone()}
                        onchange={set(&wishlist_id)}
                        test_id="wish-wishlist-select"
                    >
                        { unlisted_option(
                            wishlist_id.as_str(),
                            data.wishlists.iter().map(|entry| entry.id.as_str()),
                            UNLISTED_ENTRY,
                        ) }
                        { for data.wishlists.iter().map(|entry| html! {
                            <option value={entry.id.clone()} selected={*wishlist_id == entry.id}>
                                { &entry.name }
                            </option>
                        }) }
                    </SelectField>
                </div>
                <TextField
                    id="wish-url"
                    label="Address of a shop page"
                    kind="url"
                    optional=true
                    placeholder="https://"
                    value={(*url).clone()}
                    oninput={set(&url)}
                    test_id="wish-url-input"
                />
                <TextField
                    id="wish-comment"
                    label="Comment"
                    kind="textarea"
                    optional=true
                    value={(*comment).clone()}
                    oninput={set(&comment)}
                    test_id="wish-comment-input"
                />
                <SelectField
                    id="wish-visibility"
                    label="Visibility"
                    value={(*visibility).clone()}
                    onchange={set(&visibility)}
                    test_id="wish-visibility-select"
                >
                    { visibility_options(&visibility) }
                </SelectField>
                <SaveBar>
                    <Button
                        kind={ButtonKind::Main}
                        submit=true
                        busy={*submitting}
                        test_id="wish-submit"
                    >
                        { if *submitting {
                            "Saving..."
                        } else if saved.is_some() {
                            "Save wish"
                        } else {
                            "Add wish"
                        } }
                    </Button>
                    <LinkButton to={cancel_route}>{"Cancel"}</LinkButton>
                </SaveBar>
            </Form>
        </>
    }
}
