use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Visibility levels for collections, items, wishlists, albums, and user profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Visibility {
    #[default]
    Public,
    Internal,
    Private,
}

impl Visibility {
    pub const ALL: [&'static str; 3] = ["public", "internal", "private"];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Internal => "internal",
            Self::Private => "private",
        }
    }

    /// Computes effective `final_visibility` matching Legacy PHP `VisibleTrait::setFinalVisibility()`:
    /// strictest of own visibility and `parent_visibility` (`private` > `internal` > `public`).
    pub fn compute_final(own: Self, parent: Option<Self>) -> Self {
        match (own, parent) {
            (own, None) => own,
            (Self::Public, Some(Self::Public)) => Self::Public,
            (Self::Private, _) | (_, Some(Self::Private)) => Self::Private,
            _ => Self::Internal,
        }
    }
}

impl fmt::Display for Visibility {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Visibility {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "public" => Ok(Self::Public),
            "internal" => Ok(Self::Internal),
            "private" => Ok(Self::Private),
            other => Err(format!("Invalid visibility: {other}")),
        }
    }
}

/// Display modes for collections, items, wishlists, and albums.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DisplayMode {
    #[default]
    Grid,
    List,
}

impl DisplayMode {
    pub const ALL: [&'static str; 2] = ["grid", "list"];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grid => "grid",
            Self::List => "list",
        }
    }
}

impl fmt::Display for DisplayMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DisplayMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "grid" => Ok(Self::Grid),
            "list" => Ok(Self::List),
            other => Err(format!("Invalid display mode: {other}")),
        }
    }
}

/// Sorting direction for `DisplayConfiguration` and list queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SortingDirection {
    #[default]
    #[serde(rename = "ASC")]
    Asc,
    #[serde(rename = "DESC")]
    Desc,
}

impl SortingDirection {
    pub const ALL: [&'static str; 2] = ["ASC", "DESC"];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Asc => "ASC",
            Self::Desc => "DESC",
        }
    }
}

impl fmt::Display for SortingDirection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SortingDirection {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_uppercase().as_str() {
            "ASC" => Ok(Self::Asc),
            "DESC" => Ok(Self::Desc),
            _ => Err(format!("Invalid sorting direction: {s}")),
        }
    }
}

/// Reserved sorting/column labels matching Legacy PHP `ReservedLabelEnum`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReservedLabel {
    #[serde(rename = "koi-number-of-items")]
    NumberOfItems,
    #[serde(rename = "koi-number-of-children")]
    NumberOfChildren,
    #[serde(rename = "koi-quantity")]
    Quantity,
}

impl ReservedLabel {
    pub const NUMBER_OF_ITEMS: &'static str = "koi-number-of-items";
    pub const NUMBER_OF_CHILDREN: &'static str = "koi-number-of-children";
    pub const QUANTITY: &'static str = "koi-quantity";

    pub fn as_str(self) -> &'static str {
        match self {
            Self::NumberOfItems => Self::NUMBER_OF_ITEMS,
            Self::NumberOfChildren => Self::NUMBER_OF_CHILDREN,
            Self::Quantity => Self::QUANTITY,
        }
    }
}

impl fmt::Display for ReservedLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ReservedLabel {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            Self::NUMBER_OF_ITEMS => Ok(Self::NumberOfItems),
            Self::NUMBER_OF_CHILDREN => Ok(Self::NumberOfChildren),
            Self::QUANTITY => Ok(Self::Quantity),
            other => Err(format!("Unknown reserved label: {other}")),
        }
    }
}

/// All 18 custom metadata (`Datum`) types matching Legacy PHP `App\Enum\DatumTypeEnum`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DatumType {
    #[default]
    Text,
    Textarea,
    Markdown,
    Country,
    Date,
    Rating,
    Number,
    Price,
    Link,
    List,
    ChoiceList,
    Checkbox,
    Image,
    File,
    Sign,
    Video,
    BlankLine,
    Section,
}

impl DatumType {
    pub const ALL: [Self; 18] = [
        Self::Text,
        Self::Textarea,
        Self::Markdown,
        Self::Country,
        Self::Date,
        Self::Rating,
        Self::Number,
        Self::Price,
        Self::Link,
        Self::List,
        Self::ChoiceList,
        Self::Checkbox,
        Self::Image,
        Self::File,
        Self::Sign,
        Self::Video,
        Self::BlankLine,
        Self::Section,
    ];

