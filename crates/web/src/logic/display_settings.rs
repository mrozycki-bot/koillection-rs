//! Updates of display configurations. Fields that the user did not change are left as `None`, which
//! keeps their value on the server; `Some(None)` clears them.

use koillection_shared::{
    DisplayConfigurationDto, DisplayConfigurationPatch, DisplayConfigurationSpaDto,
};

use crate::logic::columns::unique_columns;

/// Display mode of a new configuration.
pub const DEFAULT_DISPLAY_MODE: &str = "grid";

/// What a list of items or collections shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListOptions {
    /// Names of the fields that are columns of the table, in this order.
    pub columns: Vec<String>,
    pub show_visibility: bool,
    pub show_actions: bool,
    pub show_number_of_children: bool,
    pub show_number_of_items: bool,
    pub show_item_quantities: bool,
}

macro_rules! impl_from_configuration {
    ($($dto:ty),+) => {
        $(impl From<&$dto> for ListOptions {
            fn from(config: &$dto) -> Self {
                Self {
                    columns: unique_columns(config.columns.as_deref().unwrap_or_default()),
                    show_visibility: config.show_visibility,
                    show_actions: config.show_actions,
                    show_number_of_children: config.show_number_of_children,
                    show_number_of_items: config.show_number_of_items,
                    show_item_quantities: config.show_item_quantities,
                }
            }
        })+
    };
}

impl_from_configuration!(DisplayConfigurationDto, DisplayConfigurationSpaDto);

impl ListOptions {
    /// Adds the options that differ from the saved ones to `patch`.
    pub fn add_changes(
        &self,
        saved: &Self,
        patch: DisplayConfigurationPatch,
    ) -> DisplayConfigurationPatch {
        let switch = |new: bool, old: bool| (new != old).then_some(new);
        DisplayConfigurationPatch {
            columns: (self.columns != saved.columns).then(|| Some(self.columns.clone())),
            show_visibility: switch(self.show_visibility, saved.show_visibility),
            show_actions: switch(self.show_actions, saved.show_actions),
            show_number_of_children: switch(
                self.show_number_of_children,
                saved.show_number_of_children,
            ),
            show_number_of_items: switch(self.show_number_of_items, saved.show_number_of_items),
            show_item_quantities: switch(self.show_item_quantities, saved.show_item_quantities),
            ..patch
        }
    }
}

/// What the user can change about a list in its display settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DisplaySettings {
    pub display_mode: String,
    /// Empty for the default heading.
    pub heading: String,
    /// Empty for the default sorting.
    pub sorting_property: String,
    /// Type of the field that `sorting_property` names. Legacy PHP sorts by it.
    pub sorting_type: Option<String>,
    pub sorting_direction: String,
    pub options: ListOptions,
}

macro_rules! impl_settings_from_configuration {
    ($($dto:ty),+) => {
        $(impl From<&$dto> for DisplaySettings {
            fn from(config: &$dto) -> Self {
                Self {
                    display_mode: config.display_mode.clone(),
                    heading: config.label.clone().unwrap_or_default(),
                    sorting_property: config.sorting_property.clone().unwrap_or_default(),
                    sorting_type: config.sorting_type.clone(),
                    sorting_direction: config.sorting_direction.clone(),
                    options: config.into(),
                }
            }
        })+
    };
}

impl_settings_from_configuration!(DisplayConfigurationDto, DisplayConfigurationSpaDto);

impl DisplaySettings {
    /// Whether the sorting changed to a field of the items, so its type has to be known. `fixed`
    /// are the other values that the list can be sorted by.
    pub fn sorts_by_new_field(&self, saved: &Self, fixed: &[(&str, &str)]) -> bool {
        self.sorting_property != saved.sorting_property
            && !fixed
                .iter()
                .any(|(value, _)| *value == self.sorting_property)
    }

