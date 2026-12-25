use std::collections::HashSet;

use anyhow::{bail, Context};
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use futures_util::TryStreamExt;
use serde_json::Value;
use sqlx::mysql::{MySqlPoolOptions, MySqlRow};
use sqlx::postgres::PgPoolOptions;
use sqlx::{Postgres, QueryBuilder, Row, ValueRef};

use crate::services::search_columns::SEARCH_COLUMNS_UPGRADE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PgColType {
    Text,
    Bool,
    SmallInt,
    Int,
    BigInt,
    Float8,
    Json,
    Timestamp,
    Date,
    Bytea,
}

#[derive(Debug, Clone)]
pub struct PgColumnMeta {
    pub name: String,
    pub col_type: PgColType,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedForeignKey {
    pub table_name: String,
    pub constraint_name: String,
    pub constraint_def: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MigratedValue {
    Null(PgColType),
    Text(String),
    Bool(bool),
    SmallInt(i16),
    Int(i32),
    BigInt(i64),
    Float8(f64),
    Json(Value),
    Timestamp(NaiveDateTime),
    Date(NaiveDate),
    Bytea(Vec<u8>),
}

#[derive(Debug, Clone)]
pub struct TableMigrationStat {
    pub table: String,
    pub rows: i64,
}

#[derive(Debug, Clone)]
pub struct MigrateFromMysqlReport {
    pub tables: Vec<TableMigrationStat>,
    pub foreign_keys_recreated: usize,
    pub sequences_reset: usize,
}

/// Maps a PostgreSQL `information_schema.columns.data_type` string to `PgColType`.
pub fn classify_pg_data_type(data_type: &str) -> PgColType {
    match data_type.to_ascii_lowercase().as_str() {
        "boolean" => PgColType::Bool,
        "smallint" => PgColType::SmallInt,
        "integer" => PgColType::Int,
        "bigint" => PgColType::BigInt,
        "double precision" | "real" => PgColType::Float8,
        "json" | "jsonb" => PgColType::Json,
        "timestamp without time zone" | "timestamp with time zone" => PgColType::Timestamp,
        "date" => PgColType::Date,
        "bytea" => PgColType::Bytea,
        _ => PgColType::Text,
    }
}

/// Quotes a PostgreSQL identifier safely (`"name"`).
pub fn quote_pg_ident(ident: &str) -> String {
    format!("\"{}\"", ident.replace('"', "\"\""))
}

/// Quotes a MySQL identifier safely (`` `name` ``).
pub fn quote_mysql_ident(ident: &str) -> String {
    format!("`{}`", ident.replace('`', "``"))
}

/// Builds `ALTER TABLE ... DROP CONSTRAINT ...` DDL for a saved FK.
pub fn build_drop_fk_sql(fk: &SavedForeignKey) -> String {
    format!(
        "ALTER TABLE {} DROP CONSTRAINT {}",
        quote_pg_ident(&fk.table_name),
        quote_pg_ident(&fk.constraint_name)
    )
}

/// Builds `ALTER TABLE ... ADD CONSTRAINT ...` DDL for a saved FK.
pub fn build_add_fk_sql(fk: &SavedForeignKey) -> String {
    format!(
        "ALTER TABLE {} ADD CONSTRAINT {} {}",
        quote_pg_ident(&fk.table_name),
        quote_pg_ident(&fk.constraint_name),
        fk.constraint_def
    )
}

/// Converts a MySQL integer (`TINYINT(1)` etc.) to PostgreSQL `BOOLEAN`.
pub fn mysql_int_to_bool(v: i64) -> bool {
    v != 0
}

/// Parses a MySQL string/boolean literal to `bool`.
pub fn parse_mysql_bool_str(s: &str) -> anyhow::Result<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "t" | "yes" => Ok(true),
        "0" | "false" | "f" | "no" | "" => Ok(false),
        other => bail!("Cannot convert MySQL string '{other}' to boolean"),
    }
}

