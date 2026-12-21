use chrono::NaiveDateTime;
use koillection_shared::{user_iri, ChoiceListDto};
use serde_json::Value;
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow)]
pub struct ChoiceListRow {
    pub id: String,
    pub owner_id: Option<String>,
    pub name: String,
    pub choices: Value,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
}

impl ChoiceListRow {
    pub fn trimmed_id(&self) -> String {
        self.id.trim().to_string()
    }

    pub fn parsed_choices(&self) -> Vec<String> {
        self.choices
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(ToString::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn to_dto(&self) -> ChoiceListDto {
        ChoiceListDto {
            id: self.trimmed_id(),
            name: self.name.clone(),
            choices: self.parsed_choices(),
            owner: self
                .owner_id
                .as_deref()
                .map(|o| user_iri(o.trim()))
                .unwrap_or_default(),
            created_at: self
                .created_at
                .format("%Y-%m-%dT%H:%M:%S+00:00")
                .to_string(),
            updated_at: self
                .updated_at
                .map(|dt| dt.format("%Y-%m-%dT%H:%M:%S+00:00").to_string()),
        }
    }
}
