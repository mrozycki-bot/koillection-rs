use std::fmt;

use chrono::Utc;
use serde_json::{json, Value};
use sqlx::PgPool;
use tokio::sync::mpsc;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::Context;
use tracing_subscriber::Layer;
use uuid::Uuid;

/// Monolog ERROR/CRITICAL threshold matching Legacy PHP `DatabaseHandler.php` (`$record['level'] < 500`).
pub const MIN_DB_ERROR_LEVEL: i16 = 500;

/// Event captured by `DatabaseErrorLayer` for asynchronous persistence to `koi_error`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedErrorEvent {
    pub message: String,
    pub level: i16,
    pub level_name: String,
    pub trace: Value,
}

/// Deduplication decision for `DatabaseHandler` logic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorDedupAction {
    Ignore,
    InsertNew {
        message: String,
        level: i16,
        level_name: String,
    },
    IncrementExisting {
        existing_id: String,
        new_count: i32,
    },
}

/// Pure deduplication decision matching `DatabaseHandler.php`:
/// - Ignores events with `level < 500`
/// - Inserts new row if no existing error has the same `message`
/// - Increments `count` if an error with the same `message` already exists
pub fn decide_error_dedup(
    message: &str,
    level: i16,
    level_name: &str,
    existing: Option<(&str, i32)>,
) -> ErrorDedupAction {
    if level < MIN_DB_ERROR_LEVEL || message.trim().is_empty() {
        return ErrorDedupAction::Ignore;
    }

    match existing {
        Some((id, current_count)) => ErrorDedupAction::IncrementExisting {
            existing_id: id.to_string(),
            new_count: current_count.saturating_add(1),
        },
        None => ErrorDedupAction::InsertNew {
            message: message.to_string(),
            level,
            level_name: level_name.to_string(),
        },
    }
}

/// Persists a single error event into `koi_error` using deduplication by `message`.
pub async fn record_error_in_db(
    pool: &PgPool,
    event: &CapturedErrorEvent,
) -> Result<(), sqlx::Error> {
    if event.level < MIN_DB_ERROR_LEVEL || event.message.trim().is_empty() {
        return Ok(());
    }

    let existing: Option<(String, i32)> =
        sqlx::query_as("SELECT id, count FROM koi_error WHERE message = $1 LIMIT 1")
            .bind(&event.message)
            .fetch_optional(pool)
            .await?;

    let now = Utc::now().naive_utc();
    let existing_ref = existing.as_ref().map(|(id, count)| (id.as_str(), *count));

    match decide_error_dedup(&event.message, event.level, &event.level_name, existing_ref) {
        ErrorDedupAction::Ignore => Ok(()),
        ErrorDedupAction::InsertNew {
            message,
            level,
            level_name,
        } => {
            let id = Uuid::now_v7().to_string();
            sqlx::query(
                "INSERT INTO koi_error (id, message, level, level_name, trace, count, created_at, last_occurrence_at) \
                 VALUES ($1, $2, $3, $4, $5, 1, $6, $6)",
            )
            .bind(&id)
            .bind(&message)
            .bind(level)
            .bind(&level_name)
            .bind(&event.trace)
            .bind(now)
            .execute(pool)
            .await?;
            Ok(())
        }
        ErrorDedupAction::IncrementExisting {
            existing_id,
            new_count,
        } => {
            sqlx::query("UPDATE koi_error SET count = $1, last_occurrence_at = $2 WHERE id = $3")
                .bind(new_count)
                .bind(now)
                .bind(&existing_id)
                .execute(pool)
                .await?;
            Ok(())
        }
    }
}

/// Background worker that drains captured `tracing::error!` events and writes them to `koi_error`.
pub async fn run_error_logger_worker(pool: PgPool, mut rx: mpsc::Receiver<CapturedErrorEvent>) {
    while let Some(event) = rx.recv().await {
        // Avoid calling tracing::error! here to prevent infinite recursion.
        let _ = record_error_in_db(&pool, &event).await;
    }
}

/// Tracing subscriber layer that forwards `Level::ERROR` events to the DB error logger worker.
pub struct DatabaseErrorLayer {
    tx: mpsc::Sender<CapturedErrorEvent>,
}

impl DatabaseErrorLayer {
    pub fn new(tx: mpsc::Sender<CapturedErrorEvent>) -> Self {
        Self { tx }
    }
}

#[derive(Default)]
struct EventFieldVisitor {
    message: Option<String>,
    fields: serde_json::Map<String, Value>,
}

impl Visit for EventFieldVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        let formatted = format!("{value:?}");
        if field.name() == "message" {
            self.message = Some(formatted);
        } else {
            self.fields
                .insert(field.name().to_string(), Value::String(formatted));
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = Some(value.to_string());
        } else {
            self.fields
                .insert(field.name().to_string(), Value::String(value.to_string()));
        }
    }
}

impl<S: Subscriber> Layer<S> for DatabaseErrorLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let metadata = event.metadata();
        if *metadata.level() != Level::ERROR {
            return;
        }

        let mut visitor = EventFieldVisitor::default();
        event.record(&mut visitor);

        let message = visitor
            .message
            .unwrap_or_else(|| metadata.name().to_string());

        let trace = json!([{
            "target": metadata.target(),
            "file": metadata.file(),
            "line": metadata.line(),
            "module_path": metadata.module_path(),
            "fields": visitor.fields,
        }]);

        let captured = CapturedErrorEvent {
            message,
            level: MIN_DB_ERROR_LEVEL,
            level_name: "ERROR".to_string(),
            trace,
        };

        let _ = self.tx.try_send(captured);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_levels_below_500() {
        assert_eq!(
            decide_error_dedup("warning msg", 300, "WARNING", None),
            ErrorDedupAction::Ignore
        );
        assert_eq!(
            decide_error_dedup("error 400", 400, "ERROR", None),
            ErrorDedupAction::Ignore
        );
    }

    #[test]
    fn inserts_new_error_when_no_duplicate_exists() {
        assert_eq!(
            decide_error_dedup("Database connection lost", 500, "ERROR", None),
            ErrorDedupAction::InsertNew {
                message: "Database connection lost".to_string(),
                level: 500,
                level_name: "ERROR".to_string(),
            }
        );
    }

    #[test]
    fn increments_count_when_same_message_already_exists() {
        assert_eq!(
            decide_error_dedup("Database connection lost", 500, "ERROR", Some(("err-1", 4))),
            ErrorDedupAction::IncrementExisting {
                existing_id: "err-1".to_string(),
                new_count: 5,
            }
        );
    }
}
