use chrono::NaiveDateTime;
use koillection_shared::{
    DisplayConfigurationDto, DisplayConfigurationPatch, DisplayConfigurationSpaDto, DisplayMode,
    SortingDirection,
};
use sqlx::types::Json;
use std::str::FromStr;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct DisplayConfigurationRow {
    pub id: String,
    pub owner_id: Option<String>,
    pub label: Option<String>,
    pub display_mode: String,
    pub sorting_property: Option<String>,
    pub sorting_type: Option<String>,
    pub sorting_direction: String,
    pub show_visibility: bool,
    pub show_actions: bool,
    pub show_number_of_children: bool,
    pub show_number_of_items: bool,
    pub show_item_quantities: bool,
    pub columns: Option<Json<Vec<String>>>,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
}

impl DisplayConfigurationRow {
    pub fn sanitized_columns(&self) -> Option<Vec<String>> {
        self.columns.as_ref().map(|cols| {
            cols.0
                .iter()
                .filter(|c| !c.is_empty())
                .cloned()
                .collect::<Vec<_>>()
        })
    }

    pub fn to_dto(&self) -> DisplayConfigurationDto {
        DisplayConfigurationDto {
            label: self.label.clone(),
            display_mode: self.display_mode.clone(),
            sorting_property: self.sorting_property.clone(),
            sorting_type: self.sorting_type.clone(),
            sorting_direction: self.sorting_direction.clone(),
            show_visibility: self.show_visibility,
            show_actions: self.show_actions,
            show_number_of_children: self.show_number_of_children,
            show_number_of_items: self.show_number_of_items,
            show_item_quantities: self.show_item_quantities,
            columns: self.sanitized_columns(),
        }
    }

    pub fn to_spa_dto(&self) -> DisplayConfigurationSpaDto {
        DisplayConfigurationSpaDto {
            id: self.id.trim().to_string(),
            label: self.label.clone(),
            display_mode: self.display_mode.clone(),
            sorting_property: self.sorting_property.clone(),
            sorting_type: self.sorting_type.clone(),
            sorting_direction: self.sorting_direction.clone(),
            show_visibility: self.show_visibility,
            show_actions: self.show_actions,
            show_number_of_children: self.show_number_of_children,
            show_number_of_items: self.show_number_of_items,
            show_item_quantities: self.show_item_quantities,
            columns: self.sanitized_columns(),
        }
    }
}

pub fn sanitize_columns(columns: Option<Vec<String>>) -> Option<Vec<String>> {
    columns.map(|list| list.into_iter().filter(|c| !c.is_empty()).collect())
}

pub fn validate_display_configuration_patch(
    patch: &DisplayConfigurationPatch,
) -> Result<(), String> {
    if let Some(ref mode) = patch.display_mode {
        DisplayMode::from_str(mode)?;
    }
    if let Some(ref dir) = patch.sorting_direction {
        SortingDirection::from_str(dir)?;
    }
    Ok(())
}
