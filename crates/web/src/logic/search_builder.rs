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

/// Something that a condition can search in: the name, a relation or a custom field.
#[derive(Debug, PartialEq, Eq)]
pub struct Target {
    /// For [`set_target`].
    pub value: String,
    pub label: String,
    pub selected: bool,
}

/// Separates the type of a custom field from its label, which may contain anything.
const FIELD_PREFIX: &str = "datum:";

fn field_target(label: &str, datum_type: &str, selected: bool) -> Target {
    Target {
        value: format!("{FIELD_PREFIX}{datum_type}:{label}"),
        label: format!("{label} ({datum_type})"),
        selected,
    }
}

/// Everything that `filter` can search in. What it has now is always among it. With tags switched
/// off, only existing tag filters keep that choice.
pub fn targets(
    filter: &SearchFilterDto,
    fields: &[DatumLabelOptionDto],
    tags_enabled: bool,
) -> Vec<Target> {
    let mut targets = Vec::new();
    for (value, label) in [
        ("name", "Item name"),
        ("collection", "Collection"),
        ("tag", "Tag"),
    ] {
        let selected = filter.filter_type == value;
        if value != "tag" || tags_enabled || selected {
            targets.push(Target {
                value: value.to_string(),
                label: label.to_string(),
                selected,
            });
        }
    }
    let current = (filter.filter_type == "datum").then(|| {
        (
            filter.datum_label.as_deref().unwrap_or_default(),
            filter.datum_type.as_deref().unwrap_or_default(),
        )
    });
    let fields = || {
        fields
            .iter()
            .map(|f| (f.label.as_str(), f.datum_type.as_str()))
    };
    let unlisted = current.filter(|current| !fields().any(|field| field == *current));
    targets.extend(
        unlisted
            .into_iter()
            .chain(fields())
            .map(|field| field_target(field.0, field.1, current == Some(field))),
    );
    targets
}

/// Changes what a filter searches in, to the value of one of its [`targets`].
pub fn set_target(filter: &mut SearchFilterDto, target: &str) {
    let field = target
        .strip_prefix(FIELD_PREFIX)
        .and_then(|field| field.split_once(':'));
    let filter_type = match field {
        Some((datum_type, label)) => {
            filter.datum_label = Some(label.to_string());
            filter.datum_type = Some(datum_type.to_string());
            SearchFilterType::Datum
        }
        None => {
            filter.datum_label = None;
            filter.datum_type = None;
            SearchFilterType::from_str(target).unwrap_or_default()
        }
    };
    filter.filter_type = filter_type.as_str().to_string();
    reset_operator_and_value(filter, filter_type);
}

fn reset_operator_and_value(filter: &mut SearchFilterDto, filter_type: SearchFilterType) {
    filter.operator = SearchOperator::for_filter(filter_type, filter.datum_type.as_deref())
        .first()
        .copied()
        .unwrap_or(SearchOperator::Equal)
        .as_str()
        .to_string();
    filter.value = Some(String::new());
    fill_checkbox_value(filter);
}

/// Changes the operator of a filter.
pub fn set_operator(filter: &mut SearchFilterDto, operator: &str) {
    filter.operator = operator.to_string();
    fill_checkbox_value(filter);
}

/// The blocks of a saved search as the form shows them. Earlier versions saved an empty value for
/// checkbox fields while the form showed "Unchecked".
pub fn loaded_blocks(mut blocks: Vec<SearchBlockDto>) -> Vec<SearchBlockDto> {
    for filter in blocks.iter_mut().flat_map(|block| &mut block.filters) {
        fill_checkbox_value(filter);
    }
    if blocks.is_empty() {
        blocks.push(default_block(true));
    }
    blocks
}

