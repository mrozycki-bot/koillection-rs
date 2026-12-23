//! Editing rules of the advanced search form.
//!
//! The first block, and the first filter of each block, never have an `and`/`or` condition.

use std::str::FromStr;

use koillection_shared::{
    DatumLabelOptionDto, SearchBlockDto, SearchFilterDto, SearchFilterType, SearchOperator,
};

fn default_condition(is_first: bool) -> Option<String> {
    (!is_first).then(|| "and".to_string())
}

pub fn default_filter(is_first: bool) -> SearchFilterDto {
    SearchFilterDto {
        id: None,
        condition: default_condition(is_first),
        filter_type: "name".to_string(),
        datum_label: None,
        datum_type: None,
        operator: "contains".to_string(),
        value: Some(String::new()),
    }
}

pub fn default_block(is_first: bool) -> SearchBlockDto {
    SearchBlockDto {
        id: None,
        condition: default_condition(is_first),
        filters: vec![default_filter(true)],
    }
}

/// Removes a block, unless it is the only one.
pub fn remove_block(blocks: &mut Vec<SearchBlockDto>, idx: usize) {
    if blocks.len() > 1 {
        blocks.remove(idx);
        blocks[0].condition = None;
    }
}

/// Removes a filter, unless it is the only one in its block.
pub fn remove_filter(filters: &mut Vec<SearchFilterDto>, idx: usize) {
    if filters.len() > 1 {
        filters.remove(idx);
        filters[0].condition = None;
    }
}

/// Operator to show for a filter: its own if the filter type allows it, else the first allowed.
pub fn effective_operator(filter: &SearchFilterDto, allowed: &[SearchOperator]) -> SearchOperator {
    SearchOperator::from_str(&filter.operator)
        .ok()
        .filter(|op| allowed.contains(op))
        .or_else(|| allowed.first().copied())
        .unwrap_or(SearchOperator::Equal)
}

/// Changes what a filter searches in. A datum filter starts on `first_datum`, if there is one.
pub fn set_filter_type(
    filter: &mut SearchFilterDto,
    new_type: SearchFilterType,
    first_datum: Option<&DatumLabelOptionDto>,
) {
    filter.filter_type = new_type.as_str().to_string();
    if new_type == SearchFilterType::Datum {
        if let Some(datum) = first_datum {
            filter.datum_label = Some(datum.label.clone());
            filter.datum_type = Some(datum.datum_type.clone());
        }
    } else {
        filter.datum_label = None;
        filter.datum_type = None;
    }
    reset_operator_and_value(filter, new_type);
}

/// Points a datum filter at another custom field.
pub fn set_datum_field(filter: &mut SearchFilterDto, label: &str, datum_type: &str) {
    filter.datum_label = Some(label.to_string());
    filter.datum_type = Some(datum_type.to_string());
    reset_operator_and_value(filter, SearchFilterType::Datum);
}