/// Parses a MySQL JSON or LONGTEXT column value into `serde_json::Value`.
pub fn parse_mysql_json_str(s: &str) -> anyhow::Result<Value> {
    serde_json::from_str::<Value>(s).with_context(|| format!("Invalid JSON in MySQL column: {s}"))
}

/// Parses a MySQL datetime string (`YYYY-MM-DD HH:MM:SS[.fff]`) into `NaiveDateTime`.
pub fn parse_mysql_datetime_str(s: &str) -> anyhow::Result<NaiveDateTime> {
    let trimmed = s.trim();
    for fmt in [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
    ] {
        if let Ok(dt) = NaiveDateTime::parse_from_str(trimmed, fmt) {
            return Ok(dt);
        }
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Ok(dt.naive_utc());
    }
    bail!("Cannot parse MySQL datetime '{trimmed}'")
}

/// Migrates all `koi_*` tables from a MySQL/MariaDB database into a PostgreSQL database.
///
/// Steps (matching Legacy PHP `MigrateFromMysqlCommand.php`):
/// 1. Ensure PostgreSQL schema exists via idempotent SQLx migrations.
/// 2. Inside a PostgreSQL transaction:
///    - Query `pg_constraint` for all `koi_*` foreign keys (`contype = 'f'`), save their DDL, and drop them.
///    - Truncate all target `koi_*` tables.
///    - Batch-copy all rows from MySQL → PostgreSQL with MySQL→PostgreSQL type conversions.
///    - Reset any PostgreSQL serial/identity sequences (`setval`).
///    - Recreate all saved FK constraints.
///    - Validate row counts between MySQL and PostgreSQL for every table (rolling back on mismatch).
pub async fn run_migrate_from_mysql(
    mysql_url: &str,
    postgres_url: &str,
) -> anyhow::Result<MigrateFromMysqlReport> {
    let pg_pool = PgPoolOptions::new()
        .max_connections(8)
        .connect(postgres_url)
        .await
        .context("Failed to connect to target PostgreSQL database")?;

    tracing::info!("Ensuring PostgreSQL schema via idempotent migrations...");
    sqlx::migrate!("../../migrations")
        .run(&pg_pool)
        .await
        .context("Failed to run PostgreSQL migrations")?;

    let mysql_pool = MySqlPoolOptions::new()
        .max_connections(4)
        .connect(mysql_url)
        .await
        .context("Failed to connect to source MySQL/MariaDB database")?;

    // Discover target koi_* tables in PostgreSQL
    let pg_tables: Vec<String> = sqlx::query_scalar(
        "SELECT tablename FROM pg_tables \
         WHERE schemaname = 'public' AND tablename LIKE 'koi_%' \
         ORDER BY tablename",
    )
    .fetch_all(&pg_pool)
    .await
    .context("Failed to list PostgreSQL koi_* tables")?;

    // Discover source tables in MySQL (CAST AS CHAR handles MySQL 8.4 VARBINARY metadata columns)
    let mysql_table_rows = sqlx::query(
        "SELECT CAST(table_name AS CHAR) FROM information_schema.tables \
         WHERE table_schema = DATABASE()",
    )
    .fetch_all(&mysql_pool)
    .await
    .context("Failed to list MySQL tables")?;
    let mut mysql_tables: HashSet<String> = HashSet::with_capacity(mysql_table_rows.len());
    for row in &mysql_table_rows {
        let name = extract_mysql_string(row, 0)?;
        mysql_tables.insert(name.to_ascii_lowercase());
    }

    let tables_to_migrate: Vec<String> = pg_tables
        .into_iter()
        .filter(|t| {
            let exists = mysql_tables.contains(&t.to_ascii_lowercase());
            if !exists {
                tracing::warn!(table = %t, "Table not found in MySQL source; skipping");
            }
            exists
        })
        .collect();

    if tables_to_migrate.is_empty() {
        bail!("No koi_* tables found in source MySQL database");
    }

    let mut pg_tx = pg_pool
        .begin()
        .await
        .context("Failed to begin PostgreSQL migration transaction")?;

    // 1. Save & drop all foreign key constraints on public koi_* tables
    let fk_rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT cl.relname::text, c.conname::text, pg_get_constraintdef(c.oid)::text \
         FROM pg_constraint c \
         JOIN pg_namespace n ON n.oid = c.connamespace \
         JOIN pg_class cl ON cl.oid = c.conrelid \
         WHERE c.contype = 'f' \
           AND n.nspname = 'public' \
           AND cl.relname LIKE 'koi_%' \
         ORDER BY cl.relname, c.conname",
    )
    .fetch_all(&mut *pg_tx)
    .await
    .context("Failed to query PostgreSQL foreign key constraints")?;

    let saved_fks: Vec<SavedForeignKey> = fk_rows
        .into_iter()
        .map(
            |(table_name, constraint_name, constraint_def)| SavedForeignKey {
                table_name,
                constraint_name,
                constraint_def,
            },
        )
        .collect();

    tracing::info!(
        count = saved_fks.len(),
        "Dropping PostgreSQL foreign keys before data copy..."
    );
    for fk in &saved_fks {
        let sql = build_drop_fk_sql(fk);
        sqlx::query(&sql)
            .execute(&mut *pg_tx)
            .await
            .with_context(|| format!("Failed to drop FK {}", fk.constraint_name))?;
    }

    // 2. Truncate all target koi_* tables
    for table in &tables_to_migrate {
        let sql = format!("TRUNCATE TABLE {}", quote_pg_ident(table));
        sqlx::query(&sql)
            .execute(&mut *pg_tx)
            .await
            .with_context(|| format!("Failed to truncate table {table}"))?;
    }

    // 3. Batch-copy every table from MySQL to PostgreSQL
    let mut stats = Vec::with_capacity(tables_to_migrate.len());
    for table in &tables_to_migrate {
        let count = copy_table(&mysql_pool, &mut pg_tx, table).await?;
        tracing::info!(table = %table, rows = count, "Migrated table");
        stats.push(TableMigrationStat {
            table: table.clone(),
            rows: count,
        });
    }

    // The next start of the server has to check the copied normalized columns. An old source does
    // not have them at all.
    sqlx::query("DELETE FROM koi_data_upgrade WHERE name = $1")
        .bind(SEARCH_COLUMNS_UPGRADE)
        .execute(&mut *pg_tx)
        .await
        .context("Failed to request a check of the normalized columns")?;

    // 4. Reset any serial/identity sequences in PostgreSQL
    let seq_cols: Vec<(String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text \
         FROM information_schema.columns \
         WHERE table_schema = 'public' \
           AND table_name LIKE 'koi_%' \
           AND (column_default LIKE 'nextval%' OR is_identity = 'YES')",
    )
    .fetch_all(&mut *pg_tx)
    .await
    .context("Failed to inspect PostgreSQL sequences")?;

    for (table_name, column_name) in &seq_cols {
        let reset_sql = format!(
            "SELECT setval(pg_get_serial_sequence($1, $2), COALESCE(MAX({}), 0) + 1, false) FROM {}",
            quote_pg_ident(column_name),
            quote_pg_ident(table_name)
        );
        sqlx::query(&reset_sql)
            .bind(quote_pg_ident(table_name))
            .bind(column_name)
            .execute(&mut *pg_tx)
            .await
            .with_context(|| format!("Failed to reset sequence for {table_name}.{column_name}"))?;
    }

    // 5. Recreate all saved FK constraints
    tracing::info!(
        count = saved_fks.len(),
        "Recreating PostgreSQL foreign keys..."
    );
    for fk in &saved_fks {
        let sql = build_add_fk_sql(fk);
        sqlx::query(&sql)
            .execute(&mut *pg_tx)
            .await
            .with_context(|| {
                format!(
                    "Failed to recreate FK {} on {}",
                    fk.constraint_name, fk.table_name
                )
            })?;
    }

    // 6. Validate row counts between MySQL and PostgreSQL for every table
    for stat in &stats {
        let mysql_count_sql = format!("SELECT COUNT(*) FROM {}", quote_mysql_ident(&stat.table));
        let mysql_count: i64 = sqlx::query_scalar(&mysql_count_sql)
            .fetch_one(&mysql_pool)
            .await
            .with_context(|| format!("Failed to count MySQL rows for {}", stat.table))?;

        let pg_count_sql = format!("SELECT COUNT(*) FROM {}", quote_pg_ident(&stat.table));
        let pg_count: i64 = sqlx::query_scalar(&pg_count_sql)
            .fetch_one(&mut *pg_tx)
            .await
            .with_context(|| format!("Failed to count PostgreSQL rows for {}", stat.table))?;

        if mysql_count != pg_count || stat.rows != pg_count {
            bail!(
                "Row count mismatch for table {}: MySQL has {}, copied {}, PostgreSQL has {}",
                stat.table,
                mysql_count,
                stat.rows,
                pg_count
            );
        }
    }

    pg_tx
        .commit()
        .await
        .context("Failed to commit PostgreSQL migration transaction")?;

    Ok(MigrateFromMysqlReport {
        tables: stats,
        foreign_keys_recreated: saved_fks.len(),
        sequences_reset: seq_cols.len(),
    })
}

