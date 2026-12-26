//! What an inventory shows, and the collections that a new one checks.

use std::collections::{HashMap, HashSet};
use std::ops::Deref;
use std::rc::Rc;

use koillection_shared::{
    extract_id_from_iri, CollectionDto, InventoryCollectionSnapshot, SearchNormalizer,
};
use yew::AttrValue;

/// Rows that are drawn together. After a check only one such group is drawn again.
const GROUP_SIZE: usize = 50;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub checked: u64,
    pub total: u64,
}

impl Progress {
    pub fn of(content: &[InventoryCollectionSnapshot]) -> Self {
        Self {
            checked: content.iter().map(|c| c.total_checked_items).sum(),
            total: content.iter().map(|c| c.total_items).sum(),
        }
    }

    /// In full percent. Rounded down, so that 100 means that nothing is left.
    pub fn percent(self) -> u64 {
        (self.checked * 100).checked_div(self.total).unwrap_or(0)
    }
}

/// Which items of an inventory are shown.
#[derive(Clone, PartialEq, Default)]
pub struct ItemFilter {
    /// Normalized
    text: String,
    pub hides_checked: bool,
}

impl ItemFilter {
    pub fn new(text: &str, hides_checked: bool) -> Self {
        Self {
            text: SearchNormalizer::normalize(text.trim()),
            hides_checked,
        }
    }

    pub fn has_text(&self) -> bool {
        !self.text.is_empty()
    }

    pub fn shows(&self, item: &ShelfItem) -> bool {
        !(self.hides_checked && item.checked)
            && (self.text.is_empty() || item.normalized.contains(&self.text))
    }

    /// Whether anything of a collection is left. Without a text, collections without items to show
    /// stay, because their progress is still interesting.
    pub fn shows_shelf(&self, shelf: &Shelf) -> bool {
        !self.has_text()
            || shelf.items().any(|item| self.shows(item))
            || shelf.children.iter().any(|child| self.shows_shelf(child))
    }
}

/// A part of the inventory that is shared until it changes. Comparing two of them is as fast as
/// comparing two numbers, also with thousands of items.
#[derive(Debug)]
pub struct Shared<T: ?Sized>(Rc<T>);

impl<T: ?Sized> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: ?Sized> PartialEq for Shared<T> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl<T: ?Sized> Deref for Shared<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

#[derive(Clone, Debug)]
pub struct ShelfItem {
    pub id: AttrValue,
    pub name: AttrValue,
    pub checked: bool,
    normalized: AttrValue,
}

/// A collection of the inventory.
#[derive(Clone, Debug)]
pub struct Shelf {
    pub id: AttrValue,
    pub title: AttrValue,
    pub groups: Vec<Shared<[ShelfItem]>>,
    pub children: Vec<Shared<Shelf>>,
    /// Including the collections below.
    pub progress: Progress,
}

impl Shelf {
    pub fn all(content: &[InventoryCollectionSnapshot]) -> Vec<Shared<Self>> {
        content
            .iter()
            .map(|collection| Shared(Rc::new(Self::new(collection))))
            .collect()
    }

    fn new(collection: &InventoryCollectionSnapshot) -> Self {
        let item = |item: &koillection_shared::InventoryItemSnapshot| ShelfItem {
            id: item.id.clone().into(),
            normalized: SearchNormalizer::normalize(&item.name).into(),
            name: item.name.clone().into(),
            checked: item.checked,
        };
        let mut shelf = Self {
            id: collection.id.clone().into(),
            title: collection.title.clone().into(),
            groups: collection
                .items
                .chunks(GROUP_SIZE)
                .map(|items| Shared(items.iter().map(item).collect()))
                .collect(),
            children: Self::all(&collection.children),
            progress: Progress::default(),
        };
        shelf.progress = shelf.counted();
        shelf
    }

    fn items(&self) -> impl Iterator<Item = &ShelfItem> {
        self.groups.iter().flat_map(|group| group.iter())
    }

    pub fn has_items(&self) -> bool {
        !self.groups.is_empty()
    }
}

pub fn progress_of(shelves: &[Shared<Shelf>]) -> Progress {
    Progress {
        checked: shelves.iter().map(|shelf| shelf.progress.checked).sum(),
        total: shelves.iter().map(|shelf| shelf.progress.total).sum(),
    }
}

/// Checks an item, or takes the check back. Everything else stays shared.
pub fn set_checked(shelves: &mut [Shared<Shelf>], item_id: &str, checked: bool) {
    let is_new = |item: &ShelfItem| item.id == item_id && item.checked != checked;
    for shelf in shelves {
        if shelf.items().any(is_new) {
            for group in &mut Rc::make_mut(&mut shelf.0).groups {
                if group.iter().any(is_new) {
                    for item in Rc::make_mut(&mut group.0) {
                        if item.id == item_id {
                            item.checked = checked;
                        }
                    }
                }
            }
        }
        if shelf.children.iter().any(|child| child.contains(is_new)) {
            set_checked(&mut Rc::make_mut(&mut shelf.0).children, item_id, checked);
        }
        let progress = shelf.counted();
        if progress != shelf.progress {
            Rc::make_mut(&mut shelf.0).progress = progress;
        }
    }
}

