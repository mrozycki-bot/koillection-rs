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

    /// Returns `true` for media/upload types whose `value` must be null (`image`, `sign`, `file`, `video`).
    pub fn is_media(self) -> bool {
        matches!(self, Self::Image | Self::Sign | Self::File | Self::Video)
    }

    /// Returns `true` for layout/structural types (`blank-line`, `section`).
    pub fn is_structure(self) -> bool {
        matches!(self, Self::BlankLine | Self::Section)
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
