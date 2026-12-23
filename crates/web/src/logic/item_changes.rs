//! Requests of the item form.

use std::collections::HashSet;

use koillection_shared::{
    collection_iri, item_iri, tag_iri, ItemCreateRequest, ItemDto, ItemUpdateRequest,
};

use crate::logic::changes::{changed, changed_source, changed_text, linked_id, non_blank};

/// An item as the server has it.
#[derive(Clone, PartialEq)]
pub struct SavedItem {
    pub item: ItemDto,
    pub tag_ids: Vec<String>,
    pub related_ids: Vec<String>,
}

/// Values of the item form.
pub struct ItemInput {
    pub name: String,
    pub quantity: i32,
    pub description: String,
    pub collection_id: String,
    pub visibility: String,
    pub delete_image: bool,
    /// `None` while tags are switched off: the form does not show them, and must not change them.
    pub tag_ids: Option<Vec<String>>,
    pub related_ids: Vec<String>,
    /// Set only when the form was filled in by scraping, so that other edits keep the old address.
    pub scraped_from_url: Option<String>,
}

impl ItemInput {
    pub fn create_request(&self) -> ItemCreateRequest {
        ItemCreateRequest {
            name: self.name.clone(),
            quantity: Some(self.quantity),
            description: non_blank(&self.description),
            collection: collection_iri(&self.collection_id),
            visibility: Some(self.visibility.clone()),
            tags: self.changed_tags(&[]),
            related_items: changed_ids(&[], &self.related_ids, item_iri),
            scraped_from_url: self.scraped_from_url.clone(),
        }
    }

    fn changed_tags(&self, saved: &[String]) -> Option<Vec<String>> {
        changed_ids(saved, self.tag_ids.as_deref()?, tag_iri)
    }

    /// Only what differs from the saved item.
    pub fn update_request(&self, saved: &SavedItem) -> ItemUpdateRequest {
        let item = &saved.item;
        ItemUpdateRequest {
            name: changed(&item.name, &self.name),
            quantity: changed(&item.quantity, &self.quantity),
            description: changed_text(item.description.as_deref(), &self.description),
            collection: changed(
                linked_id(Some(&item.collection)),
                self.collection_id.as_str(),
            )
            .filter(|id| !id.is_empty())
            .map(|id| collection_iri(&id)),
            visibility: changed(&item.visibility, &self.visibility),
            delete_image: self.delete_image.then_some(true),
            tags: self.changed_tags(&saved.tag_ids),
            related_items: changed_ids(&saved.related_ids, &self.related_ids, item_iri),
            scraped_from_url: changed_source(
                item.scraped_from_url.as_deref(),
                self.scraped_from_url.as_deref(),
            ),
        }
    }
}

/// The complete new list of links, or `None` if it links to the same entries as before.
fn changed_ids(
    saved: &[String],
    now: &[String],
    to_iri: impl Fn(&str) -> String,
) -> Option<Vec<String>> {
    let is_same = saved.iter().collect::<HashSet<_>>() == now.iter().collect::<HashSet<_>>();
    (!is_same).then(|| now.iter().map(|id| to_iri(id)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    fn saved() -> SavedItem {
        SavedItem {
            item: serde_json::from_value(json!({
                "id": "1", "name": "Dune", "quantity": 2, "description": " Sand ",
                "collection": "/api/collections/9", "owner": "", "seenCounter": 0,
                "visibility": "public", "finalVisibility": "public", "createdAt": ""
            }))
            .unwrap(),
            tag_ids: ids(&["a", "b"]),
            related_ids: ids(&["x"]),
        }
    }

    fn input() -> ItemInput {
        ItemInput {
            name: "Dune".to_string(),
            quantity: 2,
            description: " Sand ".to_string(),
            collection_id: "9".to_string(),
            visibility: "public".to_string(),
            delete_image: false,
            tag_ids: Some(ids(&["b", "a"])),
            related_ids: ids(&["x"]),
            scraped_from_url: None,
        }
    }

    fn update(input: ItemInput) -> serde_json::Value {
        serde_json::to_value(input.update_request(&saved())).unwrap()
    }

    #[test]
    fn an_untouched_form_changes_nothing() {
        assert_eq!(update(input()), json!({}));
    }

    #[test]
    fn a_rename_sends_only_the_name() {
        let renamed = ItemInput {
            name: "Arrakis".to_string(),
            ..input()
        };
        assert_eq!(update(renamed), json!({"name": "Arrakis"}));
    }

    #[test]
    fn removed_tags_and_related_items_are_sent_as_lists() {
        let emptied = ItemInput {
            description: String::new(),
            tag_ids: Some(ids(&["b"])),
            related_ids: Vec::new(),
            ..input()
        };
        assert_eq!(
            update(emptied),
            json!({"description": null, "tags": ["/api/tags/b"], "relatedItems": []})
        );
        let last_tag = ItemInput {
            tag_ids: Some(Vec::new()),
            ..input()
        };
        assert_eq!(update(last_tag), json!({"tags": []}));
    }

    #[test]
    fn no_tags_are_sent_while_they_are_switched_off() {
        let renamed = || ItemInput {
            name: "Arrakis".to_string(),
            tag_ids: None,
            ..input()
        };
        assert_eq!(update(renamed()), json!({"name": "Arrakis"}));
        assert_eq!(renamed().create_request().tags, None);
    }

    #[test]
    fn the_source_address_is_sent_only_after_scraping() {
        let mut saved = saved();
        saved.item.scraped_from_url = Some("https://a.b".to_string());
        let update = |address: Option<&str>| {
            let input = ItemInput {
                scraped_from_url: address.map(str::to_string),
                ..input()
            };
            serde_json::to_value(input.update_request(&saved)).unwrap()
        };
        assert_eq!(update(None), json!({}));
        assert_eq!(update(Some("https://a.b")), json!({}));
        assert_eq!(
            update(Some("https://c.d")),
            json!({"scrapedFromUrl": "https://c.d"})
        );
    }

    #[test]
    fn a_new_item_has_all_values() {
        let request = input().create_request();
        assert_eq!(request.collection, "/api/collections/9");
        assert_eq!(request.tags, Some(ids(&["/api/tags/b", "/api/tags/a"])));
    }
}
