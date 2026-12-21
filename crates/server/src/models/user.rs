use chrono::{NaiveDate, NaiveDateTime};
use koillection_shared::{UserDto, UserSummary};
use sqlx::types::Json;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct UserRow {
    pub id: String,
    pub username: String,
    pub email: String,
    pub password: String,
    pub avatar: Option<String>,
    pub enabled: bool,
    pub roles: Json<Vec<String>>,
    pub currency: String,
    pub locale: String,
    pub timezone: String,
    pub date_format: String,
    pub first_day_of_week: i16,
    pub disk_space_allowed: i64,
    pub visibility: String,
    pub last_date_of_activity: Option<NaiveDate>,
    pub theme: String,
    pub wishlists_feature_enabled: bool,
    pub tags_feature_enabled: bool,
    pub signs_feature_enabled: bool,
    pub albums_feature_enabled: bool,
    pub loans_feature_enabled: bool,
    pub templates_feature_enabled: bool,
    pub history_feature_enabled: bool,
    pub statistics_feature_enabled: bool,
    pub scraping_feature_enabled: bool,
    pub import_feature_enabled: bool,
    pub search_in_data_by_default_enabled: bool,
    pub display_items_name_in_grid_view: bool,
    pub search_results_display_mode: String,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
}

impl UserRow {
    pub fn effective_roles(&self) -> Vec<String> {
        let mut roles = self.roles.0.clone();
        if !roles.iter().any(|r| r == "ROLE_USER") {
            roles.push("ROLE_USER".to_string());
        }
        roles
    }

    pub fn to_summary(&self) -> UserSummary {
        UserSummary {
            id: self.id.trim().to_string(),
            username: self.username.clone(),
            email: self.email.clone(),
            roles: self.effective_roles(),
            avatar: self.avatar.clone(),
            theme: self.theme.clone(),
            locale: self.locale.clone(),
            currency: self.currency.clone(),
            visibility: self.visibility.clone(),
        }
    }

    pub fn to_dto(&self) -> UserDto {
        UserDto {
            id: self.id.trim().to_string(),
            username: self.username.clone(),
            email: self.email.clone(),
            avatar: self.avatar.clone(),
            currency: self.currency.clone(),
            locale: self.locale.clone(),
            timezone: self.timezone.clone(),
            date_format: self.date_format.clone(),
            first_day_of_week: self.first_day_of_week,
            disk_space_allowed: self.disk_space_allowed,
            visibility: self.visibility.clone(),
            last_date_of_activity: self
                .last_date_of_activity
                .map(|d| format!("{}T00:00:00+00:00", d.format("%Y-%m-%d"))),
            wishlists_feature_enabled: self.wishlists_feature_enabled,
            tags_feature_enabled: self.tags_feature_enabled,
            signs_feature_enabled: self.signs_feature_enabled,
            albums_feature_enabled: self.albums_feature_enabled,
            loans_feature_enabled: self.loans_feature_enabled,
            templates_feature_enabled: self.templates_feature_enabled,
            history_feature_enabled: self.history_feature_enabled,
            statistics_feature_enabled: self.statistics_feature_enabled,
            scraping_feature_enabled: self.scraping_feature_enabled,
            import_feature_enabled: self.import_feature_enabled,
            search_in_data_by_default_enabled: self.search_in_data_by_default_enabled,
            display_items_name_in_grid_view: self.display_items_name_in_grid_view,
            search_results_display_mode: self.search_results_display_mode.clone(),
            created_at: format_utc_datetime(self.created_at),
            updated_at: self.updated_at.map(format_utc_datetime),
        }
    }
}

pub fn format_utc_datetime(dt: NaiveDateTime) -> String {
    format!("{}+00:00", dt.format("%Y-%m-%dT%H:%M:%S"))
}
