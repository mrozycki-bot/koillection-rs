use chrono::NaiveDateTime;
use koillection_shared::{user_iri, LogDto};

use crate::models::user::format_utc_datetime;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct LogRow {
    pub id: String,
    pub owner_id: Option<String>,
    #[sqlx(rename = "type")]
    pub log_type: Option<String>,
    pub logged_at: NaiveDateTime,
    pub object_id: String,
    pub object_label: String,
    pub object_class: String,
    pub object_deleted: bool,
}

impl LogRow {
    pub fn trimmed_id(&self) -> String {
        self.id.trim().to_string()
    }

    pub fn to_dto(&self) -> LogDto {
        LogDto {
            id: self.trimmed_id(),
            log_type: self.log_type.clone(),
            logged_at: format_utc_datetime(self.logged_at),
            object_id: self.object_id.trim().to_string(),
            object_label: self.object_label.clone(),
            object_class: self.object_class.clone(),
            object_deleted: self.object_deleted,
            owner: user_iri(self.owner_id.as_deref().unwrap_or("").trim()),
        }
    }
}
