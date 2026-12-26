use koillection_shared::{
    extract_id_from_iri, BreadcrumbItem, DatumDto, Feature, ItemDto, ItemNeighboursDto, TagDto,
};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::entry_grid::{view_cover, view_item_grid};
use crate::components::features::IfFeature;
use crate::components::field_list::FieldList;
use crate::components::form_state::{list_or_warning, view_warnings};
use crate::components::icon::Icon;
use crate::components::item_links::ItemLinks;
use crate::components::layout::AppLayout;
use crate::components::lend_dialog::{LendDialog, ToLend};
use crate::components::markdown::Markdown;
use crate::components::marks::view_visibility;
use crate::components::menu::Menu;
use crate::components::open_loans::OpenLoans;
use crate::components::page_head::{PageHead, SectionHead};
use crate::components::page_task::spawn_page_task;
use crate::components::picture_viewer::{
    field_pictures, show_field_picture, Picture, PictureViewer,
};
use crate::components::states::{LoadError, Outline, Skeleton};
use crate::components::tag_chips::TagChips;
use crate::formats::use_formats;
use crate::i18n::Counted;
use crate::logic::display_settings::ListOptions;
use crate::logic::markdown::safe_url;
use crate::navigation::{entry_crumbs, Crumb};
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct ItemDetailProps {
    pub id: String,
}

