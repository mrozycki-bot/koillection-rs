pub mod admin;
pub mod album;
pub mod auth;
pub mod choice_list;
pub mod collection;
pub mod datum;
pub mod delete_impact;
pub mod display_configuration;
pub mod features;
pub mod github_pages;
pub mod hydra;
pub mod inventory;
pub mod item;
pub mod loan;
pub mod log;
pub mod oidc;
pub mod scraper;
pub mod search;
pub mod shared;
pub mod statistics;
pub mod tag;
pub mod template;
pub mod tools;
pub mod user;
pub mod wishlist;

pub use admin::*;
pub use album::*;
pub use auth::*;
pub use choice_list::*;
pub use collection::*;
pub use datum::*;
pub use delete_impact::*;
pub use display_configuration::*;
pub use features::*;
pub use github_pages::*;
pub use hydra::*;
pub use inventory::*;
pub use item::*;
pub use loan::*;
pub use log::*;
pub use oidc::*;
pub use scraper::*;
pub use search::*;
pub use shared::*;
pub use statistics::*;
pub use tag::*;
pub use template::*;
pub use tools::*;
pub use user::*;
pub use wishlist::*;

use serde::{Deserialize, Deserializer};

/// Deserializes a tri-state nullable JSON field:
/// - field omitted -> `None` (via `#[serde(default)]`)
/// - field set to `null` -> `Some(None)`
/// - field set to a value -> `Some(Some(v))`
pub fn deserialize_nullable<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[cfg(test)]
mod tests {
    use std::fmt::Debug;

    use serde::{de::DeserializeOwned, Serialize};
    use serde_json::{json, Value};

    use super::*;

    /// An unchanged field must be left out, because the server clears a field that is `null`.
    fn assert_default_is_empty<T: Default + Serialize>() {
        assert_eq!(
            serde_json::to_value(T::default()).unwrap(),
            json!({}),
            "{}",
            std::any::type_name::<T>()
        );
    }

    /// A field set to `Some(None)` must reach the server as `null` and be read back as `Some(None)`.
    fn assert_null_round_trips<T: Serialize + DeserializeOwned + Debug>(nulls: Value) {
        let request: T = serde_json::from_value(nulls.clone()).unwrap();
        assert_eq!(serde_json::to_value(&request).unwrap(), nulls);
    }

    #[test]
    fn default_update_requests_serialize_to_an_empty_object() {
        assert_default_is_empty::<CollectionUpdateRequest>();
        assert_default_is_empty::<DisplayConfigurationPatch>();
        assert_default_is_empty::<ItemUpdateRequest>();
        assert_default_is_empty::<TagUpdateRequest>();
        assert_default_is_empty::<TagCategoryUpdateRequest>();
        assert_default_is_empty::<WishlistUpdateRequest>();
        assert_default_is_empty::<WishUpdateRequest>();
        assert_default_is_empty::<AlbumUpdateRequest>();
        assert_default_is_empty::<PhotoUpdateRequest>();
        assert_default_is_empty::<LoanUpdateRequest>();
        assert_default_is_empty::<DatumUpdateRequest>();
        assert_default_is_empty::<FieldUpdateRequest>();
    }

    #[test]
    fn cleared_fields_serialize_to_null_and_round_trip() {
        assert_null_round_trips::<CollectionUpdateRequest>(
            json!({"parent": null, "itemsDefaultTemplate": null}),
        );
        assert_null_round_trips::<DisplayConfigurationPatch>(
            json!({"label": null, "sortingProperty": null, "sortingType": null, "columns": null}),
        );
        assert_null_round_trips::<ItemUpdateRequest>(json!({"description": null}));
        assert_null_round_trips::<TagUpdateRequest>(json!({"description": null, "category": null}));
        assert_null_round_trips::<TagCategoryUpdateRequest>(json!({"description": null}));
        assert_null_round_trips::<WishlistUpdateRequest>(json!({"parent": null}));
        assert_null_round_trips::<WishUpdateRequest>(
            json!({"url": null, "price": null, "currency": null, "comment": null}),
        );
        assert_null_round_trips::<AlbumUpdateRequest>(json!({"parent": null}));
        assert_null_round_trips::<PhotoUpdateRequest>(
            json!({"comment": null, "place": null, "takenAt": null}),
        );
        assert_null_round_trips::<LoanUpdateRequest>(json!({"returnedAt": null}));
    }

    #[test]
    fn some_none_is_null_and_none_is_missing() {
        let request = CollectionUpdateRequest {
            parent: Some(None),
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            json!({"parent": null})
        );

        let read: CollectionUpdateRequest =
            serde_json::from_value(json!({"parent": null})).unwrap();
        assert_eq!(read.parent, Some(None));
        assert_eq!(read.items_default_template, None);
    }
}