impl Shelf {
    fn contains(&self, is_wanted: impl Fn(&ShelfItem) -> bool + Copy) -> bool {
        self.items().any(is_wanted) || self.children.iter().any(|child| child.contains(is_wanted))
    }

    fn counted(&self) -> Progress {
        let below = progress_of(&self.children);
        Progress {
            checked: self.items().filter(|item| item.checked).count() as u64 + below.checked,
            total: self.items().count() as u64 + below.total,
        }
    }
}

/// Takes over what the server has saved. Parts without a change stay shared, so that they are not
/// drawn again.
pub fn update(shelves: &mut Vec<Shared<Shelf>>, content: &[InventoryCollectionSnapshot]) {
    let saved = Shelf::all(content);
    if !merge(shelves, &saved) {
        *shelves = saved;
    }
}

/// `false` if the collections or items are not the same ones as before.
fn merge(shelves: &mut [Shared<Shelf>], saved: &[Shared<Shelf>]) -> bool {
    shelves.len() == saved.len()
        && shelves.iter_mut().zip(saved).all(|(shelf, saved)| {
            let is_same = shelf.id == saved.id
                && shelf.title == saved.title
                && shelf.items().count() == saved.items().count()
                && shelf
                    .items()
                    .zip(saved.items())
                    .all(|(item, saved)| item.id == saved.id && item.name == saved.name);
            if !is_same {
                return false;
            }
            let differs = |group: &Shared<[ShelfItem]>, saved: &Shared<[ShelfItem]>| {
                let mut items = group.iter().zip(saved.iter());
                items.any(|(item, saved)| item.checked != saved.checked)
            };
            for i in 0..shelf.groups.len() {
                if differs(&shelf.groups[i], &saved.groups[i]) {
                    Rc::make_mut(&mut shelf.0).groups[i] = saved.groups[i].clone();
                }
            }
            if shelf.progress != saved.progress {
                Rc::make_mut(&mut shelf.0).progress = saved.progress;
            }
            let mut children = shelf.children.clone();
            let is_merged = merge(&mut children, &saved.children);
            if children != shelf.children {
                Rc::make_mut(&mut shelf.0).children = children;
            }
            is_merged
        })
}

/// The collections as a tree, in the order in which they came.
pub struct CollectionTree<'a> {
    collections: HashMap<&'a str, &'a CollectionDto>,
    children: HashMap<Option<&'a str>, Vec<&'a CollectionDto>>,
}

impl<'a> CollectionTree<'a> {
    pub fn new(collections: &'a [CollectionDto]) -> Self {
        let by_id: HashMap<_, _> = collections.iter().map(|c| (c.id.as_str(), c)).collect();
        let mut children: HashMap<_, Vec<_>> = HashMap::new();
        for collection in collections {
            let parent = collection.parent.as_deref().map(extract_id_from_iri);
            // Without its parent, a collection would be nowhere in the tree
            let parent = parent.filter(|parent| by_id.contains_key(parent));
            children.entry(parent).or_default().push(collection);
        }
        Self {
            collections: by_id,
            children,
        }
    }

    pub fn children<'s>(&'s self, parent: Option<&'s str>) -> &'s [&'a CollectionDto] {
        self.children.get(&parent).map_or(&[], Vec::as_slice)
    }

