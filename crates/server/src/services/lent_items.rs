//! The mark "Lent" in lists of items.

use std::collections::HashSet;

use koillection_shared::ItemDto;
use serde::Deserialize;
use sqlx::PgPool;

use crate::api::error::ApiError;
use crate::models::user::UserRow;

/// The parameter with which the web app asks for the mark. Not part of the Legacy API, and shared
/// pages ignore it: visitors must not learn about loans.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct LoansQuery {
    #[serde(default, rename = "withLoans")]
    pub with_loans: bool,
}

/// Sets `lent` on all `items` with one query, unless `owner` has switched loans off.
pub async fn add_lent_marks(
    pool: &PgPool,
    owner: &UserRow,
    items: &mut [ItemDto],
) -> Result<(), ApiError> {
    if items.is_empty() || !owner.features().loans {
        return Ok(());
    }
    let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
    // The type of the ids matters: with `text[]` the index could not be used
    let lent: Vec<String> = sqlx::query_scalar(
        "SELECT item_id FROM koi_loan \
         WHERE item_id = ANY($1::bpchar[]) AND owner_id = $2 AND returned_at IS NULL",
    )
    .bind(&ids)
    .bind(owner.id.trim())
    .fetch_all(pool)
    .await
    .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    let lent: HashSet<&str> = lent.iter().map(|id| id.trim()).collect();
    for item in items {
        item.lent = Some(lent.contains(item.id.as_str()));
    }
    Ok(())
}