    /// Types that a CSV column can be imported as.
    pub const AVAILABLE_FOR_IMPORT: [Self; 11] = [
        Self::Text,
        Self::Textarea,
        Self::Markdown,
        Self::Link,
        Self::List,
        Self::Country,
        Self::Date,
        Self::Rating,
        Self::Number,
        Self::Price,
        Self::Checkbox,
    ];

    pub const ALL_STRS: [&'static str; 18] = [
        "text",
        "textarea",
        "markdown",
        "country",
        "date",
        "rating",
        "number",
        "price",
        "link",
        "list",
        "choice-list",
        "checkbox",
        "image",
        "file",
        "sign",
        "video",
        "blank-line",
        "section",
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Textarea => "textarea",
            Self::Markdown => "markdown",
            Self::Country => "country",
            Self::Date => "date",
            Self::Rating => "rating",
            Self::Number => "number",
            Self::Price => "price",
            Self::Link => "link",
            Self::List => "list",
            Self::ChoiceList => "choice-list",
            Self::Checkbox => "checkbox",
            Self::Image => "image",
            Self::File => "file",
            Self::Sign => "sign",
            Self::Video => "video",
            Self::BlankLine => "blank-line",
            Self::Section => "section",
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Textarea => "Textarea",
            Self::Markdown => "Markdown",
            Self::Country => "Country",
            Self::Date => "Date",
            Self::Rating => "Rating",
            Self::Number => "Number",
            Self::Price => "Price",
            Self::Link => "Link",
            Self::List => "List",
            Self::ChoiceList => "Choice list",
            Self::Checkbox => "Checkbox",
            Self::Image => "Image",
            Self::File => "File",
            Self::Sign => "Signature",
            Self::Video => "Video",
            Self::BlankLine => "Blank line",
            Self::Section => "Section",
        }
    }

    /// Types that can be a column of a list (`DatumTypeEnum::TEXT_TYPES`).
    pub const AVAILABLE_AS_COLUMN: [&'static str; 13] = [
        "text",
        "textarea",
        "markdown",
        "country",
        "date",
        "rating",
        "number",
        "price",
        "link",
        "file",
        "list",
        "choice-list",
        "checkbox",
    ];

    /// Datum types searchable by quick search & autocomplete (`DatumTypeEnum::AVAILABLE_FOR_SEARCH`).
    pub const AVAILABLE_FOR_SEARCH: [&'static str; 5] =
        ["text", "list", "choice-list", "textarea", "markdown"];

    /// Datum types available for collection/wish scraping (`DatumTypeEnum::AVAILABLE_FOR_SCRAPING`).
    pub const AVAILABLE_FOR_SCRAPING: [&'static str; 5] =
        ["text", "textarea", "list", "link", "country"];

    /// Datum types available for item scraping (`DatumTypeEnum::AVAILABLE_FOR_ITEM_SCRAPING`).
    pub const AVAILABLE_FOR_ITEM_SCRAPING: [&'static str; 7] = [
        "text", "textarea", "list", "country", "link", "image", "price",
    ];

    /// Returns `true` for media/upload types whose `value` must be null (`image`, `sign`, `file`, `video`).
    pub fn is_media(self) -> bool {
        matches!(self, Self::Image | Self::Sign | Self::File | Self::Video)
    }

    /// Returns `true` for layout/structural types (`blank-line`, `section`).
    pub fn is_structure(self) -> bool {
        matches!(self, Self::BlankLine | Self::Section)
    }
}

/// Logical condition combining blocks or filters in Advanced Item Search (`ConditionEnum`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchCondition {
    #[default]
    And,
    Or,
}

impl SearchCondition {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::And => "and",
            Self::Or => "or",
        }
    }
}

impl fmt::Display for SearchCondition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SearchCondition {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "and" => Ok(Self::And),
            "or" => Ok(Self::Or),
            other => Err(format!("Invalid search condition: {other}")),
        }
    }
}

/// Filter target type in Advanced Item Search (`TypeEnum`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchFilterType {
    #[default]
    Name,
    Datum,
    Collection,
    Tag,
}

impl SearchFilterType {
    pub const ALL: [Self; 4] = [Self::Name, Self::Collection, Self::Tag, Self::Datum];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Datum => "datum",
            Self::Collection => "collection",
            Self::Tag => "tag",
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Datum => "Datum",
            Self::Collection => "Collection",
            Self::Tag => "Tag",
        }
    }
}

