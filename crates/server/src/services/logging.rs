use chrono::Utc;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::api::error::ApiError;

pub const CLASS_COLLECTION: &str = r"App\Entity\Collection";
pub const CLASS_ITEM: &str = r"App\Entity\Item";
pub const CLASS_TEMPLATE: &str = r"App\Entity\Template";
pub const CLASS_CHOICE_LIST: &str = r"App\Entity\ChoiceList";
pub const CLASS_TAG: &str = r"App\Entity\Tag";
pub const CLASS_TAG_CATEGORY: &str = r"App\Entity\TagCategory";
pub const CLASS_WISHLIST: &str = r"App\Entity\Wishlist";
pub const CLASS_WISH: &str = r"App\Entity\Wish";
pub const CLASS_ALBUM: &str = r"App\Entity\Album";
pub const CLASS_PHOTO: &str = r"App\Entity\Photo";
pub const CLASS_INVENTORY: &str = r"App\Entity\Inventory";

/// Records a `create` entry in `koi_log` using Legacy PHP FQCN `object_class`.
pub async fn log_create(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
    object_id: &str,
    object_label: &str,
    object_class: &str,
) -> Result<(), ApiError> {
    let log_id = Uuid::now_v7().to_string();
    let now = Utc::now().naive_utc();

    sqlx::query(
        "INSERT INTO koi_log (id, owner_id, type, logged_at, object_id, object_label, object_class, object_deleted) \
         VALUES ($1, $2, 'create', $3, $4, $5, $6, FALSE)",
    )
    .bind(&log_id)
    .bind(owner_id)
    .bind(now)
    .bind(object_id)
    .bind(object_label)
    .bind(object_class)
    .execute(&mut **tx)
    .await
    .map_err(|err| ApiError::internal(format!("Failed to write create log: {err}")))?;

    Ok(())
}

/// Records a `delete` entry in `koi_log` and marks `object_deleted = TRUE` across all prior
/// `koi_log` rows for `object_id` (matching Legacy PHP `LoggableListener::postRemove`).
pub async fn log_delete(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: &str,
    object_id: &str,
    object_label: &str,
    object_class: &str,
) -> Result<(), ApiError> {
    let log_id = Uuid::now_v7().to_string();
    let now = Utc::now().naive_utc();

    sqlx::query(
        "INSERT INTO koi_log (id, owner_id, type, logged_at, object_id, object_label, object_class, object_deleted) \
         VALUES ($1, $2, 'delete', $3, $4, $5, $6, TRUE)",
    )
    .bind(&log_id)
    .bind(owner_id)
    .bind(now)
    .bind(object_id)
    .bind(object_label)
    .bind(object_class)
    .execute(&mut **tx)
    .await
    .map_err(|err| ApiError::internal(format!("Failed to write delete log: {err}")))?;

    sqlx::query("UPDATE koi_log SET object_deleted = TRUE WHERE object_id = $1")
        .bind(object_id)
        .execute(&mut **tx)
        .await
        .map_err(|err| ApiError::internal(format!("Failed to update log object_deleted: {err}")))?;

    Ok(())
}
