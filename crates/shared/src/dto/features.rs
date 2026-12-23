use serde::{Deserialize, Serialize};

/// A part of the app that users can switch off in their settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    Wishlists,
    Tags,
    Signs,
    Albums,
    Loans,
    Templates,
    History,
    Statistics,
    Scraping,
    Import,
}

/// The features that are switched on for a user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeaturesDto {
    pub wishlists: bool,
    pub tags: bool,
    pub signs: bool,
    pub albums: bool,
    pub loans: bool,
    pub templates: bool,
    pub history: bool,
    pub statistics: bool,
    pub scraping: bool,
    pub import: bool,
}

impl FeaturesDto {
    pub fn is_enabled(&self, feature: Feature) -> bool {
        match feature {
            Feature::Wishlists => self.wishlists,
            Feature::Tags => self.tags,
            Feature::Signs => self.signs,
            Feature::Albums => self.albums,
            Feature::Loans => self.loans,
            Feature::Templates => self.templates,
            Feature::History => self.history,
            Feature::Statistics => self.statistics,
            Feature::Scraping => self.scraping,
            Feature::Import => self.import,
        }
    }
}

/// The features of a shared user that have pages of their own (`GET /api/shared/{username}/features`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedFeaturesDto {
    pub wishlists: bool,
    pub tags: bool,
    pub signs: bool,
    pub albums: bool,
    pub statistics: bool,
}
