use koillection_shared::Feature;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use super::button::{Button, ButtonKind, LinkButton};
use super::dialog::Dialog;
use super::features::IfFeature;
use super::field::SelectField;
use super::icon::Icon;
use super::nav_link::NavLink;
use super::states::{LoadError, Outline, Skeleton};
use crate::api;
use crate::router::{ParentQuery, Route};

/// An entry that always belongs to another one, which the user has to choose first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Child {
    Item,
    Wish,
    Photo,
    CsvImport,
}

impl Child {
    /// The page that adds it to the entry that is open, if it can belong to that.
    fn route_from(self, current: &Route) -> Option<Route> {
        match (self, current) {
            (Self::Item | Self::CsvImport, Route::CollectionDetail { id })
            | (Self::Wish, Route::WishlistDetail { id })
            | (Self::Photo, Route::AlbumDetail { id }) => Some(self.route(id.clone())),
            _ => None,
        }
    }

    fn route(self, id: String) -> Route {
        match self {
            Self::Item => Route::ItemAdd { id },
            Self::Wish => Route::WishAdd { id },
            Self::Photo => Route::PhotoAdd { id },
            Self::CsvImport => Route::CollectionImport { id },
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Item => "Add an item",
            Self::Wish => "Add a wish",
            Self::Photo => "Add a photo",
            Self::CsvImport => "Add items from a CSV file",
        }
    }

    fn parent(self) -> Parent {
        match self {
            Self::Item | Self::CsvImport => Parent {
                label: "Collection",
                missing: "You have no collection yet. Add one first.",
                add: Route::CollectionAdd,
                add_label: "Add a collection",
            },
            Self::Wish => Parent {
                label: "Wishlist",
                missing: "You have no wishlist yet. Add one first.",
                add: Route::WishlistAdd,
                add_label: "Add a wishlist",
            },
            Self::Photo => Parent {
                label: "Album",
                missing: "You have no album yet. Add one first.",
                add: Route::AlbumAdd,
                add_label: "Add an album",
            },
        }
    }

    /// Ids and names of what it can belong to.
    async fn fetch_parents(self) -> Result<Vec<(String, String)>, String> {
        Ok(match self {
            Self::Item | Self::CsvImport => api::fetch_all_collections()
                .await?
                .into_iter()
                .map(|collection| (collection.id, collection.title))
                .collect(),
            Self::Wish => api::fetch_all_wishlists()
                .await?
                .into_iter()
                .map(|wishlist| (wishlist.id, wishlist.name))
                .collect(),
            Self::Photo => api::fetch_all_albums()
                .await?
                .into_iter()
                .map(|album| (album.id, album.title))
                .collect(),
        })
    }
}

struct Parent {
    label: &'static str,
    missing: &'static str,
    add: Route,
    add_label: &'static str,
}

#[derive(Properties, PartialEq)]
pub struct AddDialogProps {
    pub open: bool,
    pub on_close: Callback<()>,
}

/// Asks what to add. In a collection, wishlist or album, the new entry goes there.
#[function_component(AddDialog)]
pub fn add_dialog(props: &AddDialogProps) -> Html {
    let current = use_route::<Route>().unwrap_or(Route::Home);
    let child = use_state_eq(|| None::<Child>);

    let on_close = {
        let child = child.clone();
        let on_close = props.on_close.clone();
        Callback::from(move |()| {
            child.set(None);
            on_close.emit(());
        })
    };

    let view_child = |kind: Child, icon: Icon, label: &'static str, test_id: &'static str| {
        let content = html! { <>{ icon }{ label }</> };
        match kind.route_from(&current) {
            Some(to) => html! { <NavLink {to} {test_id}>{ content }</NavLink> },
            None => {
                let child = child.clone();
                let onclick = Callback::from(move |_: MouseEvent| child.set(Some(kind)));
                html! {
                    <button type="button" data-testid={test_id} {onclick}>{ content }</button>
                }
            }
        }
    };
    let parent = match &current {
        Route::CollectionDetail { id } => Some(id.clone()),
        _ => None,
    };

    html! {
        <Dialog
            id="add"
            open={props.open}
            title={child.map_or("Add", Child::title)}
            on_close={on_close.clone()}
            test_id="add-dialog"
        >
            if let Some(child) = *child {
                <ParentChoice {child} on_cancel={on_close} />
            } else {
                <nav class="rows" aria-label="Add">
                    { view_child(Child::Item, Icon::Box, "Item", "add-item") }
                    <Link<Route, ParentQuery>
                        to={Route::CollectionAdd}
                        query={parent.map(|id| ParentQuery { parent: Some(id) })}
                    >
                        { Icon::Folder }
                        <span data-testid="add-collection">{"Collection"}</span>
                    </Link<Route, ParentQuery>>
                    <IfFeature feature={Feature::Wishlists}>
                        { view_child(Child::Wish, Icon::Heart, "Wish", "add-wish") }
                    </IfFeature>
                    <IfFeature feature={Feature::Albums}>
                        { view_child(Child::Photo, Icon::Photo, "Photo", "add-photo") }
                    </IfFeature>
                    <IfFeature feature={Feature::Tags}>
                        <NavLink to={Route::TagAdd} test_id="add-tag">{ Icon::Tag }{"Tag"}</NavLink>
                    </IfFeature>
                    <IfFeature feature={Feature::Import}>
                        { view_child(Child::CsvImport, Icon::Upload, "Items from a CSV file", "add-csv") }
                    </IfFeature>
                </nav>
                <div class="act">
                    <button
                        type="button"
                        class="btn"
                        onclick={on_close.reform(|_: MouseEvent| ())}
                    >
                        {"Close"}
                    </button>
                </div>
            }
        </Dialog>
    }
}

