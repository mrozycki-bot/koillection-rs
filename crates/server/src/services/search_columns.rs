//! Fills the normalized columns that search uses, once for each database.
//!
//! Databases of Koillection before 1.9.1 do not have these columns. Migration 0003 adds them, but
//! SQL cannot remove accents like [`SearchNormalizer`], so it leaves values that search never finds.

use std::time::Duration;

use chrono::Utc;
use koillection_shared::{DatumType, SearchNormalizer};
use sqlx::PgPool;

use crate::services::datum_validation::compute_normalized_value;

/// Name of the row in `koi_data_upgrade` that says that all columns are filled.
pub const SEARCH_COLUMNS_UPGRADE: &str = "search-columns";

const BATCH_SIZE: i64 = 500;

/// Length of the normalized columns that are not `TEXT`.
const MAX_NAME_CHARS: usize = 255;

struct SearchColumn {
    table: &'static str,
    source: &'static str,
    normalized: &'static str,
    /// The SQL expression for the type of a field value, or NULL.
    datum_type: &'static str,
}

const fn name_column(
    table: &'static str,
    source: &'static str,
    normalized: &'static str,
) -> SearchColumn {
    SearchColumn {
        table,
        source,
        normalized,
        datum_type: "NULL",
    }
}

const COLUMNS: [SearchColumn; 6] = [
    name_column("koi_collection", "title", "normalized_title"),
    name_column("koi_item", "name", "normalized_name"),
    name_column("koi_tag", "label", "normalized_label"),
    name_column("koi_album", "title", "normalized_title"),
    name_column("koi_wishlist", "name", "normalized_name"),
    SearchColumn {
        table: "koi_datum",
        source: "value",
        normalized: "normalized_value",
        datum_type: "type",
    },
];

/// Calculates the value of a normalized column in the same way as saving does.
fn normalized(datum_type: Option<&str>, source: Option<&str>) -> Option<String> {
    match datum_type {
        Some(datum_type) => {
            compute_normalized_value(datum_type.parse().unwrap_or(DatumType::Text), source)
        }
        // "ß" becomes "ss", so the result can be longer than the column
        None => source.map(|name| {
            SearchNormalizer::normalize(name)
                .chars()
                .take(MAX_NAME_CHARS)
                .collect()
        }),
    }
}

/// Corrects the normalized columns, unless that was already completed for this database.
///
/// The server already runs meanwhile. Until this is done, search can miss names with accents.
pub async fn fill_search_columns_once(pool: PgPool) {
    match fill_if_needed(&pool).await {
        Ok(None) => {}
        Ok(Some(corrected)) => {
            tracing::info!(corrected, "Prepared all names and values for search")
        }
        Err(err) => tracing::error!(
            error = %err,
            "Failed to prepare all names and values for search. The next start continues."
        ),
    }
}

/// Returns the number of corrected values, or `None` if nothing had to be checked.
async fn fill_if_needed(pool: &PgPool) -> sqlx::Result<Option<u64>> {
    let completed: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM koi_data_upgrade WHERE name = $1)")
            .bind(SEARCH_COLUMNS_UPGRADE)
            .fetch_one(pool)
            .await?;
    if completed {
        return Ok(None);
    }

    let mut corrected = 0;
    for column in &COLUMNS {
        corrected += fill_column(pool, column).await?;
    }
    // Only now: after an interruption, the next start checks all rows again and corrects the rest
    sqlx::query(
        "INSERT INTO koi_data_upgrade (name, completed_at) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(SEARCH_COLUMNS_UPGRADE)
    .bind(Utc::now().naive_utc())
    .execute(pool)
    .await?;
    Ok(Some(corrected))
}

/// Values of the rows to correct, one list for each column of the table.
#[derive(Default)]
struct Corrections {
    ids: Vec<String>,
    datum_types: Vec<Option<String>>,
    sources: Vec<Option<String>>,
    normalized: Vec<Option<String>>,
}

