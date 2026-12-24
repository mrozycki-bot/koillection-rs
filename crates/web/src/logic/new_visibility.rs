//! The visibility of a new entry in a form.

/// Follows the visibility of the parent, for example the collection of an item, until the user
/// chooses one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewVisibility {
    value: String,
    chosen: bool,
}

impl NewVisibility {
    /// `parent` is the parent's own visibility, not its final one, as in Legacy PHP.
    pub fn from_parent(parent: &str) -> Self {
        Self {
            value: parent.to_string(),
            chosen: false,
        }
    }

    /// The visibility of an entry that exists already. It never follows the parent.
    pub fn from_saved(visibility: &str) -> Self {
        Self {
            value: visibility.to_string(),
            chosen: true,
        }
    }

    pub fn get(&self) -> &str {
        &self.value
    }

    /// Records the visibility that the user chose.
    pub fn choose(&mut self, visibility: String) {
        self.value = visibility;
        self.chosen = true;
    }

    /// Another parent was selected.
    pub fn follow(&mut self, parent: &str) {
        if !self.chosen {
            self.value = parent.to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_parent_until_the_user_chooses() {
        let mut visibility = NewVisibility::from_parent("private");
        assert_eq!(visibility.get(), "private");
        visibility.follow("internal");
        assert_eq!(visibility.get(), "internal");

        visibility.choose("public".to_string());
        visibility.follow("private");
        assert_eq!(visibility.get(), "public");
    }

    #[test]
    fn choosing_the_same_value_also_counts() {
        let mut visibility = NewVisibility::from_parent("private");
        visibility.choose("private".to_string());
        visibility.follow("public");
        assert_eq!(visibility.get(), "private");
    }

    #[test]
    fn a_saved_entry_keeps_its_visibility() {
        let mut visibility = NewVisibility::from_saved("public");
        visibility.follow("private");
        assert_eq!(visibility.get(), "public");
    }
}
