pub mod auth;
pub mod collection;
pub mod display_configuration;
pub mod hydra;
pub mod item;
pub mod user;

pub use auth::*;
pub use collection::*;
pub use display_configuration::*;
pub use hydra::*;
pub use item::*;
pub use user::*;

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