async fn fill_column(pool: &PgPool, column: &SearchColumn) -> sqlx::Result<u64> {
    let SearchColumn {
        table,
        source,
        normalized: target,
        datum_type,
    } = column;
    // Without the cast, PostgreSQL compares the IDs as TEXT and does not use the primary key
    let select_sql = format!(
        "SELECT id, {datum_type}::text, {source}, {target} FROM {table} \
         WHERE id > $1::char(36) ORDER BY id LIMIT {BATCH_SIZE}"
    );
    // Skips rows that changed since they were read. Saving has filled the column for those.
    let update_sql = format!(
        "UPDATE {table} t SET {target} = n.normalized \
         FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[]) \
              AS n (id, datum_type, source, normalized) \
         WHERE t.id = n.id::char(36) \
           AND t.{source} IS NOT DISTINCT FROM n.source \
           AND {datum_type}::text IS NOT DISTINCT FROM n.datum_type"
    );

    let mut corrected = 0;
    let mut last_id = String::new();
    loop {
        type Row = (String, Option<String>, Option<String>, Option<String>);
        let rows: Vec<Row> = sqlx::query_as(&select_sql)
            .bind(&last_id)
            .fetch_all(pool)
            .await?;
        let Some((id, ..)) = rows.last() else {
            return Ok(corrected);
        };
        last_id.clone_from(id);

        let mut corrections = Corrections::default();
        for (id, datum_type, source, stored) in rows {
            let expected = normalized(datum_type.as_deref(), source.as_deref());
            if stored != expected {
                corrections.ids.push(id);
                corrections.datum_types.push(datum_type);
                corrections.sources.push(source);
                corrections.normalized.push(expected);
            }
        }
        if !corrections.ids.is_empty() {
            corrected += save_corrections(pool, &update_sql, &corrections).await?;
        }
    }
}

async fn save_corrections(
    pool: &PgPool,
    update_sql: &str,
    corrections: &Corrections,
) -> sqlx::Result<u64> {
    loop {
        let mut tx = pool.begin().await?;
        // Gives up before PostgreSQL looks for deadlocks (after 1 second by default). Otherwise it
        // could cancel the request of a user that changes the same rows in another order.
        sqlx::query("SET LOCAL lock_timeout = '500ms'")
            .execute(&mut *tx)
            .await?;
        let result = sqlx::query(update_sql)
            .bind(&corrections.ids)
            .bind(&corrections.datum_types)
            .bind(&corrections.sources)
            .bind(&corrections.normalized)
            .execute(&mut *tx)
            .await;
        match result {
            Ok(done) => {
                tx.commit().await?;
                return Ok(done.rows_affected());
            }
            Err(err) if is_lock_timeout(&err) => {
                tx.rollback().await?;
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            Err(err) => return Err(err),
        }
    }
}

fn is_lock_timeout(err: &sqlx::Error) -> bool {
    err.as_database_error()
        .and_then(|err| err.code())
        .is_some_and(|code| code == "55P03")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_names_and_field_values_as_saving_does() {
        assert_eq!(normalized(None, Some("Éclair")).as_deref(), Some("eclair"));
        assert_eq!(
            normalized(Some("text"), Some("Éclair")).as_deref(),
            Some("eclair")
        );
        for list in ["list", "choice-list"] {
            assert_eq!(
                normalized(Some(list), Some(r#"["\u00c9clair", "B"]"#)).as_deref(),
                Some(r#"["eclair","b"]"#)
            );
        }
        assert_eq!(normalized(Some("image"), None), None);
        assert_eq!(normalized(None, None), None);
    }

    #[test]
    fn shortens_names_but_not_field_values_that_become_too_long() {
        let source = "ß".repeat(200);
        assert_eq!(normalized(None, Some(&source)), Some("s".repeat(255)));
        assert_eq!(
            normalized(Some("textarea"), Some(&source)),
            Some("s".repeat(400))
        );
    }
}