fn reset_operator_and_value(filter: &mut SearchFilterDto, filter_type: SearchFilterType) {
    filter.operator = SearchOperator::for_filter(filter_type, filter.datum_type.as_deref())
        .first()
        .copied()
        .unwrap_or(SearchOperator::Equal)
        .as_str()
        .to_string();
    filter.value = Some(String::new());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named_filter(value: &str, is_first: bool) -> SearchFilterDto {
        SearchFilterDto {
            value: Some(value.to_string()),
            ..default_filter(is_first)
        }
    }

    fn values(filters: &[SearchFilterDto]) -> Vec<&str> {
        filters.iter().filter_map(|f| f.value.as_deref()).collect()
    }

    fn rating() -> DatumLabelOptionDto {
        DatumLabelOptionDto {
            label: "Score".to_string(),
            datum_type: "rating".to_string(),
        }
    }

    fn is_allowed(filter: &SearchFilterDto, filter_type: SearchFilterType) -> bool {
        let operator = SearchOperator::from_str(&filter.operator).unwrap();
        SearchOperator::for_filter(filter_type, filter.datum_type.as_deref()).contains(&operator)
    }

    #[test]
    fn only_later_blocks_and_filters_get_a_condition() {
        assert_eq!(default_filter(true).condition, None);
        assert_eq!(default_filter(false).condition.as_deref(), Some("and"));
        assert_eq!(default_block(true).condition, None);
        let later_block = default_block(false);
        assert_eq!(later_block.condition.as_deref(), Some("and"));
        assert_eq!(later_block.filters[0].condition, None);
    }

    #[test]
    fn removing_the_first_filter_clears_the_condition_of_the_new_first() {
        let mut filters = vec![
            named_filter("a", true),
            named_filter("b", false),
            named_filter("c", false),
        ];
        remove_filter(&mut filters, 0);
        assert_eq!(values(&filters), ["b", "c"]);
        assert_eq!(filters[0].condition, None);
        assert_eq!(filters[1].condition.as_deref(), Some("and"));
    }

    #[test]
    fn the_last_filter_cannot_be_removed() {
        let mut filters = vec![named_filter("a", true)];
        remove_filter(&mut filters, 0);
        assert_eq!(values(&filters), ["a"]);
    }

    #[test]
    fn removing_blocks_keeps_one_without_a_condition() {
        let mut second = default_block(false);
        second.filters = vec![named_filter("b", true)];
        let mut blocks = vec![default_block(true), second];
        remove_block(&mut blocks, 0);
        assert_eq!(blocks.len(), 1);
        assert_eq!(values(&blocks[0].filters), ["b"]);
        assert_eq!(blocks[0].condition, None);

        remove_block(&mut blocks, 0);
        assert_eq!(blocks.len(), 1);
    }

    #[test]
    fn changing_to_datum_selects_the_first_field_and_a_valid_operator() {
        let mut filter = named_filter("old", true);
        set_filter_type(&mut filter, SearchFilterType::Datum, Some(&rating()));
        assert_eq!(filter.filter_type, "datum");
        assert_eq!(filter.datum_label.as_deref(), Some("Score"));
        assert_eq!(filter.datum_type.as_deref(), Some("rating"));
        assert!(is_allowed(&filter, SearchFilterType::Datum));
        assert_eq!(filter.value.as_deref(), Some(""));
    }

    #[test]
    fn changing_away_from_datum_forgets_the_field() {
        let mut filter = default_filter(true);
        set_filter_type(&mut filter, SearchFilterType::Datum, Some(&rating()));
        set_filter_type(&mut filter, SearchFilterType::Tag, Some(&rating()));
        assert_eq!(filter.filter_type, "tag");
        assert_eq!(filter.datum_label, None);
        assert_eq!(filter.datum_type, None);
        assert!(is_allowed(&filter, SearchFilterType::Tag));
    }

    #[test]
    fn changing_the_datum_field_resets_operator_and_value() {
        let mut filter = named_filter("old", false);
        set_datum_field(&mut filter, "Bought on", "date");
        assert_eq!(filter.datum_label.as_deref(), Some("Bought on"));
        assert_eq!(filter.datum_type.as_deref(), Some("date"));
        assert!(is_allowed(&filter, SearchFilterType::Datum));
        assert_eq!(filter.value.as_deref(), Some(""));
        assert_eq!(filter.condition.as_deref(), Some("and"));
    }

    #[test]
    fn effective_operator_falls_back_when_the_stored_one_is_not_allowed() {
        let allowed = [SearchOperator::Equal, SearchOperator::NotEqual];
        let mut filter = default_filter(true);
        assert_eq!(effective_operator(&filter, &allowed), SearchOperator::Equal);
        filter.operator = SearchOperator::NotEqual.as_str().to_string();
        assert_eq!(
            effective_operator(&filter, &allowed),
            SearchOperator::NotEqual
        );
        filter.operator = "nonsense".to_string();
        assert_eq!(effective_operator(&filter, &allowed), SearchOperator::Equal);
    }
}