    /// Everything that is chosen after a click on `id`. The collections below it follow.
    pub fn toggled<'s>(
        &'s self,
        chosen: &HashSet<String>,
        id: &'s str,
        checked: bool,
    ) -> HashSet<String> {
        let mut chosen = chosen.clone();
        let mut open = vec![id];
        while let Some(id) = open.pop() {
            if checked {
                chosen.insert(id.to_string());
            } else {
                chosen.remove(id);
            }
            open.extend(
                self.children(Some(id))
                    .iter()
                    .map(|child| child.id.as_str()),
            );
        }
        chosen
    }

    pub fn all(&self) -> HashSet<String> {
        self.collections
            .keys()
            .map(|id| (*id).to_string())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koillection_shared::DisplayConfigurationDto;
    use serde_json::json;

    fn collection(id: &str, parent: Option<&str>) -> CollectionDto {
        let display = DisplayConfigurationDto::default();
        serde_json::from_value(json!({
            "id": id, "title": id, "parent": parent.map(|id| format!("/api/collections/{id}")),
            "childrenDisplayConfiguration": display, "itemsDisplayConfiguration": display,
            "owner": "", "color": "", "seenCounter": 0, "visibility": "public",
            "finalVisibility": "public", "createdAt": ""
        }))
        .unwrap()
    }

    fn snapshot(items: &[(&str, bool)]) -> InventoryCollectionSnapshot {
        let items: Vec<_> = items
            .iter()
            .map(|(name, checked)| json!({ "id": name, "name": name, "checked": checked }))
            .collect();
        serde_json::from_value(json!({
            "id": "c", "title": "c", "items": items, "totalItems": items.len(),
            "totalCheckedItems": items.iter().filter(|item| item["checked"] == true).count()
        }))
        .unwrap()
    }

    #[test]
    fn progress_is_complete_only_at_the_end() {
        let percent = |checked, total| Progress { checked, total }.percent();
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(999, 1000), 99);
        assert_eq!(percent(1000, 1000), 100);
        let content = [
            snapshot(&[("A", true)]),
            snapshot(&[("B", true), ("C", false)]),
        ];
        assert_eq!(
            Progress::of(&content),
            Progress {
                checked: 2,
                total: 3
            }
        );
    }

    fn shelf(items: &[(&str, bool)], children: Vec<InventoryCollectionSnapshot>) -> Shelf {
        Shelf::new(&InventoryCollectionSnapshot {
            children,
            ..snapshot(items)
        })
    }

    #[test]
    fn the_filter_finds_names_and_hides_checked_items() {
        let found = |filter: &ItemFilter| -> Vec<String> {
            let shelf = shelf(&[("Eclair", true), ("Donut", false)], Vec::new());
            let items = shelf.items().filter(|item| filter.shows(item));
            items.map(|item| item.name.to_string()).collect()
        };
        assert_eq!(found(&ItemFilter::new(" ÉCL", false)), ["Eclair"]);
        assert_eq!(found(&ItemFilter::new("", true)), ["Donut"]);

        let nested = shelf(&[], vec![snapshot(&[("Eclair", true)])]);
        assert!(ItemFilter::new("ecl", false).shows_shelf(&nested));
        assert!(!ItemFilter::new("ecl", true).shows_shelf(&nested));
        assert!(ItemFilter::new("", true).shows_shelf(&nested));
    }

    #[test]
    fn only_what_changes_is_new_after_a_check() {
        let names: Vec<_> = (0..GROUP_SIZE + 1).map(|n| n.to_string()).collect();
        let items: Vec<_> = names.iter().map(|name| (name.as_str(), false)).collect();
        let nested = |x| InventoryCollectionSnapshot {
            children: vec![snapshot(&[("x", x)])],
            ..snapshot(&items)
        };
        let content = |x| [nested(x), snapshot(&[("y", false)])];
        let before = Shelf::all(&content(false));
        let mut after = before.clone();
        set_checked(&mut after, "50", true);
        assert_eq!(after[0].progress.checked, 1);
        assert!(after[0] != before[0] && after[1] == before[1]);
        assert!(after[0].groups[0] == before[0].groups[0]);
        assert!(after[0].groups[1] != before[0].groups[1]);
        assert!(after[0].children == before[0].children);

        // The server knows the check below, but not the first one
        update(&mut after, &content(true));
        assert_eq!(
            progress_of(&after),
            Progress {
                checked: 1,
                total: 53
            }
        );
        assert!(after[0].children[0].items().all(|item| item.checked));
        assert!(after[0].groups[0] == before[0].groups[0] && after[1] == before[1]);
        // Nothing is new, so nothing is drawn again
        let shown = after.clone();
        update(&mut after, &content(true));
        assert!(after == shown);
        set_checked(&mut after, "x", false);
        assert_eq!(after[0].progress.checked, 0);

        update(&mut after, &[snapshot(&[("z", true)])]);
        assert_eq!(
            progress_of(&after),
            Progress {
                checked: 1,
                total: 1
            }
        );
    }

    #[test]
    fn a_collection_is_chosen_with_everything_below_it() {
        let collections = [
            collection("a", None),
            collection("b", Some("a")),
            collection("c", Some("b")),
            collection("d", None),
            // Its parent is missing
            collection("e", Some("x")),
        ];
        let tree = CollectionTree::new(&collections);
        let ids = |parent| -> Vec<_> {
            let children = tree.children(parent).iter();
            children.map(|c| c.id.as_str()).collect()
        };
        assert_eq!(ids(None), ["a", "d", "e"]);
        assert_eq!(ids(Some("a")), ["b"]);

        let set = |ids: &[&str]| {
            ids.iter()
                .map(|id| (*id).to_string())
                .collect::<HashSet<_>>()
        };
        assert_eq!(tree.toggled(&tree.all(), "b", false), set(&["a", "d", "e"]));
        assert_eq!(
            tree.toggled(&set(&["d"]), "a", true),
            set(&["a", "b", "c", "d"])
        );
    }
}
