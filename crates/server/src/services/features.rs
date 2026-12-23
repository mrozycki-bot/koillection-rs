//! Features that users can switch off in their settings.
//!
//! Pages of a switched-off feature answer like pages that do not exist. PHP's REST endpoints
//! (`/api/tags`, `/api/wishlists` and so on) stay open, and imports and scrapers answer 403.

use koillection_shared::{Feature, FeaturesDto};
use sqlx::PgPool;

use crate::api::error::ApiError;
use crate::models::user::UserRow;
use crate::services::configuration::{
    config_bool, load_all_configuration, CONFIG_ENABLE_IMPORT, CONFIG_ENABLE_SCRAPING,
};

/// Answers 404 if `owner` has switched the feature off. On shared pages this is the user whose
/// page is shown, never the visitor.
pub fn require_feature(owner: &UserRow, feature: Feature) -> Result<(), ApiError> {
    if owner.features().is_enabled(feature) {
        Ok(())
    } else {
        Err(ApiError::not_found("Not Found"))
    }
}

/// The features that `user` can use: their own settings, without what an administrator has
/// switched off for everyone.
pub async fn effective_features(pool: &PgPool, user: &UserRow) -> Result<FeaturesDto, ApiError> {
    let config = load_all_configuration(pool).await?;
    let features = user.features();
    Ok(FeaturesDto {
        scraping: features.scraping && config_bool(&config, CONFIG_ENABLE_SCRAPING, true),
        import: features.import && config_bool(&config, CONFIG_ENABLE_IMPORT, true),
        ..features
    })
}

#[cfg(test)]
mod tests {
    use http::StatusCode;

    use super::*;
    use crate::models::user::test_user;

    #[test]
    fn only_the_switched_off_feature_is_not_found() {
        type SwitchOff = fn(&mut UserRow);
        let features: [(Feature, SwitchOff); 10] = [
            (Feature::Wishlists, |u| u.wishlists_feature_enabled = false),
            (Feature::Tags, |u| u.tags_feature_enabled = false),
            (Feature::Signs, |u| u.signs_feature_enabled = false),
            (Feature::Albums, |u| u.albums_feature_enabled = false),
            (Feature::Loans, |u| u.loans_feature_enabled = false),
            (Feature::Templates, |u| u.templates_feature_enabled = false),
            (Feature::History, |u| u.history_feature_enabled = false),
            (Feature::Statistics, |u| {
                u.statistics_feature_enabled = false;
            }),
            (Feature::Scraping, |u| u.scraping_feature_enabled = false),
            (Feature::Import, |u| u.import_feature_enabled = false),
        ];
        for (off, switch_off) in features {
            let mut user = test_user("alice");
            switch_off(&mut user);
            for (feature, _) in features {
                let result = require_feature(&user, feature);
                if feature == off {
                    let err = result.expect_err("switched off");
                    assert_eq!(err.status, StatusCode::NOT_FOUND);
                    assert_eq!(err.detail, "Not Found");
                } else {
                    assert!(result.is_ok(), "{feature:?} without {off:?}");
                }
            }
        }
    }
}
