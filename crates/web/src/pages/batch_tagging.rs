use koillection_shared::{BatchTaggingRequest, CollectionDto};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind};
use crate::components::field::{view_form_buttons, Checkbox};
use crate::components::form::{Form, SaveError};
use crate::components::form_state::{use_edited, use_load, use_page_open};
use crate::components::layout::AppLayout;
use crate::components::page_head::PageHead;
use crate::components::tag_input::{add_tag, SelectedTag, TagInput, TagInputIds};
use crate::components::toast::use_toaster;
use crate::formats::use_formats;
use crate::i18n::Counted;
use crate::navigation::Crumb;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct BatchTaggingProps {
    pub id: String,
}

/// The form with an address of its own. The page of the collection shows it in a dialog.
#[function_component(BatchTaggingPage)]
pub fn batch_tagging_page(props: &BatchTaggingProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let page_open = use_page_open();
    let loader = {
        let id = props.id.clone();
        use_load(move || {
            let id = id.clone();
            async move { api::fetch_collection(&id).await }
        })
    };
    let route = Route::CollectionDetail {
        id: props.id.clone(),
    };
    let crumbs = loader.ready().map(|collection| {
        vec![
            Crumb::page("nav.collections", Route::Collections),
            Crumb::entry(collection.title.clone(), route.clone()),
        ]
    });
    let on_done = Callback::from(move |()| {
        if page_open.get() {
            navigator.push(&route);
        }
    });

    html! {
        <AppLayout title="Tag all items" {crumbs}>
            <div data-testid="batch-tagging-page">
                <PageHead title="Tag all items" />
                { loader.view(|collection| html! {
                    <BatchTaggingForm
                        collection={(*collection).clone()}
                        on_saved={on_done.clone()}
                        on_cancel={on_done}
                    />
                }) }
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
pub struct BatchTaggingFormProps {
    pub collection: CollectionDto,
    #[prop_or_default]
    pub in_dialog: bool,
    pub on_saved: Callback<()>,
    pub on_cancel: Callback<()>,
}

/// Adds tags to all items of a collection.
#[function_component(BatchTaggingForm)]
pub fn batch_tagging_form(props: &BatchTaggingFormProps) -> Html {
    let toaster = use_toaster();
    let formats = use_formats();
    let tags = use_edited(Vec::<SelectedTag>::new);
    let text = use_state(String::new);
    let recursive = use_state(|| false);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    let on_submit = {
        let id = props.collection.id.clone();
        let tags = tags.clone();
        let text = text.clone();
        let recursive = recursive.clone();
        let submitting = submitting.clone();
        let error = error.clone();
        let on_saved = props.on_saved.clone();
        Callback::from(move |()| {
            let mut all = (*tags).clone();
            // A name that was typed, but not added yet, counts too
            add_tag(&mut all, SelectedTag::typed(&text));
            if all.is_empty() {
                error.set(Some("Add at least one tag.".to_string()));
                return;
            }
            let request = BatchTaggingRequest {
                tags: all.into_iter().map(|tag| tag.label).collect(),
                recursive: *recursive,
            };
            submitting.set(true);
            error.set(None);
            let id = id.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let on_saved = on_saved.clone();
            let toaster = toaster.clone();
            let formats = formats.clone();
            spawn_local(async move {
                match api::batch_tag_collection(&id, &request).await {
                    Ok(done) => {
                        let items = formats.count(Counted::Items, done.items_tagged as i64);
                        toaster.show(format!("Tags added to {items}."));
                        on_saved.emit(());
                    }
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };
    let on_add = {
        let tags = tags.clone();
        Callback::from(move |tag: SelectedTag| tags.edit(|tags| add_tag(tags, tag)))
    };
    let on_remove = {
        let tags = tags.clone();
        Callback::from(move |tag: SelectedTag| tags.edit(move |tags| tags.retain(|t| *t != tag)))
    };

    html! {
        <>
            <p class="mute intro">
                { format!(
                    "Adds the tags to all items of “{}”. Tags that do not exist yet are created.",
                    props.collection.title,
                ) }
            </p>
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="batch-tagging-error" />
            }
            <Form onsubmit={on_submit} test_id="batch-tagging-form">
                <TagInput
                    tags={(*tags).clone()}
                    {on_add}
                    {on_remove}
                    text={(*text).clone()}
                    on_text={Callback::from(move |typed| text.set(typed))}
                    ids={TagInputIds {
                        input: "batch-tag-input",
                        add: "batch-tag-add-btn",
                        selected: "batch-tag-selected",
                        suggestions: "batch-tag-suggestions",
                    }}
                />
                <Checkbox
                    label="Also in subcollections"
                    checked={*recursive}
                    onchange={Callback::from(move |on| recursive.set(on))}
                    test_id="batch-tag-recursive"
                />
                { view_form_buttons(
                    html! {
                        <Button
                            kind={ButtonKind::Main}
                            submit=true
                            busy={*submitting}
                            test_id="batch-tag-submit"
                        >
                            { if *submitting { "Saving..." } else { "Add tags" } }
                        </Button>
                    },
                    props.on_cancel.reform(|_: MouseEvent| ()),
                    props.in_dialog,
                ) }
            </Form>
        </>
    }
}