/// Checkbox fields have no empty choice, so they start as "Unchecked", like in Legacy PHP.
fn fill_checkbox_value(filter: &mut SearchFilterDto) {
    let is_checkbox = filter.filter_type == SearchFilterType::Datum.as_str()
        && filter.datum_type.as_deref() == Some("checkbox");
    let needs_value =
        SearchOperator::from_str(&filter.operator).map_or(true, SearchOperator::requires_value);
    let is_empty = filter
        .value
        .as_deref()
        .is_none_or(|value| value.trim().is_empty());
    if is_checkbox && needs_value && is_empty {
        filter.value = Some("0".to_string());
    }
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
    fn a_custom_field_starts_with_a_valid_operator_and_no_value() {
        let mut filter = named_filter("old", true);
        set_target(&mut filter, "datum:rating:Score");
        assert_eq!(filter.filter_type, "datum");
        assert_eq!(filter.datum_label.as_deref(), Some("Score"));
        assert_eq!(filter.datum_type.as_deref(), Some("rating"));
        assert!(is_allowed(&filter, SearchFilterType::Datum));
        assert_eq!(filter.value.as_deref(), Some(""));
    }

    #[test]
    fn changing_away_from_datum_forgets_the_field() {
        let mut filter = default_filter(true);
        set_target(&mut filter, "datum:rating:Score");
        set_target(&mut filter, "tag");
        assert_eq!(filter.filter_type, "tag");
        assert_eq!(filter.datum_label, None);
        assert_eq!(filter.datum_type, None);
        assert!(is_allowed(&filter, SearchFilterType::Tag));
    }

    #[test]
    fn changing_the_datum_field_resets_operator_and_value() {
        let mut filter = named_filter("old", false);
        set_target(&mut filter, "datum:date:Bought: on");
        assert_eq!(filter.datum_label.as_deref(), Some("Bought: on"));
        assert_eq!(filter.datum_type.as_deref(), Some("date"));
        assert!(is_allowed(&filter, SearchFilterType::Datum));
        assert_eq!(filter.value.as_deref(), Some(""));
        assert_eq!(filter.condition.as_deref(), Some("and"));
    }

    fn checkbox_filter(operator: &str, value: Option<&str>) -> SearchFilterDto {
        SearchFilterDto {
            filter_type: "datum".to_string(),
            datum_label: Some("Signed".to_string()),
            datum_type: Some("checkbox".to_string()),
            operator: operator.to_string(),
            value: value.map(ToString::to_string),
            ..default_filter(true)
        }
    }

    #[test]
    fn checkbox_filters_start_as_unchecked() {
        let mut filter = SearchFilterDto {
            datum_type: Some("text".to_string()),
            ..checkbox_filter("contains", Some("old"))
        };
        set_target(&mut filter, "datum:checkbox:Signed");
        assert_eq!(filter.value.as_deref(), Some("0"));

        let mut filter = named_filter("old", true);
        set_target(&mut filter, "datum:checkbox:Signed");
        assert_eq!(filter.value.as_deref(), Some("0"));

        let mut filter = checkbox_filter("exists", None);
        set_operator(&mut filter, "not-equal");
        assert_eq!(filter.operator, "not-equal");
        assert_eq!(filter.value.as_deref(), Some("0"));

        let mut filter = checkbox_filter("equal", Some("1"));
        set_operator(&mut filter, "not-equal");
        assert_eq!(filter.value.as_deref(), Some("1"));
    }

    #[test]
    fn saved_checkbox_filters_without_a_value_mean_unchecked() {
        let mut block = default_block(true);
        block.filters = vec![
            checkbox_filter("equal", Some("")),
            checkbox_filter("not-equal", None),
            checkbox_filter("equal", Some("1")),
            checkbox_filter("exists", None),
            named_filter("", false),
        ];
        let blocks = loaded_blocks(vec![block]);
        let values: Vec<_> = blocks[0]
            .filters
            .iter()
            .map(|filter| filter.value.as_deref())
            .collect();
        assert_eq!(values, [Some("0"), Some("0"), Some("1"), None, Some("")]);
        assert_eq!(loaded_blocks(Vec::new()), [default_block(true)]);
    }

    #[test]
    fn only_existing_filters_offer_tags_that_are_switched_off() {
        let offers_tags = |current: &SearchFilterDto, enabled| {
            let targets = targets(current, &[], enabled);
            targets.iter().any(|target| target.value == "tag")
        };
        let mut filter = default_filter(true);
        assert!(offers_tags(&filter, true));
        assert!(!offers_tags(&filter, false));
        set_target(&mut filter, "tag");
        assert!(offers_tags(&filter, false));
    }

    #[test]
    fn a_field_that_no_item_has_any_more_stays_selected() {
        let mut filter = default_filter(true);
        set_target(&mut filter, "datum:date:Gone");
        let fields = [rating()];
        let selected: Vec<_> = targets(&filter, &fields, true)
            .into_iter()
            .filter(|target| target.selected)
            .collect();
        assert_eq!(selected, [field_target("Gone", "date", true)]);

        set_target(&mut filter, "datum:rating:Score");
        let targets = targets(&filter, &fields, true);
        assert_eq!(targets.len(), 4);
        assert!(targets[3].selected);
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
