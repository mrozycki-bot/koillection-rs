//! The order of a table that the user has chosen with its headings.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Ascending,
    Descending,
}

impl Direction {
    pub fn is_ascending(self) -> bool {
        self == Self::Ascending
    }
}

/// How the server sorts items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableSort {
    /// `None` for the name.
    property: Option<String>,
    direction: Direction,
}

impl TableSort {
    pub const QUANTITY: &'static str = "koi-quantity";

    /// The order that is stored in display settings.
    pub fn stored(property: Option<&str>, direction: &str) -> Self {
        Self {
            property: property
                .filter(|property| !matches!(*property, "" | "name"))
                .map(String::from),
            direction: if direction == "DESC" {
                Direction::Descending
            } else {
                Direction::Ascending
            },
        }
    }

    pub fn property(&self) -> Option<&str> {
        self.property.as_deref()
    }

    /// The parameter of the API.
    pub fn direction(&self) -> &'static str {
        match self.direction {
            Direction::Ascending => "ASC",
            Direction::Descending => "DESC",
        }
    }

    /// The direction of a column, or `None` if another one decides the order.
    pub fn direction_of(&self, property: Option<&str>) -> Option<Direction> {
        (self.property() == property).then_some(self.direction)
    }

    /// The order after a click on the heading of a column.
    pub fn after_click(&self, property: Option<&str>) -> Self {
        let direction = match self.direction_of(property) {
            Some(Direction::Ascending) => Direction::Descending,
            _ => Direction::Ascending,
        };
        Self {
            property: property.map(String::from),
            direction,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_sorts_and_a_second_one_turns_the_order() {
        let stored = TableSort::stored(None, "ASC");
        assert_eq!(stored.direction_of(None), Some(Direction::Ascending));
        let by_year = stored.after_click(Some("Year"));
        assert_eq!(
            (by_year.property(), by_year.direction()),
            (Some("Year"), "ASC")
        );
        assert_eq!(by_year.direction_of(None), None);
        assert_eq!(by_year.after_click(Some("Year")).direction(), "DESC");
        assert_eq!(by_year.after_click(None), stored);
    }

    #[test]
    fn stored_settings_name_the_column() {
        assert_eq!(TableSort::stored(Some("name"), "DESC").property(), None);
        assert_eq!(TableSort::stored(Some(""), "DESC").direction(), "DESC");
        // Not a column, so no heading is marked
        let by_date = TableSort::stored(Some("createdAt"), "ASC");
        assert_eq!(by_date.direction_of(None), None);
        assert_eq!(by_date.after_click(None).direction(), "ASC");
    }
}