impl fmt::Display for SearchFilterType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SearchFilterType {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "name" => Ok(Self::Name),
            "datum" => Ok(Self::Datum),
            "collection" => Ok(Self::Collection),
            "tag" => Ok(Self::Tag),
            other => Err(format!("Invalid search filter type: {other}")),
        }
    }
}

/// Filter operator in Advanced Item Search (`OperatorEnum`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SearchOperator {
    #[default]
    Equal,
    NotEqual,
    Contains,
    DoesNotContain,
    Superior,
    SuperiorOrEqual,
    Inferior,
    InferiorOrEqual,
    Empty,
    NotEmpty,
    Exists,
    DoesNotExist,
}

impl SearchOperator {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Equal => "equal",
            Self::NotEqual => "not-equal",
            Self::Contains => "contains",
            Self::DoesNotContain => "does-not-contain",
            Self::Superior => "superior",
            Self::SuperiorOrEqual => "superior-or-equal",
            Self::Inferior => "inferior",
            Self::InferiorOrEqual => "inferior-or-equal",
            Self::Empty => "empty",
            Self::NotEmpty => "not-empty",
            Self::Exists => "exists",
            Self::DoesNotExist => "does-not-exist",
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::Equal => "Equals (=)",
            Self::NotEqual => "Not equals (!=)",
            Self::Contains => "Contains",
            Self::DoesNotContain => "Does not contain",
            Self::Superior => "Greater than (>)",
            Self::SuperiorOrEqual => "Greater or equal (>=)",
            Self::Inferior => "Less than (<)",
            Self::InferiorOrEqual => "Less or equal (<=)",
            Self::Empty => "Is empty",
            Self::NotEmpty => "Is not empty",
            Self::Exists => "Exists",
            Self::DoesNotExist => "Does not exist",
        }
    }

    pub fn requires_value(self) -> bool {
        !matches!(
            self,
            Self::Empty | Self::NotEmpty | Self::Exists | Self::DoesNotExist
        )
    }

    /// Valid operators for a given filter type and optional datum type (matching `OperatorEnum::getOperatorsByType`).
    pub fn for_filter(filter_type: SearchFilterType, datum_type: Option<&str>) -> Vec<Self> {
        match filter_type {
            SearchFilterType::Name => vec![
                Self::Equal,
                Self::NotEqual,
                Self::Contains,
                Self::DoesNotContain,
            ],
            SearchFilterType::Collection | SearchFilterType::Tag => {
                vec![Self::Equal, Self::NotEqual]
            }
            SearchFilterType::Datum => {
                let mut ops = match datum_type.unwrap_or("text") {
                    "text" | "textarea" | "markdown" | "link" => vec![
                        Self::Equal,
                        Self::NotEqual,
                        Self::Contains,
                        Self::DoesNotContain,
                    ],
                    "country" | "checkbox" => vec![Self::Equal, Self::NotEqual],
                    "date" | "number" | "rating" | "price" => vec![
                        Self::Equal,
                        Self::NotEqual,
                        Self::Superior,
                        Self::SuperiorOrEqual,
                        Self::Inferior,
                        Self::InferiorOrEqual,
                    ],
                    "list" | "choice-list" => vec![Self::Contains, Self::DoesNotContain],
                    _ => Vec::new(),
                };
                ops.extend([
                    Self::Empty,
                    Self::NotEmpty,
                    Self::Exists,
                    Self::DoesNotExist,
                ]);
                ops
            }
        }
    }
}

impl fmt::Display for SearchOperator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SearchOperator {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "equal" | "=" => Ok(Self::Equal),
            "not-equal" | "!=" => Ok(Self::NotEqual),
            "contains" => Ok(Self::Contains),
            "does-not-contain" | "not contains" => Ok(Self::DoesNotContain),
            "superior" | ">" => Ok(Self::Superior),
            "superior-or-equal" | ">=" => Ok(Self::SuperiorOrEqual),
            "inferior" | "<" => Ok(Self::Inferior),
            "inferior-or-equal" | "<=" => Ok(Self::InferiorOrEqual),
            "empty" => Ok(Self::Empty),
            "not-empty" | "not empty" => Ok(Self::NotEmpty),
            "exists" => Ok(Self::Exists),
            "does-not-exist" | "does not exist" => Ok(Self::DoesNotExist),
            other => Err(format!("Invalid search operator: {other}")),
        }
    }
}

