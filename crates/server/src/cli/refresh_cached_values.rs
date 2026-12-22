use anyhow::Context;
use sqlx::PgPool;

use crate::services::cached_values::{
    recompute_user_albums_cached_values, recompute_user_collections_cached_values,
    recompute_user_wishlists_cached_values,
};

#[derive(Debug, Clone, Copy)]
pub struct RefreshCachedValuesReport {
    pub users_refreshed: usize,
    pub collections_refreshed: i64,
    pub wishlists_refreshed: i64,
    pub albums_refreshed: i64,
}

/// Recomputes `cached_values` JSON for all users' collections, wishlists, and albums.
pub async fn run_refresh_cached_values(pool: &PgPool) -> anyhow::Result<RefreshCachedValuesReport> {
    let user_ids: Vec<String> = sqlx::query_scalar("SELECT id FROM koi_user")
        .fetch_all(pool)
        .await
        .context("Failed to fetch users for refresh-cached-values")?;

    let mut tx = pool
        .begin()
        .await
        .context("Failed to start transaction for refresh-cached-values")?;

    for uid in &user_ids {
        let trimmed = uid.trim();
        recompute_user_collections_cached_values(&mut tx, trimmed)
            .await
            .map_err(|err| {
                anyhow::anyhow!(
                    "Failed to refresh collections for {trimmed}: {}",
                    err.detail
                )
            })?;
        recompute_user_wishlists_cached_values(&mut tx, trimmed)
            .await
            .map_err(|err| {
                anyhow::anyhow!("Failed to refresh wishlists for {trimmed}: {}", err.detail)
            })?;
        recompute_user_albums_cached_values(&mut tx, trimmed)
            .await
            .map_err(|err| {
                anyhow::anyhow!("Failed to refresh albums for {trimmed}: {}", err.detail)
            })?;
    }

    let collections_refreshed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM koi_collection")
        .fetch_one(&mut *tx)
        .await
        .context("Failed to count koi_collection rows")?;
    let wishlists_refreshed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM koi_wishlist")
        .fetch_one(&mut *tx)
        .await
        .context("Failed to count koi_wishlist rows")?;
    let albums_refreshed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM koi_album")
        .fetch_one(&mut *tx)
        .await
        .context("Failed to count koi_album rows")?;

    tx.commit()
        .await
        .context("Failed to commit refresh-cached-values transaction")?;

    Ok(RefreshCachedValuesReport {
        users_refreshed: user_ids.len(),
        collections_refreshed,
        wishlists_refreshed,
        albums_refreshed,
    })
}
