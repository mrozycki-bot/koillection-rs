use chrono::NaiveDateTime;
use koillection_shared::{item_iri, user_iri, LoanDto};

use crate::models::user::format_utc_datetime;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct LoanRow {
    pub id: String,
    pub item_id: Option<String>,
    pub owner_id: Option<String>,
    pub lent_to: String,
    pub lent_at: NaiveDateTime,
    pub returned_at: Option<NaiveDateTime>,
}

impl LoanRow {
    pub fn trimmed_id(&self) -> String {
        self.id.trim().to_string()
    }

    pub fn trimmed_item_id(&self) -> Option<String> {
        self.item_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    }

    pub fn to_dto(&self) -> LoanDto {
        LoanDto {
            id: self.trimmed_id(),
            item: self.trimmed_item_id().map(|id| item_iri(&id)),
            lent_to: self.lent_to.clone(),
            lent_at: format_utc_datetime(self.lent_at),
            returned_at: self.returned_at.map(format_utc_datetime),
            owner: user_iri(self.owner_id.as_deref().unwrap_or("").trim()),
        }
    }
}