async fn copy_table(
    mysql_pool: &sqlx::MySqlPool,
    pg_tx: &mut sqlx::Transaction<'_, Postgres>,
    table: &str,
) -> anyhow::Result<i64> {
    let pg_col_rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT column_name::text, data_type::text \
         FROM information_schema.columns \
         WHERE table_schema = 'public' AND table_name = $1 \
         ORDER BY ordinal_position",
    )
    .bind(table)
    .fetch_all(&mut **pg_tx)
    .await
    .with_context(|| format!("Failed to inspect PostgreSQL columns for {table}"))?;

    let mysql_col_rows = sqlx::query(
        "SELECT CAST(column_name AS CHAR) FROM information_schema.columns \
         WHERE table_schema = DATABASE() AND table_name = ?",
    )
    .bind(table)
    .fetch_all(mysql_pool)
    .await
    .with_context(|| format!("Failed to inspect MySQL columns for {table}"))?;

    let mut mysql_col_set: HashSet<String> = HashSet::with_capacity(mysql_col_rows.len());
    for row in &mysql_col_rows {
        let name = extract_mysql_string(row, 0)?;
        mysql_col_set.insert(name.to_ascii_lowercase());
    }

    let columns: Vec<PgColumnMeta> = pg_col_rows
        .into_iter()
        .filter(|(name, _)| mysql_col_set.contains(&name.to_ascii_lowercase()))
        .map(|(name, data_type)| PgColumnMeta {
            name,
            col_type: classify_pg_data_type(&data_type),
        })
        .collect();

    if columns.is_empty() {
        return Ok(0);
    }

    let mysql_cols_sql = columns
        .iter()
        .map(|c| quote_mysql_ident(&c.name))
        .collect::<Vec<_>>()
        .join(", ");
    let mysql_select = format!("SELECT {mysql_cols_sql} FROM {}", quote_mysql_ident(table));

    // Stay well below Postgres's 65,535 bind parameter limit
    let batch_size = (30_000 / columns.len().max(1)).clamp(1, 500);
    let mut batch: Vec<Vec<MigratedValue>> = Vec::with_capacity(batch_size);
    let mut total_rows = 0i64;

    let mut stream = sqlx::query(&mysql_select).fetch(mysql_pool);
    while let Some(row) = stream
        .try_next()
        .await
        .with_context(|| format!("Failed reading row from MySQL table {table}"))?
    {
        let mut values = Vec::with_capacity(columns.len());
        for (idx, col) in columns.iter().enumerate() {
            let val = extract_mysql_value(&row, idx, col.col_type).with_context(|| {
                format!(
                    "Failed converting {table}.{} ({:?})",
                    col.name, col.col_type
                )
            })?;
            values.push(val);
        }
        batch.push(values);
        total_rows += 1;

        if batch.len() >= batch_size {
            insert_batch(pg_tx, table, &columns, &batch).await?;
            batch.clear();
        }
    }

    if !batch.is_empty() {
        insert_batch(pg_tx, table, &columns, &batch).await?;
    }

    Ok(total_rows)
}

