pub mod admin;
pub mod album;
pub mod auth;
pub mod choice_list;
pub mod collection;
pub mod datum;
pub mod display_configuration;
pub mod github_pages;
pub mod hydra;
pub mod inventory;
pub mod item;
pub mod loan;
pub mod log;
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
pub use display_configuration::*;
pub use github_pages::*;
pub use hydra::*;
pub use inventory::*;
pub use item::*;
pub use loan::*;
pub use log::*;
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
