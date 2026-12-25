use serde::{Deserialize, Serialize};

use crate::{
    AlbumDto, CollectionDto, DisplayConfigurationDto, DisplayConfigurationPatch, ItemDto, TagDto,
    WishlistDto,
};

/// Global quick search results grouped by entity type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResultsDto {
    pub term: String,
    pub search_in_data: bool,
    pub collections: Vec<CollectionDto>,
    pub items: Vec<ItemDto>,
    pub tags: Vec<TagDto>,
    pub albums: Vec<AlbumDto>,
    pub wishlists: Vec<WishlistDto>,
    pub totals: SearchTotalsDto,
}

/// Entries per page in each section of [`SearchResultsDto`].
pub const SEARCH_PAGE_SIZE: usize = 200;

/// Numbers of all matching entries, of which [`SearchResultsDto`] holds one page. Sections that
/// were not asked for are 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchTotalsDto {
    pub collections: u64,
    pub items: u64,
    pub tags: u64,
    pub albums: u64,
    pub wishlists: u64,
}

/// A group of entries in the results of the quick search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchSection {
    Collections,
    Items,
    Tags,
    Albums,
    Wishlists,
}

impl SearchSection {
    /// Name in the `section` parameter.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Collections => "collections",
            Self::Items => "items",
            Self::Tags => "tags",
            Self::Albums => "albums",
            Self::Wishlists => "wishlists",
        }
    }
}

/// Single autocomplete suggestion returned by `/api/search/autocomplete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutocompleteEntryDto {
    pub id: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
}

/// Autocomplete response matching Legacy PHP `Autocompleter::findForAutocomplete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutocompleteResultDto {
    pub results: Vec<AutocompleteEntryDto>,
    pub total_results_counter: i64,
}

/// Single filter inside an Advanced Item Search block (`koi_search_filter`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchFilterDto {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub condition: Option<String>,
    #[serde(rename = "type")]
    pub filter_type: String,
    #[serde(default)]
    pub datum_label: Option<String>,
    #[serde(default)]
    pub datum_type: Option<String>,
    pub operator: String,
    #[serde(default)]
    pub value: Option<String>,
}

/// Logical block inside an Advanced Item Search (`koi_search_block`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchBlockDto {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub condition: Option<String>,
    #[serde(default)]
    pub filters: Vec<SearchFilterDto>,
}

/// Saved Advanced Item Search (`koi_search`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchDto {
    pub id: String,
    pub name: String,
    pub number_of_results: Option<i64>,
    pub blocks: Vec<SearchBlockDto>,
    /// How the results are shown.
    pub display_configuration: DisplayConfigurationDto,
}

/// Request payload for `POST /api/advanced-searches`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchCreateRequest {
    pub name: String,
    #[serde(default)]
    pub blocks: Vec<SearchBlockDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_configuration: Option<DisplayConfigurationPatch>,
}

/// Request payload for `PUT /api/advanced-searches/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchUpdateRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub blocks: Option<Vec<SearchBlockDto>>,
    /// Settings that are left out keep their value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_configuration: Option<DisplayConfigurationPatch>,
}

/// Request payload for `POST /api/advanced-searches/execute`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchExecuteRequest {
    #[serde(default)]
    pub blocks: Vec<SearchBlockDto>,
    /// Names of the fields whose values the results need.
    #[serde(default)]
    pub columns: Vec<String>,
}

/// Response payload for executing an Advanced Item Search.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchExecuteResponse {
    pub items: Vec<ItemDto>,
    pub total_items: usize,
}

/// Unique `(label, type)` datum option for the Advanced Item Search builder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatumLabelOptionDto {
    pub label: String,
    #[serde(rename = "type")]
    pub datum_type: String,
}
