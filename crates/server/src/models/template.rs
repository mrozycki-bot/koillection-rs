use chrono::NaiveDateTime;
use koillection_shared::{choice_list_iri, template_iri, user_iri, FieldDto, TemplateDto};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow)]
pub struct TemplateRow {
    pub id: String,
    pub owner_id: Option<String>,
    pub name: String,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
}

impl TemplateRow {
    pub fn trimmed_id(&self) -> String {
        self.id.trim().to_string()
    }

    pub fn to_dto(&self) -> TemplateDto {
        TemplateDto {
            id: self.trimmed_id(),
            name: self.name.clone(),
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

#[derive(Debug, Clone, FromRow)]
pub struct FieldRow {
    pub id: String,
    pub choice_list_id: Option<String>,
    pub template_id: Option<String>,
    pub owner_id: Option<String>,
    pub name: String,
    pub position: i32,
    #[sqlx(rename = "type")]
    pub field_type: String,
    pub visibility: String,
}

impl FieldRow {
    pub fn trimmed_id(&self) -> String {
        self.id.trim().to_string()
    }

    pub fn trimmed_template_id(&self) -> Option<String> {
        self.template_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    }

    pub fn trimmed_choice_list_id(&self) -> Option<String> {
        self.choice_list_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    }

    pub fn to_dto(&self) -> FieldDto {
        FieldDto {
            id: self.trimmed_id(),
            name: self.name.clone(),
            position: self.position,
            field_type: self.field_type.clone(),
            choice_list: self.trimmed_choice_list_id().map(|id| choice_list_iri(&id)),
            template: self
                .trimmed_template_id()
                .map(|id| template_iri(&id))
                .unwrap_or_default(),
            visibility: self.visibility.clone(),
            owner: self
                .owner_id
                .as_deref()
                .map(|o| user_iri(o.trim()))
                .unwrap_or_default(),
        }
    }
}
