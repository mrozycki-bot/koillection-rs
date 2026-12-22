use anyhow::Context;
use chrono::NaiveDateTime;
use sqlx::PgPool;
use uuid::Uuid;

use crate::services::logging::{
    CLASS_ALBUM, CLASS_CHOICE_LIST, CLASS_COLLECTION, CLASS_INVENTORY, CLASS_ITEM, CLASS_PHOTO,
    CLASS_TAG, CLASS_TAG_CATEGORY, CLASS_TEMPLATE, CLASS_WISH, CLASS_WISHLIST,
};

#[derive(Debug, Clone, Copy, Default)]
pub struct RegenerateLogsReport {
    pub created_logs: usize,
    pub updated_delete_logs: u64,
}

#[derive(Debug, sqlx::FromRow)]
struct EntityLogSeed {
    id: String,
    owner_id: Option<String>,
    label: String,
    created_at: NaiveDateTime,
}

/// Entity tables and their Legacy PHP `App\Entity\*` FQCNs matching `RegenerateLogsCommand.php`.
const LOGGABLE_TABLES: [(&str, &str, &str); 11] = [
    ("koi_collection", "title", CLASS_COLLECTION),
    ("koi_item", "name", CLASS_ITEM),
    ("koi_wishlist", "name", CLASS_WISHLIST),
    ("koi_wish", "name", CLASS_WISH),
    ("koi_album", "title", CLASS_ALBUM),
    ("koi_photo", "title", CLASS_PHOTO),
    ("koi_tag", "label", CLASS_TAG),
    ("koi_tag_category", "label", CLASS_TAG_CATEGORY),
    ("koi_template", "name", CLASS_TEMPLATE),
    ("koi_choice_list", "name", CLASS_CHOICE_LIST),
    ("koi_inventory", "name", CLASS_INVENTORY),
];

/// Rebuilds missing `create` entries in `koi_log` with `App\Entity\*` `object_class` for all
/// existing entities, then sets `object_deleted = TRUE` on all logs whose `object_id` has a
/// `delete` log (matching `RegenerateLogsCommand.php`).
pub async fn run_regenerate_logs(pool: &PgPool) -> anyhow::Result<RegenerateLogsReport> {
    let mut tx = pool
        .begin()
        .await
        .context("Failed to start transaction for regenerate-logs")?;

    let mut report = RegenerateLogsReport::default();

    for (table, label_col, object_class) in LOGGABLE_TABLES {
        let query = format!(
            "SELECT e.id, e.owner_id, e.{label_col} AS label, e.created_at \
             FROM {table} e \
             WHERE NOT EXISTS ( \
                 SELECT 1 FROM koi_log l \
                 WHERE l.type = 'create' AND l.object_id = e.id \
             )"
        );

        let missing_rows = sqlx::query_as::<_, EntityLogSeed>(&query)
            .fetch_all(&mut *tx)
            .await
            .with_context(|| format!("Failed to query missing logs for {table}"))?;

        for row in missing_rows {
            let log_id = Uuid::now_v7().to_string();
            let obj_id = row.id.trim().to_string();
            let owner_id = row.owner_id.as_deref().map(str::trim);

            sqlx::query(
                "INSERT INTO koi_log (id, owner_id, type, logged_at, object_id, object_label, object_class, object_deleted) \
                 VALUES ($1, $2, 'create', $3, $4, $5, $6, FALSE)",
            )
            .bind(&log_id)
            .bind(owner_id)
            .bind(row.created_at)
            .bind(&obj_id)
            .bind(&row.label)
            .bind(object_class)
            .execute(&mut *tx)
            .await
            .with_context(|| format!("Failed to insert create log for {table} {obj_id}"))?;

            report.created_logs += 1;
        }
    }

    let updated = sqlx::query(
        "UPDATE koi_log \
         SET object_deleted = TRUE \
         WHERE object_deleted = FALSE \
           AND object_id IN (SELECT DISTINCT object_id FROM koi_log WHERE type = 'delete')",
    )
    .execute(&mut *tx)
    .await
    .context("Failed to update object_deleted flags on koi_log")?;

    report.updated_delete_logs = updated.rows_affected();

    tx.commit()
        .await
        .context("Failed to commit regenerate-logs transaction")?;

    Ok(report)
}