#[function_component(ItemDetailPage)]
pub fn item_detail_page(props: &ItemDetailProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let item = use_state(|| None::<ItemDto>);
    let data = use_state(Vec::<DatumDto>::new);
    let tags = use_state(Vec::<TagDto>::new);
    let related_items = use_state(Vec::<ItemDto>::new);
    let breadcrumbs = use_state(Vec::<BreadcrumbItem>::new);
    let neighbours = use_state(ItemNeighboursDto::default);
    let warnings = use_state(Vec::<String>::new);
    let tag_warnings = use_state(Vec::<String>::new);
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let attempt = use_state(|| 0u32);
    let formats = use_formats();
    let confirm = use_state(|| None::<ConfirmRequest>);

    {
        let id = props.id.clone();
        let item = item.clone();
        let data = data.clone();
        let tags = tags.clone();
        let related_items = related_items.clone();
        let breadcrumbs = breadcrumbs.clone();
        let neighbours = neighbours.clone();
        let warnings = warnings.clone();
        let tag_warnings = tag_warnings.clone();
        let loading = loading.clone();
        let error = error.clone();

        use_effect_with((id, *attempt), move |(item_id, _)| {
            let item_id = item_id.clone();
            loading.set(true);
            spawn_page_task(async move {
                match api::fetch_item(&item_id).await {
                    Ok(found) => {
                        let collection_id = extract_id_from_iri(&found.collection).to_string();
                        item.set(Some(found));
                        error.set(None);
                        // Without the names, there is still the link to all collections
                        if let Ok(trail) = api::fetch_collection_breadcrumbs(&collection_id).await {
                            breadcrumbs.set(trail);
                        }
                        let mut failed = Vec::new();
                        let fields = api::fetch_item_data(&item_id).await;
                        data.set(list_or_warning(fields, "custom fields", &mut failed));
                        // Also when the user has switched tags off, which hides them below. That is
                        // not known yet, and waiting for it would load the page later or twice.
                        let tag_list = api::fetch_item_tags(&item_id).await;
                        let mut tags_failed = Vec::new();
                        tags.set(list_or_warning(tag_list, "tags", &mut tags_failed));
                        tag_warnings.set(tags_failed);
                        let related = api::fetch_item_all_related_items(&item_id).await;
                        related_items.set(list_or_warning(related, "related items", &mut failed));
                        match api::fetch_item_neighbours(&item_id).await {
                            Ok(found) => neighbours.set(found),
                            Err(err) => failed.push(format!(
                                "The previous and next item could not be loaded: {err}"
                            )),
                        }
                        warnings.set(failed);
                    }
                    Err(err) => {
                        error.set(Some(err));
                        item.set(None);
                        data.set(Vec::new());
                        tags.set(Vec::new());
                        related_items.set(Vec::new());
                    }
                }
                loading.set(false);
            })
        });
    }

    let on_delete = {
        let id = props.id.clone();
        let item = item.clone();
        let navigator = navigator.clone();
        let confirm = confirm.clone();
        Callback::from(move |_: MouseEvent| {
            let Some(ref found) = *item else {
                return;
            };
            let col_id = extract_id_from_iri(&found.collection).to_string();
            let navigator = navigator.clone();
            let on_deleted = Callback::from(move |()| {
                navigator.push(&Route::CollectionDetail { id: col_id.clone() });
            });
            confirm.set(Some(delete_item_request(&id, &found.name, on_deleted)));
        })
    };

    let page_title = item
        .as_ref()
        .map(|i| i.name.clone())
        .unwrap_or_else(|| "Item".to_string());
    let related_options = ListOptions {
        show_visibility: true,
        ..ListOptions::default()
    };
    let crumbs = entry_crumbs(
        Crumb::page("nav.collections", Route::Collections),
        &breadcrumbs,
        None,
        |id| Route::CollectionDetail { id },
    );

    html! {
        <AppLayout title={page_title} {crumbs}>
            <div data-testid="item-detail">
                if *loading {
                    <Skeleton outline={Outline::Item} label="Loading item..." />
                } else if let Some(ref err) = *error {
                    <LoadError
                        text={format!("The item could not be loaded: {err}")}
                        on_retry={Callback::from(move |()| attempt.set(*attempt + 1))}
                    />
                } else if let Some(ref it) = *item {
                    { view_warnings(&warnings) }
                    <IfFeature feature={Feature::Tags}>{ view_warnings(&tag_warnings) }</IfFeature>
                    <ItemView
                        // Closes its picture and forgets its loans when another item is opened
                        key={it.id.clone()}
                        item={it.clone()}
                        data={(*data).clone()}
                        tags={(*tags).clone()}
                        {on_delete}
                    />
                    if !related_items.is_empty() {
                        <section data-testid="item-related-items">
                            <SectionHead title="Related items" />
                            { view_item_grid(
                                &related_items,
                                &related_options,
                                true,
                                |id| Route::ItemDetail { id },
                                &formats,
                            ) }
                        </section>
                    }
                    <ItemLinks
                        neighbours={(*neighbours).clone()}
                        route={|id| Route::ItemDetail { id }}
                    />
                }
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

pub fn delete_item_request(id: &str, name: &str, on_deleted: Callback<()>) -> ConfirmRequest {
    let id = id.to_string();
    ConfirmRequest::delete(
        "item",
        name,
        "Its data, images, files and loans are deleted too.",
        move || {
            let id = id.clone();
            let on_deleted = on_deleted.clone();
            async move {
                api::delete_item(&id).await?;
                on_deleted.emit(());
                Ok(())
            }
        },
    )
}

#[derive(Properties, PartialEq)]
struct ItemViewProps {
    item: ItemDto,
    data: Vec<DatumDto>,
    tags: Vec<TagDto>,
    on_delete: Callback<MouseEvent>,
}

#[function_component(ItemView)]
fn item_view(props: &ItemViewProps) -> Html {
    let ItemViewProps {
        item, data, tags, ..
    } = props;
    let formats = use_formats();
    let to_lend = use_state(|| None::<ToLend>);
    // How often it was lent since the page is open
    let lent = use_state(|| 0u32);
    let on_lend = {
        let to_lend = to_lend.clone();
        let item = ToLend {
            id: item.id.clone(),
            name: item.name.clone().into(),
        };
        Callback::from(move |_: MouseEvent| to_lend.set(Some(item.clone())))
    };
    let on_lend_close = {
        let to_lend = to_lend.clone();
        Callback::from(move |()| to_lend.set(None))
    };
    let on_lent = {
        let lent = lent.clone();
        Callback::from(move |_: String| lent.set(*lent + 1))
    };
    let actions = html! {
        <>
            <LinkButton
                to={Route::ItemEdit { id: item.id.clone() }}
                kind={ButtonKind::Main}
                icon={Icon::Edit}
                test_id="edit-item-btn"
            >
                {"Edit"}
            </LinkButton>
            <IfFeature feature={Feature::Loans}>
                <Button icon={Icon::Swap} onclick={on_lend} test_id="lend-item-btn">
                    {"Lend"}
                </Button>
            </IfFeature>
            <Menu
                label={html! { <>{ Icon::More }<span class="sr">{"More actions"}</span></> }}
                test_id="item-menu"
            >
                <button
                    type="button"
                    class="red"
                    onclick={props.on_delete.clone()}
                    data-testid="delete-item-btn"
                >
                    { Icon::Delete }{"Delete"}
                </button>
            </Menu>
        </>
    };
    let loans = html! {
        <IfFeature feature={Feature::Loans}>
            <OpenLoans item_id={item.id.clone()} lent={*lent} />
            <LendDialog item={(*to_lend).clone()} on_close={on_lend_close} {on_lent} />
        </IfFeature>
    };
    let source = item.scraped_from_url.as_deref().and_then(safe_url);
    let origin = html! {
        <p class="origin" data-testid="item-origin">
            { format!("Added on {}.", formats.timestamp_day(&item.created_at)) }
            if let Some(url) = source {
                { " Read from " }
                <a class="a" href={url.to_string()} target="_blank" rel="noopener noreferrer">
                    { url.split_once("://").map_or(url, |(_, rest)| rest) }
                </a>
                { "." }
            }
        </p>
    };
    html! {
        <ItemBody
            item={item.clone()}
            data={data.clone()}
            mark={view_visibility(&item.final_visibility)}
            {actions}
            {loans}
            tags={html! {
                <IfFeature feature={Feature::Tags}>
                    <TagChips tags={tags.clone()} test_id="item-tags" />
                </IfFeature>
            }}
            {origin}
            viewer_test_id="item-lightbox"
        />
    }
}

#[derive(Properties, PartialEq)]
pub struct ItemBodyProps {
    pub item: ItemDto,
    pub data: Vec<DatumDto>,
    pub tags: Html,
    pub viewer_test_id: &'static str,
    /// These are missing on pages for visitors.
    #[prop_or_default]
    pub mark: Option<Html>,
    #[prop_or_default]
    pub actions: Html,
    #[prop_or_default]
    pub loans: Html,
    #[prop_or_default]
    pub origin: Html,
}

/// The picture of an item next to everything that is known about it.
#[function_component(ItemBody)]
pub fn item_body(props: &ItemBodyProps) -> Html {
    let ItemBodyProps { item, data, .. } = props;
    let formats = use_formats();
    let shown = use_state(|| None::<usize>);
    let on_show = {
        let shown = shown.clone();
        Callback::from(move |index| shown.set(index))
    };
    let own_picture = item.image.as_ref().map(|path| Picture {
        field: None,
        title: item.name.clone().into(),
        path: path.clone(),
        about: Html::default(),
    });
    let pictures: Vec<Picture> = own_picture
        .into_iter()
        .chain(field_pictures(data))
        .collect();

    let view_picture = || match item.image_large_thumbnail.as_ref().or(item.image.as_ref()) {
        Some(path) => html! {
            <button
                type="button"
                class="cover"
                aria-label={format!("Enlarge the image of {}", item.name)}
                disabled={item.image.is_none()}
                onclick={on_show.reform(|_: MouseEvent| Some(0))}
            >
                <img src={format!("/{path}")} alt="" data-testid="item-image" />
            </button>
        },
        None => html! { <div class="cover">{ view_cover(None, &item.name, None) }</div> },
    };

    let copies = formats.count(Counted::Copies, item.quantity.into());
    let mut facts = vec![html! { <span data-testid="item-quantity">{ copies }</span> }];
    facts.extend(props.mark.clone());
    html! {
        <div class="entry-page">
            { view_picture() }
            <div>
                <PageHead title={item.name.clone()} title_test_id="item-name" {facts}>
                    { props.actions.clone() }
                </PageHead>
                { props.loans.clone() }
                if let Some(ref description) = item.description {
                    <div class="about-text" data-testid="item-description">
                        <Markdown text={description.clone()} />
                    </div>
                }
                { props.tags.clone() }
                <FieldList
                    data={data.clone()}
                    on_picture={show_field_picture(&pictures, &on_show)}
                />
                { props.origin.clone() }
            </div>
            <PictureViewer
                {pictures}
                shown={*shown}
                {on_show}
                test_id={props.viewer_test_id}
            />
        </div>
    }
}
