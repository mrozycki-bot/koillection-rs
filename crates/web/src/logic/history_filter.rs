//! Filters and page of the history, which are part of its address.

use koillection_shared::Feature;
use serde::{Deserialize, Serialize};

/// Values and labels of the actions.
pub const TYPES: [(&str, &str); 2] = [("create", "Create"), ("delete", "Delete")];

/// Values and labels of the kinds of objects, and the feature that they belong to.
pub const CLASSES: [(&str, &str, Option<Feature>); 11] = [
    ("collection", "Collection", None),
    ("item", "Item", None),
    ("tag", "Tag", Some(Feature::Tags)),
    ("tag_category", "Tag Category", Some(Feature::Tags)),
    ("wishlist", "Wishlist", Some(Feature::Wishlists)),
    ("wish", "Wish", Some(Feature::Wishlists)),
    ("album", "Album", Some(Feature::Albums)),
    ("photo", "Photo", Some(Feature::Albums)),
    ("inventory", "Inventory", None),
    ("template", "Template", None),
    ("choice_list", "Choice List", None),
];

/// The query of the address. Lists are separated by commas. All fields are texts, so that one odd
/// value does not make the others unreadable.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryQuery {
    #[serde(skip_serializing_if = "String::is_empty")]
    term: String,
    #[serde(rename = "type", skip_serializing_if = "String::is_empty")]
    types: String,
    #[serde(rename = "objectClass", skip_serializing_if = "String::is_empty")]
    classes: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    page: String,
}

/// What the history shows. Empty lists do not filter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryFilter {
    pub term: String,
    pub types: Vec<&'static str>,
    pub classes: Vec<&'static str>,
}

impl HistoryQuery {
    pub fn new(filter: &HistoryFilter, page: usize) -> Self {
        Self {
            term: filter.term.clone(),
            types: filter.types.join(","),
            classes: filter.classes.join(","),
            page: if page > 1 {
                page.to_string()
            } else {
                String::new()
            },
        }
    }

    pub fn filter(&self) -> HistoryFilter {
        HistoryFilter {
            term: self.term.trim().to_string(),
            types: chosen(&self.types, TYPES.iter().map(|(value, _)| *value)),
            classes: chosen(&self.classes, CLASSES.iter().map(|(value, ..)| *value)),
        }
    }

    pub fn page(&self) -> usize {
        self.page.parse().unwrap_or(1).max(1)
    }
}

/// The known values that are in the list, in the order of `known`.
fn chosen(list: &str, known: impl Iterator<Item = &'static str>) -> Vec<&'static str> {
    known
        .filter(|value| list.split(',').any(|entry| entry.trim() == *value))
        .collect()
}

/// Adds the value to the list, or removes it.
pub fn toggle(values: &mut Vec<&'static str>, value: &'static str) {
    if values.contains(&value) {
        values.retain(|other| *other != value);
    } else {
        values.push(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(term: &str, types: &str, classes: &str, page: &str) -> HistoryQuery {
        HistoryQuery {
            term: term.to_string(),
            types: types.to_string(),
            classes: classes.to_string(),
            page: page.to_string(),
        }
    }

    #[test]
    fn the_address_keeps_filters_and_page() {
        let mut filter = HistoryFilter {
            term: "100%".to_string(),
            ..HistoryFilter::default()
        };
        toggle(&mut filter.types, "delete");
        toggle(&mut filter.classes, "tag");
        toggle(&mut filter.classes, "item");
        let address = HistoryQuery::new(&filter, 3);
        assert_eq!(address, query("100%", "delete", "tag,item", "3"));
        assert_eq!(address.page(), 3);
        assert_eq!(address.filter().classes, ["item", "tag"]);

        toggle(&mut filter.classes, "tag");
        assert_eq!(filter.classes, ["item"]);
        assert_eq!(
            HistoryQuery::new(&HistoryFilter::default(), 1),
            HistoryQuery::default()
        );
    }

    #[test]
    fn single_and_unknown_values_can_be_read() {
        let address = query(" Dune ", "create", "item,nonsense", "abc");
        let filter = address.filter();
        assert_eq!(filter.term, "Dune");
        assert_eq!(filter.types, ["create"]);
        assert_eq!(filter.classes, ["item"]);
        assert_eq!(address.page(), 1);
        assert_eq!(query("", "", "", "0").page(), 1);
    }
}
