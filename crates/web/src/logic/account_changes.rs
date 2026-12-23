//! Requests of the settings, profile and administration forms.

use koillection_shared::{
    AdminConfigurationDto, AdminConfigurationUpdateRequest, AdminUserDto, AdminUserUpdateRequest,
    MeDto, MeUpdateRequest,
};

use crate::logic::changes::changed;

const ADMIN_ROLE: &str = "ROLE_ADMIN";
const MIB: i64 = 1024 * 1024;

/// The settings and profile fields that differ. Passwords are not part of [`MeDto`].
pub fn me_changes(saved: &MeDto, now: &MeDto) -> MeUpdateRequest {
    MeUpdateRequest {
        username: changed(&saved.username, &now.username),
        email: changed(&saved.email, &now.email),
        visibility: changed(&saved.visibility, &now.visibility),
        currency: changed(&saved.currency, &now.currency),
        locale: changed(&saved.locale, &now.locale),
        timezone: changed(&saved.timezone, &now.timezone),
        date_format: changed(&saved.date_format, &now.date_format),
        first_day_of_week: changed(&saved.first_day_of_week, &now.first_day_of_week),
        theme: changed(&saved.theme, &now.theme),
        search_in_data_by_default_enabled: changed(
            &saved.search_in_data_by_default_enabled,
            &now.search_in_data_by_default_enabled,
        ),
        display_items_name_in_grid_view: changed(
            &saved.display_items_name_in_grid_view,
            &now.display_items_name_in_grid_view,
        ),
        search_results_display_mode: changed(
            &saved.search_results_display_mode,
            &now.search_results_display_mode,
        ),
        wishlists_feature_enabled: changed(
            &saved.wishlists_feature_enabled,
            &now.wishlists_feature_enabled,
        ),
        tags_feature_enabled: changed(&saved.tags_feature_enabled, &now.tags_feature_enabled),
        signs_feature_enabled: changed(&saved.signs_feature_enabled, &now.signs_feature_enabled),
        albums_feature_enabled: changed(&saved.albums_feature_enabled, &now.albums_feature_enabled),
        loans_feature_enabled: changed(&saved.loans_feature_enabled, &now.loans_feature_enabled),
        templates_feature_enabled: changed(
            &saved.templates_feature_enabled,
            &now.templates_feature_enabled,
        ),
        history_feature_enabled: changed(
            &saved.history_feature_enabled,
            &now.history_feature_enabled,
        ),
        statistics_feature_enabled: changed(
            &saved.statistics_feature_enabled,
            &now.statistics_feature_enabled,
        ),
        scraping_feature_enabled: changed(
            &saved.scraping_feature_enabled,
            &now.scraping_feature_enabled,
        ),
        import_feature_enabled: changed(&saved.import_feature_enabled, &now.import_feature_enabled),
        ..Default::default()
    }
}

/// The configuration fields that differ. An empty text clears a field.
pub fn configuration_changes(
    saved: &AdminConfigurationDto,
    now: &AdminConfigurationDto,
) -> AdminConfigurationUpdateRequest {
    let text = |saved: &Option<String>, now: &Option<String>| {
        changed(
            saved.as_deref().unwrap_or_default(),
            now.as_deref().unwrap_or_default(),
        )
    };
    AdminConfigurationUpdateRequest {
        app_name: text(&saved.app_name, &now.app_name),
        thumbnails_format: text(&saved.thumbnails_format, &now.thumbnails_format),
        custom_light_theme_css: text(&saved.custom_light_theme_css, &now.custom_light_theme_css),
        custom_dark_theme_css: text(&saved.custom_dark_theme_css, &now.custom_dark_theme_css),
        enable_metrics: changed(&saved.enable_metrics, &now.enable_metrics),
        enable_scraping: changed(&saved.enable_scraping, &now.enable_scraping),
        enable_import: changed(&saved.enable_import, &now.enable_import),
        git_export_servers: changed(&saved.git_export_servers, &now.git_export_servers),
    }
}

/// Values of the user form in the administration.
pub struct UserInput {
    pub username: String,
    pub email: String,
    pub password: String,
    pub disk_space_mib: String,
    pub enabled: bool,
    pub is_admin: bool,
}

impl UserInput {
    pub fn disk_space(&self) -> Result<i64, String> {
        let mib = self.disk_space_mib.trim().parse::<i64>();
        mib.map(|mib| mib.saturating_mul(MIB))
            .map_err(|_| "The disk space must be a whole number of MiB.".to_string())
    }

