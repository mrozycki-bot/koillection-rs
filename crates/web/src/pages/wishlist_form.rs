use koillection_shared::{wishlist_iri, WishlistCreateRequest, WishlistDto, WishlistUpdateRequest};
use wasm_bindgen_futures::spawn_local;
use web_sys::File;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::drop_area::DropArea;
use crate::components::field::{visibility_options, Checkbox, SaveBar, SelectField, TextField};
use crate::components::form_state::{
    image_error, list_or_warning, unlisted_option, use_load, use_page_open, view_warnings,
    UNLISTED_ENTRY,
};
use crate::components::layout::AppLayout;
use crate::components::page_head::PageHead;
use crate::components::states::{Message, MessageKind};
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
            <PageHead title={heading} />
            if let Some(ref err) = *error {
                <Message kind={MessageKind::Error} test_id="wishlist-form-error">{ err }</Message>
            }

            <form class="form" onsubmit={on_submit} data-testid="wishlist-form">
                <TextField
                    id="wishlist-name"
                    label="Name"
                    required=true
                    value={(*name).clone()}
                    oninput={Callback::from(move |text| name.set(text))}
                    test_id="wishlist-name-input"
                />
                <SelectField
                    id="wishlist-parent"
                    label="Parent wishlist"
                    optional=true
                    value={(*parent_id).clone()}
                    onchange={{
                        let parent_id = parent_id.clone();
                        Callback::from(move |id| parent_id.set(id))
                    }}
                    test_id="wishlist-parent-select"
                >
                    <option value="" selected={parent_id.is_empty()}>{"None"}</option>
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
                </SelectField>
                <SelectField
                    id="wishlist-visibility"
                    label="Visibility"
                    value={(*visibility).clone()}
                    onchange={{
                        let visibility = visibility.clone();
                        Callback::from(move |value| visibility.set(value))
                    }}
                    test_id="wishlist-visibility-select"
                >
                    { visibility_options(&visibility) }
                </SelectField>
                <TextField
                    id="wishlist-color"
                    label="Color"
                    optional=true
                    placeholder="3366ff"
                    help="Six digits from 0 to f, for example 3366ff. It is shown while the wishlist has no image."
                    value={(*color).clone()}
                    oninput={Callback::from(move |text| color.set(text))}
                    test_id="wishlist-color-input"
                />
                <DropArea
                    id="wishlist-image"
                    label="Cover image"
                    accept="image/png,image/jpeg,image/webp,image/avif"
                    formats="JPEG, PNG, WebP or AVIF"
                    current={existing_image.map(|image| format!("/{image}"))}
                    onfile={Callback::from(move |file| selected_file.set(file))}
                    test_id="wishlist-image-input"
                >
                    if existing_image.is_some() {
                        <Checkbox
                            label="Delete current image"
                            checked={*delete_image}
                            onchange={Callback::from(move |on| delete_image.set(on))}
                            test_id="wishlist-delete-image"
                        />
                    }
                </DropArea>

                <SaveBar>
                    <Button
                        kind={ButtonKind::Main}
                        submit=true
                        busy={*submitting}
                        test_id="wishlist-submit"
                    >
                        { if *submitting { "Saving..." } else { "Save wishlist" } }
                    </Button>
                    <LinkButton to={Route::Wishlists}>{"Cancel"}</LinkButton>
                </SaveBar>
            </form>
        </>
    }
}