impl fmt::Display for DatumType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DatumType {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "text" => Ok(Self::Text),
            "textarea" => Ok(Self::Textarea),
            "markdown" => Ok(Self::Markdown),
            "country" => Ok(Self::Country),
            "date" => Ok(Self::Date),
            "rating" => Ok(Self::Rating),
            "number" => Ok(Self::Number),
            "price" => Ok(Self::Price),
            "link" => Ok(Self::Link),
            "list" => Ok(Self::List),
            "choice-list" => Ok(Self::ChoiceList),
            "checkbox" => Ok(Self::Checkbox),
            "image" => Ok(Self::Image),
            "file" => Ok(Self::File),
            "sign" => Ok(Self::Sign),
            "video" => Ok(Self::Video),
            "blank-line" => Ok(Self::BlankLine),
            "section" => Ok(Self::Section),
            other => Err(format!("Invalid datum type: {other}")),
        }
    }
}

/// Entity target type for a scraper (`App\Enum\ScraperTypeEnum`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScraperType {
    #[default]
    Item,
    Collection,
    Wish,
}

impl ScraperType {
    pub const ALL: [&'static str; 3] = ["item", "collection", "wish"];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Item => "item",
            Self::Collection => "collection",
            Self::Wish => "wish",
        }
    }

    pub fn allowed_datum_types(self) -> &'static [&'static str] {
        match self {
            Self::Item => &DatumType::AVAILABLE_FOR_ITEM_SCRAPING,
            Self::Collection | Self::Wish => &DatumType::AVAILABLE_FOR_SCRAPING,
        }
    }
}

impl fmt::Display for ScraperType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ScraperType {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "item" => Ok(Self::Item),
            "collection" => Ok(Self::Collection),
            "wish" => Ok(Self::Wish),
            other => Err(format!("Invalid scraper type: {other}")),
        }
    }
}

/// Source format for a scraper (`App\Enum\ScraperContentTypeEnum`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScraperContentType {
    #[default]
    Html,
    Json,
}

impl ScraperContentType {
    pub const ALL: [&'static str; 2] = ["html", "json"];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Json => "json",
        }
    }
}

impl fmt::Display for ScraperContentType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ScraperContentType {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "html" => Ok(Self::Html),
            "json" => Ok(Self::Json),
            other => Err(format!("Invalid scraper content type: {other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_compute_final_matches_legacy_precedence() {
        use Visibility::*;
        assert_eq!(Visibility::compute_final(Public, None), Public);
        assert_eq!(Visibility::compute_final(Internal, None), Internal);
        assert_eq!(Visibility::compute_final(Private, None), Private);

        assert_eq!(Visibility::compute_final(Public, Some(Public)), Public);
        assert_eq!(Visibility::compute_final(Public, Some(Internal)), Internal);
        assert_eq!(Visibility::compute_final(Public, Some(Private)), Private);

        assert_eq!(Visibility::compute_final(Internal, Some(Public)), Internal);
        assert_eq!(
            Visibility::compute_final(Internal, Some(Internal)),
            Internal
        );
        assert_eq!(Visibility::compute_final(Internal, Some(Private)), Private);

        assert_eq!(Visibility::compute_final(Private, Some(Public)), Private);
        assert_eq!(Visibility::compute_final(Private, Some(Internal)), Private);
        assert_eq!(Visibility::compute_final(Private, Some(Private)), Private);
    }

    #[test]
    fn enums_serialize_to_legacy_strings() {
        assert_eq!(
            serde_json::to_string(&Visibility::Internal).unwrap(),
            "\"internal\""
        );
        assert_eq!(
            serde_json::to_string(&DisplayMode::List).unwrap(),
            "\"list\""
        );
        assert_eq!(
            serde_json::to_string(&SortingDirection::Desc).unwrap(),
            "\"DESC\""
        );
        assert_eq!(
            serde_json::to_string(&ReservedLabel::NumberOfItems).unwrap(),
            "\"koi-number-of-items\""
        );
        assert_eq!(
            serde_json::to_string(&ReservedLabel::NumberOfChildren).unwrap(),
            "\"koi-number-of-children\""
        );
        assert_eq!(
            serde_json::to_string(&ReservedLabel::Quantity).unwrap(),
            "\"koi-quantity\""
        );
    }
}