    pub fn update_request(&self, saved: &AdminUserDto) -> Result<AdminUserUpdateRequest, String> {
        Ok(AdminUserUpdateRequest {
            username: changed(&saved.username, &self.username),
            email: changed(&saved.email, &self.email),
            password: (!self.password.is_empty()).then(|| self.password.clone()),
            // The form rounds down to whole MiB, so an untouched value is not sent
            disk_space_allowed: if self.disk_space_mib == disk_space_mib(saved) {
                None
            } else {
                Some(self.disk_space()?)
            },
            enabled: changed(&saved.enabled, &self.enabled),
            roles: (saved.is_admin != self.is_admin)
                .then(|| roles_with_admin(&saved.roles, self.is_admin)),
        })
    }
}

/// The quota as the form shows it.
pub fn disk_space_mib(user: &AdminUserDto) -> String {
    (user.disk_space_allowed / MIB).to_string()
}

/// Adds or removes the administrator role and keeps all others.
pub fn roles_with_admin(roles: &[String], is_admin: bool) -> Vec<String> {
    let others = roles.iter().filter(|role| *role != ADMIN_ROLE).cloned();
    others
        .chain(is_admin.then(|| ADMIN_ROLE.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use koillection_shared::{GitExportServersDto, LocalGitServers};
    use serde_json::json;

    fn user() -> AdminUserDto {
        serde_json::from_value(json!({
            "id": "1", "username": "paul", "email": "paul@example.com", "enabled": true,
            "roles": ["ROLE_USER", "ROLE_API"], "isAdmin": false, "diskSpaceAllowed": 1_500_000,
            "usedDiskSpace": 0, "visibility": "public", "theme": "dark", "locale": "en",
            "currency": "EUR", "timezone": "UTC", "createdAt": ""
        }))
        .unwrap()
    }

    fn input() -> UserInput {
        UserInput {
            username: "paul".to_string(),
            email: "paul@example.com".to_string(),
            password: String::new(),
            disk_space_mib: "1".to_string(),
            enabled: true,
            is_admin: false,
        }
    }

    fn update(input: UserInput) -> serde_json::Value {
        serde_json::to_value(input.update_request(&user()).unwrap()).unwrap()
    }

    #[test]
    fn an_untouched_user_keeps_its_exact_quota_and_roles() {
        assert_eq!(update(input()), json!({}));
    }

    #[test]
    fn a_new_administrator_keeps_the_other_roles() {
        let admin = UserInput {
            is_admin: true,
            disk_space_mib: "2".to_string(),
            ..input()
        };
        assert_eq!(
            update(admin),
            json!({
                "roles": ["ROLE_USER", "ROLE_API", "ROLE_ADMIN"],
                "diskSpaceAllowed": 2 * MIB
            })
        );
        let roles = ["ROLE_ADMIN".to_string(), "ROLE_USER".to_string()];
        assert_eq!(roles_with_admin(&roles, false), ["ROLE_USER"]);
    }

    #[test]
    fn an_unreadable_quota_is_an_error() {
        for text in ["", "many"] {
            let invalid = UserInput {
                disk_space_mib: text.to_string(),
                ..input()
            };
            assert!(invalid.update_request(&user()).is_err());
        }
    }

    #[test]
    fn only_changed_configuration_is_sent() {
        let saved = AdminConfigurationDto {
            app_name: Some("Shelf".to_string()),
            app_logo: None,
            thumbnails_format: None,
            custom_light_theme_css: Some("a {}".to_string()),
            custom_dark_theme_css: None,
            enable_metrics: false,
            enable_scraping: false,
            enable_import: true,
            git_export_servers: GitExportServersDto::default(),
        };
        let mut now = saved.clone();
        now.thumbnails_format = Some(String::new());
        assert_eq!(
            configuration_changes(&saved, &now),
            AdminConfigurationUpdateRequest::default()
        );
        now.custom_light_theme_css = Some(String::new());
        now.enable_import = false;
        assert_eq!(
            serde_json::to_value(configuration_changes(&saved, &now)).unwrap(),
            json!({"customLightThemeCss": "", "enableImport": false})
        );

        // The server lists belong together, so they are sent as a whole
        let mut now = saved.clone();
        now.git_export_servers.local = LocalGitServers::Listed;
        now.git_export_servers.local_list = vec!["nas.lan".to_string()];
        assert_eq!(
            serde_json::to_value(configuration_changes(&saved, &now)).unwrap(),
            json!({"gitExportServers": {
                "public": "all", "publicList": [], "local": "listed", "localList": ["nas.lan"]
            }})
        );
    }
}