#[derive(Properties, PartialEq)]
pub struct CsvImportButtonProps {
    pub children: Html,
    /// Whether it is the most important action of the page.
    #[prop_or_default]
    pub main: bool,
}

/// Starts an import from a CSV file, which needs a collection first.
#[function_component(CsvImportButton)]
pub fn csv_import_button(props: &CsvImportButtonProps) -> Html {
    let open = use_state_eq(|| false);
    let set_open = |is_open: bool| {
        let open = open.clone();
        Callback::from(move |()| open.set(is_open))
    };
    html! {
        <>
            <Button
                kind={if props.main { ButtonKind::Main } else { ButtonKind::Plain }}
                icon={props.main.then_some(Icon::Upload)}
                onclick={set_open(true).reform(|_: MouseEvent| ())}
                test_id="csv-import-btn"
            >
                { props.children.clone() }
            </Button>
            <Dialog
                id="csv-import"
                open={*open}
                title={Child::CsvImport.title()}
                on_close={set_open(false)}
                test_id="csv-import-dialog"
            >
                <ParentChoice child={Child::CsvImport} on_cancel={set_open(false)} />
            </Dialog>
        </>
    }
}

#[derive(Properties, PartialEq)]
struct ParentChoiceProps {
    child: Child,
    on_cancel: Callback<()>,
}

#[function_component(ParentChoice)]
fn parent_choice(props: &ParentChoiceProps) -> Html {
    let parents = use_state(|| None::<Result<Vec<(String, String)>, String>>);
    let chosen = use_state_eq(String::new);
    let attempt = use_state_eq(|| 0);
    let child = props.child;

    {
        let parents = parents.clone();
        let chosen = chosen.clone();
        use_effect_with((child, *attempt), move |(child, _)| {
            let child = *child;
            parents.set(None);
            spawn_local(async move {
                let found = child.fetch_parents().await;
                if let Some((id, _)) = found.as_ref().ok().and_then(|list| list.first()) {
                    chosen.set(id.clone());
                }
                parents.set(Some(found));
            });
        });
    }

    let Parent {
        label,
        missing,
        add,
        add_label,
    } = child.parent();
    let (content, action) = match &*parents {
        None => (
            html! { <Skeleton outline={Outline::Form} label="Loading..." /> },
            Html::default(),
        ),
        Some(Err(err)) => {
            let attempt = attempt.clone();
            let on_retry = Callback::from(move |()| attempt.set(*attempt + 1));
            (
                html! { <LoadError text={err.clone()} {on_retry} /> },
                Html::default(),
            )
        }
        Some(Ok(list)) if list.is_empty() => (
            html! { <p>{ missing }</p> },
            html! { <LinkButton to={add} kind={ButtonKind::Main}>{ add_label }</LinkButton> },
        ),
        Some(Ok(list)) => (
            html! {
                <SelectField
                    id="add-parent"
                    {label}
                    value={(*chosen).clone()}
                    onchange={let chosen = chosen.clone(); Callback::from(move |id| chosen.set(id))}
                    test_id="add-parent-select"
                >
                    { for list.iter().map(|(id, name)| html! {
                        <option value={id.clone()} selected={*id == *chosen}>{ name }</option>
                    }) }
                </SelectField>
            },
            html! {
                <LinkButton
                    to={child.route((*chosen).clone())}
                    kind={ButtonKind::Main}
                    test_id="add-continue"
                >
                    {"Continue"}
                </LinkButton>
            },
        ),
    };
    html! {
        <>
            { content }
            <div class="act">
                <button type="button" class="btn" onclick={props.on_cancel.reform(|_: MouseEvent| ())}>
                    {"Cancel"}
                </button>
                { action }
            </div>
        </>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_entry_goes_to_the_open_one() {
        let id = || "1".to_string();
        let collection = Route::CollectionDetail { id: id() };
        assert_eq!(
            Child::Item.route_from(&collection),
            Some(Route::ItemAdd { id: id() })
        );
        assert_eq!(
            Child::CsvImport.route_from(&collection),
            Some(Route::CollectionImport { id: id() })
        );
        assert_eq!(Child::Wish.route_from(&collection), None);
        assert_eq!(
            Child::Photo.route_from(&Route::AlbumDetail { id: id() }),
            Some(Route::PhotoAdd { id: id() })
        );
        assert_eq!(Child::Item.route_from(&Route::Collections), None);
    }
}
