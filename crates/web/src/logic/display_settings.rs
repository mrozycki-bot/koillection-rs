//! Updates of display configurations. Fields that the user did not change are left as `None`, which
//! keeps their value on the server; `Some(None)` clears them.

use koillection_shared::DisplayConfigurationPatch;

/// Display mode of a new configuration.
pub const DEFAULT_DISPLAY_MODE: &str = "grid";

/// Values of a display settings form for a section that can be sorted.
pub struct SortedSectionSettings<'a> {
    pub display_mode: &'a str,
    /// Empty for the default sorting.
    pub sorting_property: &'a str,
    pub sorting_direction: &'a str,
    pub label: &'a str,
}

/// Update for a section with only a mode and a heading. A blank heading is cleared.
pub fn section_patch(display_mode: &str, label: &str) -> DisplayConfigurationPatch {
    let label = label.trim();
    DisplayConfigurationPatch {
        display_mode: Some(display_mode.to_string()),
        label: Some((!label.is_empty()).then(|| label.to_string())),
        ..Default::default()
    }
}

/// Update for a section with a mode, a heading and sorting.
///
/// The sorting type describes the datum values of the saved sorting property, so it is cleared when
/// the property changes: the properties offered by the forms are not datum labels and have no type.
pub fn sorted_section_patch(
    saved_sorting_property: Option<&str>,
    settings: &SortedSectionSettings,
) -> DisplayConfigurationPatch {
    let property = settings.sorting_property;
    DisplayConfigurationPatch {
        sorting_property: Some((!property.is_empty()).then(|| property.to_string())),
        sorting_type: (property != saved_sorting_property.unwrap_or_default()).then_some(None),
        sorting_direction: Some(settings.sorting_direction.to_string()),
        ..section_patch(settings.display_mode, settings.label)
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

    fn settings<'a>(sorting_property: &'a str, label: &'a str) -> SortedSectionSettings<'a> {
        SortedSectionSettings {
            display_mode: "list",
            sorting_property,
            sorting_direction: "DESC",
            label,
        }
    }

    #[test]
    fn section_patch_trims_the_heading_and_clears_a_blank_one() {
        assert_eq!(
            serde_json::to_value(section_patch("grid", " Shelves ")).unwrap(),
            json!({"displayMode": "grid", "label": "Shelves"})
        );
        assert_eq!(
            serde_json::to_value(section_patch("grid", "  ")).unwrap(),
            json!({"displayMode": "grid", "label": null})
        );
    }

    #[test]
    fn sorted_section_patch_keeps_the_type_of_an_unchanged_property() {
        assert_eq!(
            serde_json::to_value(sorted_section_patch(
                Some("Pages"),
                &settings("Pages", "Novels")
            ))
            .unwrap(),
            json!({
                "displayMode": "list",
                "label": "Novels",
                "sortingProperty": "Pages",
                "sortingDirection": "DESC"
            })
        );
        assert_eq!(
            sorted_section_patch(None, &settings("", "")).sorting_type,
            None
        );
    }

    #[test]
    fn sorted_section_patch_clears_the_type_of_a_changed_property() {
        let to_default = sorted_section_patch(Some("Pages"), &settings("", ""));
        assert_eq!(to_default.sorting_property, Some(None));
        assert_eq!(to_default.sorting_type, Some(None));

        let to_other = sorted_section_patch(Some("Pages"), &settings("createdAt", ""));
        assert_eq!(
            to_other.sorting_property,
            Some(Some("createdAt".to_string()))
        );
        assert_eq!(to_other.sorting_type, Some(None));
    }

    #[test]
    fn changed_mode_patch_is_sent_only_for_another_mode() {
        assert_eq!(changed_mode_patch("list", "list"), None);
        assert_eq!(
            serde_json::to_value(changed_mode_patch(DEFAULT_DISPLAY_MODE, "list")).unwrap(),
            json!({"displayMode": "list"})
        );
    }
}