    /// The update that turns `saved` into these settings.
    pub fn patch(&self, saved: &Self) -> DisplayConfigurationPatch {
        let filled = |text: &str| {
            Some(text.trim())
                .filter(|t| !t.is_empty())
                .map(String::from)
        };
        let changed = |new: &String, old: &String| (new != old).then(|| new.clone());
        let property = changed(&self.sorting_property, &saved.sorting_property);
        let patch = DisplayConfigurationPatch {
            display_mode: changed(&self.display_mode, &saved.display_mode),
            label: (self.heading != saved.heading).then(|| filled(&self.heading)),
            sorting_type: property.is_some().then(|| self.sorting_type.clone()),
            sorting_property: property.map(|property| filled(&property)),
            sorting_direction: changed(&self.sorting_direction, &saved.sorting_direction),
            ..Default::default()
        };
        self.options.add_changes(&saved.options, patch)
    }
}

/// Update of the display mode alone, or `None` when it is still the saved one.
pub fn changed_mode_patch(saved: &str, selected: &str) -> Option<DisplayConfigurationPatch> {
    (selected != saved).then(|| DisplayConfigurationPatch {
        display_mode: Some(selected.to_string()),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_changed_list_options_are_sent() {
        let mut config = DisplayConfigurationDto {
            columns: None,
            ..Default::default()
        };
        let saved = ListOptions::from(&config);
        let patch = DisplayConfigurationPatch {
            display_mode: Some("list".to_string()),
            label: Some(None),
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(saved.add_changes(&saved, patch)).unwrap(),
            json!({"displayMode": "list", "label": null})
        );

        config.columns = Some(vec!["Pages".into(), "Author".into(), "Pages".into()]);
        config.show_actions = false;
        let changed = ListOptions::from(&config);
        assert_eq!(
            serde_json::to_value(changed.add_changes(&saved, Default::default())).unwrap(),
            json!({"columns": ["Pages", "Author"], "showActions": false})
        );
        assert_eq!(
            serde_json::to_value(saved.add_changes(&changed, Default::default())).unwrap(),
            json!({"columns": [], "showActions": true})
        );
    }

    #[test]
    fn changed_mode_patch_is_sent_only_for_another_mode() {
        assert_eq!(changed_mode_patch("list", "list"), None);
        assert_eq!(
            serde_json::to_value(changed_mode_patch(DEFAULT_DISPLAY_MODE, "list")).unwrap(),
            json!({"displayMode": "list"})
        );
    }

    #[test]
    fn only_a_newly_chosen_field_needs_a_type() {
        let by = |property: &str| DisplaySettings {
            sorting_property: property.to_string(),
            ..Default::default()
        };
        let fixed = [("", "Name"), ("createdAt", "Date added")];
        assert!(by("Pages").sorts_by_new_field(&by(""), &fixed));
        assert!(by("Pages").sorts_by_new_field(&by("Year"), &fixed));
        assert!(!by("Pages").sorts_by_new_field(&by("Pages"), &fixed));
        assert!(!by("").sorts_by_new_field(&by("Pages"), &fixed));
        assert!(!by("createdAt").sorts_by_new_field(&by(""), &fixed));
    }

    #[test]
    fn a_settings_patch_contains_only_changes() {
        let saved = DisplaySettings {
            display_mode: "grid".to_string(),
            heading: "Novels".to_string(),
            sorting_property: "Pages".to_string(),
            sorting_type: Some("number".to_string()),
            sorting_direction: "ASC".to_string(),
            options: ListOptions::default(),
        };
        let patch = |edit: fn(&mut DisplaySettings)| {
            let mut changed = saved.clone();
            edit(&mut changed);
            serde_json::to_value(changed.patch(&saved)).unwrap()
        };
        assert_eq!(patch(|_| ()), json!({}));
        assert_eq!(patch(|s| s.heading = " ".into()), json!({"label": null}));
        assert_eq!(
            patch(|s| {
                s.sorting_property = String::new();
                s.sorting_type = None;
            }),
            json!({"sortingProperty": null, "sortingType": null})
        );
        assert_eq!(
            patch(|s| {
                s.sorting_property = "Author".into();
                s.sorting_type = Some("text".into());
                s.options.columns = vec!["Author".into()];
            }),
            json!({"sortingProperty": "Author", "sortingType": "text", "columns": ["Author"]})
        );
    }
}
