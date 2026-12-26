use koillection_shared::{
    extract_id_from_iri, wishlist_iri, BreadcrumbItem, WishlistCreateRequest, WishlistDto,
    WishlistUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::File;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::auth::AuthContext;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::drop_area::{DropArea, IMAGE_FORMATS, IMAGE_TYPES};
use crate::components::field::{visibility_options, Checkbox, SaveBar, SelectField, TextField};
use crate::components::form::{Form, SaveError};
use crate::components::form_state::{
    image_error, list_or_warning, unlisted_option, use_edited, use_load, use_page_open,
    view_warnings, UNLISTED_ENTRY,
};
use crate::components::layout::AppLayout;
use crate::components::page_head::PageHead;
use crate::logic::changes::{changed, changed_color, changed_link, link, linked_id, non_blank};
use crate::logic::new_visibility::NewVisibility;
use crate::navigation::{entry_crumbs, Crumb};
use crate::router::{use_parent_query, Route};

#[derive(Properties, PartialEq)]
pub struct WishlistFormProps {
    #[prop_or_default]
    pub id: Option<String>,
    /// Only for a new wishlist.
    #[prop_or_default]
    pub default_parent_id: Option<String>,
}

/// Everything that the form shows when it opens.
#[derive(Clone, PartialEq, Default)]
struct WishlistFormData {
    saved: Option<WishlistDto>,
    /// From the address of the page. It may belong to someone else.
    parent: Option<WishlistDto>,
    wishlists: Vec<WishlistDto>,
    /// The pages above the form.
    trail: Vec<BreadcrumbItem>,
    warnings: Vec<String>,
}

async fn load_form(
    id: Option<String>,
    parent_id: Option<String>,
) -> Result<WishlistFormData, String> {
    let mut data = WishlistFormData::default();
    if let Some(id) = id {
        data.saved = Some(api::fetch_wishlist(&id).await?);
    } else if let Some(id) = parent_id {
        // A failed request must not open the form without the parent and its visibility
        data.parent = api::fetch_wishlist_if_found(&id).await?;
    }
    // Without the names, there is still the link to all wishlists
    if let Some(opened) = data.saved.as_ref().or(data.parent.as_ref()) {
        if let Ok(trail) = api::fetch_wishlist_breadcrumbs(&opened.id).await {
            data.trail = trail;
        }
    }
    data.wishlists = list_or_warning(
        api::fetch_all_wishlists().await,
        "wishlists",
        &mut data.warnings,
    );
    Ok(data)
}

/// The form for a new wishlist, with the parent from the address.
#[function_component(WishlistAddPage)]
pub fn wishlist_add_page() -> Html {
    let parent_id = use_parent_query();
    let key = parent_id.clone().unwrap_or_default();
    html! { <WishlistFormPage {key} default_parent_id={parent_id} /> }
}

#[function_component(WishlistFormPage)]
pub fn wishlist_form_page(props: &WishlistFormProps) -> Html {
    let loader = {
        let id = props.id.clone();
        let parent_id = props.default_parent_id.clone();
        use_load(move || load_form(id.clone(), parent_id.clone()))
    };
    let title = if props.id.is_some() {
        "Edit wishlist"
    } else {
        "Add wishlist"
    };
    let crumbs = entry_crumbs(
        Crumb::page("nav.wishlists", Route::Wishlists),
        loader.ready().map_or(&[][..], |data| &data.trail),
        None,
        |id| Route::WishlistDetail { id },
    );

    html! {
        <AppLayout {title} {crumbs}>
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
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let data = &props.data;
    let default_parent = data.parent.as_ref().filter(|parent| {
        let user = auth.user.as_ref();
        user.is_some_and(|user| user.id == extract_id_from_iri(&parent.owner))
    });
    let initial = |get: fn(&WishlistDto) -> &str, default: &str| {
        data.saved.as_ref().map_or(default, get).to_string()
    };

    // What the server has. A new wishlist gets it with the first successful request.
    let saved = use_state(|| data.saved.clone());
    let name = use_state(|| initial(|saved| &saved.name, ""));
    let parent_id = use_state(|| {
        let default = default_parent.map_or("", |parent| &parent.id);
        initial(|saved| linked_id(saved.parent.as_deref()), default)
    });
    let visibility = use_edited(|| match data.saved {
        Some(ref saved) => NewVisibility::from_saved(&saved.visibility),
        None => NewVisibility::from_parent(default_parent.map_or("public", |p| &p.visibility)),
    });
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

        Callback::from(move |()| {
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
                            visibility: changed(old.visibility.as_str(), visibility.get()),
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
                            visibility: Some(visibility.get().to_string()),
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
        "Edit wishlist"
    } else {
        "Add wishlist"
    };
    let saved_id = saved.as_ref().map(|saved| saved.id.as_str());
    let existing_image = saved.as_ref().and_then(|saved| saved.image.as_ref());
    let on_parent = {
        let parent_id = parent_id.clone();
        let wishlists = data.wishlists.clone();
        let visibility = visibility.clone();
        let is_new = saved.is_none();
        Callback::from(move |id: String| {
            if is_new {
                let parent = wishlists.iter().find(|wishlist| wishlist.id == id);
                let parent = parent.map_or("public", |found| &found.visibility);
                let parent = parent.to_string();
                visibility.edit(move |v| v.follow(&parent));
            }
            parent_id.set(id);
        })
    };
    // Back to where the form was opened
    let cancel_id = saved_id.or(default_parent.map(|parent| parent.id.as_str()));
    let cancel_route = cancel_id.map_or(Route::Wishlists, |id| Route::WishlistDetail {
        id: id.to_string(),
    });

    html! {
        <>
            <PageHead title={heading} />
            { view_warnings(&data.warnings) }
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="wishlist-form-error" />
            }
            <Form onsubmit={on_submit} test_id="wishlist-form">
                <TextField
                    id="wishlist-name"
                    label="Name"
                    required=true
                    value={(*name).clone()}
                    oninput={Callback::from(move |text| name.set(text))}
                    test_id="wishlist-name-input"
                />
                <DropArea
                    id="wishlist-image"
                    label="Cover"
                    accept={IMAGE_TYPES}
                    formats={IMAGE_FORMATS}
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
                <div class="g2">
                    <SelectField
                        id="wishlist-parent"
                        label="Inside"
                        value={(*parent_id).clone()}
                        onchange={on_parent}
                        test_id="wishlist-parent-select"
                    >
                        <option value="" selected={parent_id.is_empty()}>{"No parent wishlist"}</option>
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
                        value={visibility.get().to_string()}
                        onchange={{
                            let visibility = visibility.clone();
                            Callback::from(move |chosen| visibility.edit(move |v| v.choose(chosen)))
                        }}
                        test_id="wishlist-visibility-select"
                    >
                        { visibility_options(visibility.get()) }
                    </SelectField>
                    <TextField
                        id="wishlist-color"
                        label="Color"
                        optional=true
                        placeholder="3366ff"
                        help="Six digits from 0 to f, for example 3366ff. It is behind the first letter while there is no cover."
                        value={(*color).clone()}
                        oninput={Callback::from(move |text| color.set(text))}
                        test_id="wishlist-color-input"
                    />
                </div>
                <SaveBar>
                    <Button
                        kind={ButtonKind::Main}
                        submit=true
                        busy={*submitting}
                        test_id="wishlist-submit"
                    >
                        { if *submitting { "Saving..." } else { "Save wishlist" } }
                    </Button>
                    <LinkButton to={cancel_route}>{"Cancel"}</LinkButton>
                </SaveBar>
            </Form>
        </>
    }
}