/// Decodes a MySQL string column that may arrive as `VARCHAR`/`TEXT` or `VARBINARY`/`BLOB`
/// (e.g. `information_schema` columns in MySQL 8.4).
fn extract_mysql_string(row: &MySqlRow, idx: usize) -> anyhow::Result<String> {
    if let Ok(s) = row.try_get::<String, _>(idx) {
        Ok(s)
    } else {
        let bytes: Vec<u8> = row.try_get(idx)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

fn extract_mysql_value(
    row: &MySqlRow,
    idx: usize,
    target_type: PgColType,
) -> anyhow::Result<MigratedValue> {
    let raw = row.try_get_raw(idx)?;
    if raw.is_null() {
        return Ok(MigratedValue::Null(target_type));
    }

    match target_type {
        PgColType::Text => Ok(MigratedValue::Text(extract_mysql_string(row, idx)?)),
        PgColType::Bool => {
            if let Ok(b) = row.try_get::<bool, _>(idx) {
                Ok(MigratedValue::Bool(b))
            } else if let Ok(v) = row.try_get::<i8, _>(idx) {
                Ok(MigratedValue::Bool(mysql_int_to_bool(i64::from(v))))
            } else if let Ok(v) = row.try_get::<u8, _>(idx) {
                Ok(MigratedValue::Bool(mysql_int_to_bool(i64::from(v))))
            } else if let Ok(v) = row.try_get::<i64, _>(idx) {
                Ok(MigratedValue::Bool(mysql_int_to_bool(v)))
            } else {
                let s = extract_mysql_string(row, idx)?;
                Ok(MigratedValue::Bool(parse_mysql_bool_str(&s)?))
            }
        }
        PgColType::SmallInt => {
            if let Ok(v) = row.try_get::<i16, _>(idx) {
                Ok(MigratedValue::SmallInt(v))
            } else if let Ok(v) = row.try_get::<i8, _>(idx) {
                Ok(MigratedValue::SmallInt(i16::from(v)))
            } else if let Ok(v) = row.try_get::<u8, _>(idx) {
                Ok(MigratedValue::SmallInt(i16::from(v)))
            } else if let Ok(v) = row.try_get::<i32, _>(idx) {
                Ok(MigratedValue::SmallInt(i16::try_from(v)?))
            } else {
                let v: i64 = row.try_get(idx)?;
                Ok(MigratedValue::SmallInt(i16::try_from(v)?))
            }
        }
        PgColType::Int => {
            if let Ok(v) = row.try_get::<i32, _>(idx) {
                Ok(MigratedValue::Int(v))
            } else if let Ok(v) = row.try_get::<i16, _>(idx) {
                Ok(MigratedValue::Int(i32::from(v)))
            } else if let Ok(v) = row.try_get::<u32, _>(idx) {
                Ok(MigratedValue::Int(i32::try_from(v)?))
            } else {
                let v: i64 = row.try_get(idx)?;
                Ok(MigratedValue::Int(i32::try_from(v)?))
            }
        }
        PgColType::BigInt => {
            if let Ok(v) = row.try_get::<i64, _>(idx) {
                Ok(MigratedValue::BigInt(v))
            } else if let Ok(v) = row.try_get::<i32, _>(idx) {
                Ok(MigratedValue::BigInt(i64::from(v)))
            } else {
                let v: u64 = row.try_get(idx)?;
                Ok(MigratedValue::BigInt(i64::try_from(v)?))
            }
        }
        PgColType::Float8 => {
            if let Ok(v) = row.try_get::<f64, _>(idx) {
                Ok(MigratedValue::Float8(v))
            } else {
                let v: f32 = row.try_get(idx)?;
                Ok(MigratedValue::Float8(f64::from(v)))
            }
        }
        PgColType::Json => {
            if let Ok(v) = row.try_get::<Value, _>(idx) {
                Ok(MigratedValue::Json(v))
            } else {
                let s = extract_mysql_string(row, idx)?;
                Ok(MigratedValue::Json(parse_mysql_json_str(&s)?))
            }
        }
        PgColType::Timestamp => {
            if let Ok(dt) = row.try_get::<NaiveDateTime, _>(idx) {
                Ok(MigratedValue::Timestamp(dt))
            } else if let Ok(dt) = row.try_get::<DateTime<Utc>, _>(idx) {
                Ok(MigratedValue::Timestamp(dt.naive_utc()))
            } else {
                let s = extract_mysql_string(row, idx)?;
                Ok(MigratedValue::Timestamp(parse_mysql_datetime_str(&s)?))
            }
        }
        PgColType::Date => {
            if let Ok(d) = row.try_get::<NaiveDate, _>(idx) {
                Ok(MigratedValue::Date(d))
            } else {
                let s = extract_mysql_string(row, idx)?;
                let d = NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d")
                    .with_context(|| format!("Cannot parse MySQL date '{s}'"))?;
                Ok(MigratedValue::Date(d))
            }
        }
        PgColType::Bytea => {
            let bytes: Vec<u8> = row.try_get(idx)?;
            Ok(MigratedValue::Bytea(bytes))
        }
    }
}

async fn insert_batch(
    pg_tx: &mut sqlx::Transaction<'_, Postgres>,
    table: &str,
    columns: &[PgColumnMeta],
    rows: &[Vec<MigratedValue>],
) -> anyhow::Result<()> {
    let pg_cols_sql = columns
        .iter()
        .map(|c| quote_pg_ident(&c.name))
        .collect::<Vec<_>>()
        .join(", ");

    let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(format!(
        "INSERT INTO {} ({pg_cols_sql}) ",
        quote_pg_ident(table)
    ));

    qb.push_values(rows.iter(), |mut b, row_vals| {
        for val in row_vals {
            match val {
                MigratedValue::Null(col_type) => match col_type {
                    PgColType::Text => {
                        b.push_bind(Option::<String>::None);
                    }
                    PgColType::Bool => {
                        b.push_bind(Option::<bool>::None);
                    }
                    PgColType::SmallInt => {
                        b.push_bind(Option::<i16>::None);
                    }
                    PgColType::Int => {
                        b.push_bind(Option::<i32>::None);
                    }
                    PgColType::BigInt => {
                        b.push_bind(Option::<i64>::None);
                    }
                    PgColType::Float8 => {
                        b.push_bind(Option::<f64>::None);
                    }
                    PgColType::Json => {
                        b.push_bind(Option::<sqlx::types::Json<Value>>::None);
                    }
                    PgColType::Timestamp => {
                        b.push_bind(Option::<NaiveDateTime>::None);
                    }
                    PgColType::Date => {
                        b.push_bind(Option::<NaiveDate>::None);
                    }
                    PgColType::Bytea => {
                        b.push_bind(Option::<Vec<u8>>::None);
                    }
                },
                MigratedValue::Text(v) => {
                    b.push_bind(v.clone());
                }
                MigratedValue::Bool(v) => {
                    b.push_bind(*v);
                }
                MigratedValue::SmallInt(v) => {
                    b.push_bind(*v);
                }
                MigratedValue::Int(v) => {
                    b.push_bind(*v);
                }
                MigratedValue::BigInt(v) => {
                    b.push_bind(*v);
                }
                MigratedValue::Float8(v) => {
                    b.push_bind(*v);
                }
                MigratedValue::Json(v) => {
                    b.push_bind(sqlx::types::Json(v.clone()));
                }
                MigratedValue::Timestamp(v) => {
                    b.push_bind(*v);
                }
                MigratedValue::Date(v) => {
                    b.push_bind(*v);
                }
                MigratedValue::Bytea(v) => {
                    b.push_bind(v.clone());
                }
            }
        }
    });

    qb.build()
        .execute(&mut **pg_tx)
        .await
        .with_context(|| format!("Failed batch insert into PostgreSQL table {table}"))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_all_koillection_pg_column_types() {
        assert_eq!(classify_pg_data_type("character"), PgColType::Text);
        assert_eq!(classify_pg_data_type("character varying"), PgColType::Text);
        assert_eq!(classify_pg_data_type("text"), PgColType::Text);
        assert_eq!(classify_pg_data_type("boolean"), PgColType::Bool);
        assert_eq!(classify_pg_data_type("smallint"), PgColType::SmallInt);
        assert_eq!(classify_pg_data_type("integer"), PgColType::Int);
        assert_eq!(classify_pg_data_type("bigint"), PgColType::BigInt);
        assert_eq!(classify_pg_data_type("json"), PgColType::Json);
        assert_eq!(classify_pg_data_type("jsonb"), PgColType::Json);
        assert_eq!(
            classify_pg_data_type("timestamp without time zone"),
            PgColType::Timestamp
        );
        assert_eq!(classify_pg_data_type("date"), PgColType::Date);
        assert_eq!(classify_pg_data_type("bytea"), PgColType::Bytea);
    }

    #[test]
    fn converts_mysql_tinyint_and_strings_to_postgres_types() {
        assert!(mysql_int_to_bool(1));
        assert!(!mysql_int_to_bool(0));
        assert!(parse_mysql_bool_str("1").unwrap());
        assert!(!parse_mysql_bool_str("0").unwrap());
        assert!(parse_mysql_bool_str("true").unwrap());
        assert!(!parse_mysql_bool_str("false").unwrap());
        assert!(parse_mysql_bool_str("invalid").is_err());

        let parsed_json = parse_mysql_json_str(r#"["ROLE_ADMIN","ROLE_USER"]"#).unwrap();
        assert_eq!(parsed_json[0], "ROLE_ADMIN");
        assert!(parse_mysql_json_str("{not json").is_err());

        let dt = parse_mysql_datetime_str("2026-03-15 14:30:45").unwrap();
        assert_eq!(dt.to_string(), "2026-03-15 14:30:45");
    }

    #[test]
    fn builds_fk_drop_and_add_ddl_and_quotes_reserved_identifiers() {
        let fk = SavedForeignKey {
            table_name: "koi_user".to_string(),
            constraint_name: "fk_koi_user_collections_dc".to_string(),
            constraint_def:
                "FOREIGN KEY (collections_display_configuration_id) REFERENCES koi_display_configuration(id)"
                    .to_string(),
        };

        assert_eq!(
            build_drop_fk_sql(&fk),
            r#"ALTER TABLE "koi_user" DROP CONSTRAINT "fk_koi_user_collections_dc""#
        );
        assert_eq!(
            build_add_fk_sql(&fk),
            r#"ALTER TABLE "koi_user" ADD CONSTRAINT "fk_koi_user_collections_dc" FOREIGN KEY (collections_display_configuration_id) REFERENCES koi_display_configuration(id)"#
        );

        // Reserved keyword "condition" in koi_search_block / koi_search_filter
        assert_eq!(quote_pg_ident("condition"), "\"condition\"");
        assert_eq!(quote_mysql_ident("condition"), "`condition`");
    }
}
