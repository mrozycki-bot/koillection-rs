use std::str::FromStr;

use chrono::NaiveDate;
use koillection_shared::{
    extract_id_from_iri, ConstraintViolation, SearchBlockDto, SearchCondition, SearchFilterDto,
    SearchFilterType, SearchNormalizer, SearchOperator,
};
use sqlx::PgPool;

use crate::api::error::ApiError;
use crate::models::item::ItemRow;
use crate::routes::items::ITEM_SELECT_COLUMNS_ALIASED;
use crate::services::like_pattern::contains_pattern;

/// Values that are compared and sorted as numbers. The same values as `is_valid_signed_decimal`.
pub const NUMBER_PATTERN: &str = "^-?([0-9]+|[0-9]*[.][0-9]+)$";

/// Parameterized PostgreSQL query produced by the Advanced Item Search builder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltSearchQuery {
    pub sql: String,
    pub params: Vec<String>,
}

/// Validates and compiles Advanced Item Search blocks into a strictly parameterized
/// PostgreSQL query with mandatory `owner_id` isolation.
///
/// All user-supplied values (search text, datum labels, datum types, IDs, numbers, dates)
/// are bound via `$1, $2, ...` placeholders and are NEVER interpolated into SQL.
pub fn build_advanced_search_query(
    owner_id: &str,
    blocks: &[SearchBlockDto],
) -> Result<BuiltSearchQuery, ApiError> {
    let mut params: Vec<String> = vec![owner_id.trim().to_string()];
    let mut joins: Vec<String> = Vec::new();
    let mut combined_blocks: Option<String> = None;
    let mut datum_alias_counter: usize = 0;

    for (block_idx, block) in blocks.iter().enumerate() {
        let block_cond = parse_optional_condition(block.condition.as_deref(), block_idx)?;
        let mut filter_exprs: Vec<(Option<SearchCondition>, String)> = Vec::new();

        for (filter_idx, filter) in block.filters.iter().enumerate() {
            let filter_cond = parse_optional_condition(filter.condition.as_deref(), filter_idx)?;
            let expr = build_filter_expr(
                filter,
                &mut params,
                &mut joins,
                &mut datum_alias_counter,
                block_idx,
                filter_idx,
            )?;
            filter_exprs.push((filter_cond, expr));
        }

        if filter_exprs.is_empty() {
            continue;
        }

        let mut combined_filters = String::new();
        for (i, (cond, expr)) in filter_exprs.into_iter().enumerate() {
            if i > 0 {
                let op = match cond.unwrap_or(SearchCondition::And) {
                    SearchCondition::And => " AND ",
                    SearchCondition::Or => " OR ",
                };
                combined_filters.push_str(op);
            }
            combined_filters.push('(');
            combined_filters.push_str(&expr);
            combined_filters.push(')');
        }

        // Blocks are combined from left to right, like in PHP: (A or B) and C
        combined_blocks = Some(match combined_blocks {
            None => format!("({combined_filters})"),
            Some(previous) => {
                let op = match block_cond.unwrap_or(SearchCondition::And) {
                    SearchCondition::And => "AND",
                    SearchCondition::Or => "OR",
                };
                format!("({previous} {op} ({combined_filters}))")
            }
        });
    }

    let mut sql = format!("SELECT {ITEM_SELECT_COLUMNS_ALIASED} FROM koi_item i");
    for join in joins {
        sql.push(' ');
        sql.push_str(&join);
    }
    sql.push_str(" WHERE i.owner_id = $1");

    if let Some(expr) = combined_blocks {
        sql.push_str(" AND ");
        sql.push_str(&expr);
    }

    sql.push_str(" GROUP BY i.id ORDER BY i.name COLLATE koi_natural ASC, i.id ASC");

    Ok(BuiltSearchQuery { sql, params })
}

/// Executes a compiled Advanced Item Search query against PostgreSQL.
pub async fn execute_advanced_search(
    pool: &PgPool,
    owner_id: &str,
    blocks: &[SearchBlockDto],
) -> Result<Vec<ItemRow>, ApiError> {
    let built = build_advanced_search_query(owner_id, blocks)?;
    let mut query = sqlx::query_as::<_, ItemRow>(&built.sql);
    for param in &built.params {
        query = query.bind(param);
    }
    query
        .fetch_all(pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))
}

fn push_param(params: &mut Vec<String>, value: String) -> usize {
    params.push(value);
    params.len()
}

fn validation_error(property_path: impl Into<String>, message: impl Into<String>) -> ApiError {
    let msg = message.into();
    ApiError::unprocessable(
        msg.clone(),
        vec![ConstraintViolation {
            property_path: property_path.into(),
            message: msg,
            code: None,
        }],
    )
}

fn parse_optional_condition(
    raw: Option<&str>,
    index: usize,
) -> Result<Option<SearchCondition>, ApiError> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(val) => SearchCondition::from_str(val).map(Some).map_err(|_| {
            validation_error(
                format!("condition[{index}]"),
                format!("Invalid logical condition '{val}'. Expected 'and' or 'or'."),
            )
        }),
    }
}

fn build_filter_expr(
    filter: &SearchFilterDto,
    params: &mut Vec<String>,
    joins: &mut Vec<String>,
    datum_alias_counter: &mut usize,
    block_idx: usize,
    filter_idx: usize,
) -> Result<String, ApiError> {
    let path_prefix = format!("blocks[{block_idx}].filters[{filter_idx}]");

    let filter_type = SearchFilterType::from_str(&filter.filter_type).map_err(|_| {
        validation_error(
            format!("{path_prefix}.type"),
            format!("Invalid filter type '{}'", filter.filter_type),
        )
    })?;

    let operator = SearchOperator::from_str(&filter.operator).map_err(|_| {
        validation_error(
            format!("{path_prefix}.operator"),
            format!("Invalid operator '{}'", filter.operator),
        )
    })?;

    let allowed_ops = SearchOperator::for_filter(filter_type, filter.datum_type.as_deref());
    if !allowed_ops.contains(&operator) {
        return Err(validation_error(
            format!("{path_prefix}.operator"),
            format!(
                "Operator '{}' is not valid for filter type '{}'",
                operator.as_str(),
                filter_type.as_str()
            ),
        ));
    }

    match filter_type {
        SearchFilterType::Name => build_name_filter(operator, filter.value.as_deref(), params),
        SearchFilterType::Collection => {
            build_collection_filter(operator, filter.value.as_deref(), params)
        }
        SearchFilterType::Tag => build_tag_filter(operator, filter.value.as_deref(), params),
        SearchFilterType::Datum => build_datum_filter(
            operator,
            filter,
            params,
            joins,
            datum_alias_counter,
            &path_prefix,
        ),
    }
}

fn build_name_filter(
    operator: SearchOperator,
    raw_value: Option<&str>,
    params: &mut Vec<String>,
) -> Result<String, ApiError> {
    let normalized = SearchNormalizer::normalize(raw_value.unwrap_or_default());
    match operator {
        SearchOperator::Equal => {
            let p = push_param(params, normalized);
            Ok(format!("i.normalized_name = ${p}"))
        }
        SearchOperator::NotEqual => {
            let p = push_param(params, normalized);
            Ok(format!("i.normalized_name != ${p}"))
        }
        SearchOperator::Contains => {
            let p = push_param(params, contains_pattern(&normalized));
            Ok(format!("i.normalized_name LIKE ${p}"))
        }
        SearchOperator::DoesNotContain => {
            let p = push_param(params, contains_pattern(&normalized));
            Ok(format!("i.normalized_name NOT LIKE ${p}"))
        }
        _ => Err(ApiError::bad_request(
            "Unsupported operator for name filter",
        )),
    }
}

fn build_collection_filter(
    operator: SearchOperator,
    raw_value: Option<&str>,
    params: &mut Vec<String>,
) -> Result<String, ApiError> {
    let raw = raw_value.unwrap_or_default().trim();
    let id = extract_id_from_iri(raw).to_string();
    let p = push_param(params, id);
    match operator {
        SearchOperator::Equal => Ok(format!("i.collection_id = ${p}")),
        SearchOperator::NotEqual => Ok(format!("i.collection_id != ${p}")),
        _ => Err(ApiError::bad_request(
            "Unsupported operator for collection filter",
        )),
    }
}

fn build_tag_filter(
    operator: SearchOperator,
    raw_value: Option<&str>,
    params: &mut Vec<String>,
) -> Result<String, ApiError> {
    let raw = raw_value.unwrap_or_default().trim();
    let id = extract_id_from_iri(raw).to_string();
    let p = push_param(params, id);
    match operator {
        SearchOperator::Equal => Ok(format!(
            "EXISTS (SELECT 1 FROM koi_item_tag it WHERE it.item_id = i.id AND it.tag_id = ${p})"
        )),
        SearchOperator::NotEqual => Ok(format!(
            "NOT EXISTS (SELECT 1 FROM koi_item_tag it WHERE it.item_id = i.id AND it.tag_id = ${p})"
        )),
        _ => Err(ApiError::bad_request("Unsupported operator for tag filter")),
    }
}

fn build_datum_filter(
    operator: SearchOperator,
    filter: &SearchFilterDto,
    params: &mut Vec<String>,
    joins: &mut Vec<String>,
    datum_alias_counter: &mut usize,
    path_prefix: &str,
) -> Result<String, ApiError> {
    let datum_label = filter
        .datum_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            validation_error(
                format!("{path_prefix}.datumLabel"),
                "Datum label is required for datum filters.",
            )
        })?;

    let datum_type = filter
        .datum_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            validation_error(
                format!("{path_prefix}.datumType"),
                "Datum type is required for datum filters.",
            )
        })?;

    let alias = format!("d_{}", *datum_alias_counter);
    *datum_alias_counter += 1;

    let p_label = push_param(params, datum_label.to_string());
    let p_type = push_param(params, datum_type.to_string());

    joins.push(format!(
        "LEFT JOIN koi_datum {alias} ON {alias}.item_id = i.id AND {alias}.label = ${p_label} AND {alias}.type = ${p_type}"
    ));

    let is_numeric = matches!(datum_type, "number" | "rating" | "price");
    // Money is compared exactly
    let number = if datum_type == "price" {
        "NUMERIC"
    } else {
        "DOUBLE PRECISION"
    };
    let is_date = datum_type == "date";
    let is_list = matches!(datum_type, "list" | "choice-list");

    let raw_value = filter.value.as_deref().unwrap_or_default();

    match operator {
        SearchOperator::Equal => {
            if is_numeric {
                validate_numeric(raw_value, path_prefix)?;
                let p = push_param(params, raw_value.trim().to_string());
                Ok(format!(
                    "{alias}.value ~ '{NUMBER_PATTERN}' AND CAST({alias}.value AS {number}) = CAST(${p} AS {number})"
                ))
            } else if is_date {
                validate_date(raw_value, path_prefix)?;
                let p = push_param(params, raw_value.trim().to_string());
                Ok(format!(
                    "{alias}.value ~ '^[0-9]{{4}}-[0-9]{{2}}-[0-9]{{2}}' AND CAST({alias}.value AS DATE) = CAST(${p} AS DATE)"
                ))
            } else {
                let p = push_param(params, SearchNormalizer::normalize(raw_value));
                Ok(format!("{alias}.normalized_value = ${p}"))
            }
        }
        SearchOperator::NotEqual => {
            if is_numeric {
                validate_numeric(raw_value, path_prefix)?;
                let p = push_param(params, raw_value.trim().to_string());
                Ok(format!(
                    "{alias}.value ~ '{NUMBER_PATTERN}' AND CAST({alias}.value AS {number}) != CAST(${p} AS {number})"
                ))
            } else if is_date {
                validate_date(raw_value, path_prefix)?;
                let p = push_param(params, raw_value.trim().to_string());
                Ok(format!(
                    "{alias}.value ~ '^[0-9]{{4}}-[0-9]{{2}}-[0-9]{{2}}' AND CAST({alias}.value AS DATE) != CAST(${p} AS DATE)"
                ))
            } else {
                let p = push_param(params, SearchNormalizer::normalize(raw_value));
                Ok(format!("{alias}.normalized_value != ${p}"))
            }
        }
        SearchOperator::Contains => {
            let needle = if is_list {
                contains_pattern(&SearchNormalizer::normalize_list_element(raw_value))
            } else {
                contains_pattern(&SearchNormalizer::normalize(raw_value))
            };
            let p = push_param(params, needle);
            Ok(format!("{alias}.normalized_value LIKE ${p}"))
        }
        SearchOperator::DoesNotContain => {
            let needle = if is_list {
                contains_pattern(&SearchNormalizer::normalize_list_element(raw_value))
            } else {
                contains_pattern(&SearchNormalizer::normalize(raw_value))
            };
            let p = push_param(params, needle);
            Ok(format!("{alias}.normalized_value NOT LIKE ${p}"))
        }
        SearchOperator::Superior
        | SearchOperator::SuperiorOrEqual
        | SearchOperator::Inferior
        | SearchOperator::InferiorOrEqual => {
            let cmp = match operator {
                SearchOperator::Superior => ">",
                SearchOperator::SuperiorOrEqual => ">=",
                SearchOperator::Inferior => "<",
                SearchOperator::InferiorOrEqual => "<=",
                _ => unreachable!(),
            };
            if is_numeric {
                validate_numeric(raw_value, path_prefix)?;
                let p = push_param(params, raw_value.trim().to_string());
                Ok(format!(
                    "{alias}.value ~ '{NUMBER_PATTERN}' AND CAST({alias}.value AS {number}) {cmp} CAST(${p} AS {number})"
                ))
            } else if is_date {
                validate_date(raw_value, path_prefix)?;
                let p = push_param(params, raw_value.trim().to_string());
                Ok(format!(
                    "{alias}.value ~ '^[0-9]{{4}}-[0-9]{{2}}-[0-9]{{2}}' AND CAST({alias}.value AS DATE) {cmp} CAST(${p} AS DATE)"
                ))
            } else {
                Err(validation_error(
                    format!("{path_prefix}.operator"),
                    format!("Comparison operator '{cmp}' requires a numeric or date datum type."),
                ))
            }
        }
        SearchOperator::Exists => Ok(format!("{alias}.id IS NOT NULL")),
        SearchOperator::DoesNotExist => Ok(format!("{alias}.id IS NULL")),
        SearchOperator::Empty => {
            let col = datum_value_column(datum_type);
            Ok(format!(
                "{alias}.id IS NOT NULL AND ({alias}.{col} IS NULL OR {alias}.{col} = '' OR {alias}.{col} = '[]')"
            ))
        }
        SearchOperator::NotEmpty => {
            let col = datum_value_column(datum_type);
            Ok(format!(
                "{alias}.{col} IS NOT NULL AND {alias}.{col} != '' AND {alias}.{col} != '[]'"
            ))
        }
    }
}

fn datum_value_column(datum_type: &str) -> &'static str {
    match datum_type {
        "image" | "sign" => "image",
        "video" => "video",
        "file" => "file",
        _ => "value",
    }
}

fn validate_numeric(raw: &str, path_prefix: &str) -> Result<(), ApiError> {
    let trimmed = raw.trim();
    // PostgreSQL cannot convert every infinite or too large number
    if !trimmed.parse::<f64>().is_ok_and(f64::is_finite) {
        return Err(validation_error(
            format!("{path_prefix}.value"),
            format!("Value '{trimmed}' must be a valid number."),
        ));
    }
    Ok(())
}

fn validate_date(raw: &str, path_prefix: &str) -> Result<(), ApiError> {
    let trimmed = raw.trim();
    if NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").is_err() {
        return Err(validation_error(
            format!("{path_prefix}.value"),
            format!("Value '{trimmed}' must be a valid date (YYYY-MM-DD)."),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(
        condition: Option<&str>,
        filter_type: &str,
        operator: &str,
        value: Option<&str>,
    ) -> SearchFilterDto {
        SearchFilterDto {
            id: None,
            condition: condition.map(ToString::to_string),
            filter_type: filter_type.to_string(),
            datum_label: None,
            datum_type: None,
            operator: operator.to_string(),
            value: value.map(ToString::to_string),
        }
    }

    fn datum_filter(
        condition: Option<&str>,
        label: &str,
        dtype: &str,
        operator: &str,
        value: Option<&str>,
    ) -> SearchFilterDto {
        SearchFilterDto {
            id: None,
            condition: condition.map(ToString::to_string),
            filter_type: "datum".to_string(),
            datum_label: Some(label.to_string()),
            datum_type: Some(dtype.to_string()),
            operator: operator.to_string(),
            value: value.map(ToString::to_string),
        }
    }

    #[test]
    fn empty_blocks_still_enforces_owner_isolation() {
        let built = build_advanced_search_query("owner-1", &[]).unwrap();
        assert!(built.sql.contains("WHERE i.owner_id = $1"));
        assert_eq!(built.params, vec!["owner-1"]);
    }

    #[test]
    fn name_and_collection_and_tag_filters_are_parameterized() {
        let blocks = vec![SearchBlockDto {
            id: None,
            condition: None,
            filters: vec![
                filter(None, "name", "contains", Some("Café")),
                filter(
                    Some("and"),
                    "collection",
                    "equal",
                    Some("/api/collections/col-123"),
                ),
                filter(Some("and"), "tag", "not-equal", Some("tag-456")),
            ],
        }];

        let built = build_advanced_search_query("owner-1", &blocks).unwrap();
        assert!(built.sql.contains("WHERE i.owner_id = $1 AND (("));
        assert!(built.sql.contains("i.normalized_name LIKE $2"));
        assert!(built.sql.contains("i.collection_id = $3"));
        assert!(built.sql.contains(
            "NOT EXISTS (SELECT 1 FROM koi_item_tag it WHERE it.item_id = i.id AND it.tag_id = $4)"
        ));
        assert_eq!(
            built.params,
            vec!["owner-1", "%cafe%", "col-123", "tag-456"]
        );
    }

    #[test]
    fn or_blocks_are_parenthesized_inside_owner_filter() {
        let blocks = vec![
            SearchBlockDto {
                id: None,
                condition: None,
                filters: vec![filter(None, "name", "equal", Some("Alpha"))],
            },
            SearchBlockDto {
                id: None,
                condition: Some("or".to_string()),
                filters: vec![filter(None, "name", "equal", Some("Beta"))],
            },
        ];

        let built = build_advanced_search_query("owner-1", &blocks).unwrap();
        assert!(built.sql.contains(
            "WHERE i.owner_id = $1 AND (((i.normalized_name = $2)) OR ((i.normalized_name = $3)))"
        ));
        assert_eq!(built.params, vec!["owner-1", "alpha", "beta"]);
    }

    fn block(condition: Option<&str>, filters: Vec<SearchFilterDto>) -> SearchBlockDto {
        SearchBlockDto {
            id: None,
            condition: condition.map(ToString::to_string),
            filters,
        }
    }

    fn named(condition: Option<&str>, name: &str) -> SearchFilterDto {
        filter(condition, "name", "equal", Some(name))
    }

    /// The conditions after the owner check, with `$n` instead of each name filter.
    fn conditions(built: &BuiltSearchQuery) -> String {
        let (_, rest) = built.sql.split_once("WHERE i.owner_id = $1 AND ").unwrap();
        let (conditions, _) = rest.split_once(" GROUP BY").unwrap();
        conditions.replace("i.normalized_name = ", "")
    }

    #[test]
    fn blocks_are_combined_from_left_to_right() {
        let blocks = [
            block(None, vec![named(None, "a")]),
            block(Some("or"), vec![named(None, "b"), named(Some("or"), "c")]),
            block(Some("and"), vec![named(None, "d")]),
            block(Some("or"), vec![named(None, "e")]),
        ];
        let built = build_advanced_search_query("owner-1", &blocks).unwrap();
        assert_eq!(
            conditions(&built),
            "((((($2)) OR (($3) OR ($4))) AND (($5))) OR (($6)))"
        );
        assert_eq!(built.params, ["owner-1", "a", "b", "c", "d", "e"]);
    }

    #[test]
    fn a_block_without_filters_is_skipped() {
        let blocks = [
            block(None, vec![]),
            block(Some("or"), vec![named(None, "a")]),
            block(Some("and"), vec![]),
            block(Some("or"), vec![named(None, "b")]),
        ];
        let built = build_advanced_search_query("owner-1", &blocks).unwrap();
        assert_eq!(conditions(&built), "((($2)) OR (($3)))");
        assert_eq!(built.params, ["owner-1", "a", "b"]);
    }

    #[test]
    fn filters_inside_a_block_are_not_grouped() {
        let filters = vec![
            named(None, "a"),
            named(Some("or"), "b"),
            named(Some("and"), "c"),
        ];
        let built = build_advanced_search_query("owner-1", &[block(None, filters)]).unwrap();
        assert_eq!(conditions(&built), "(($2) OR ($3) AND ($4))");
        assert_eq!(built.params, ["owner-1", "a", "b", "c"]);
    }

    #[test]
    fn datum_numeric_date_list_exists_and_empty_operators() {
        let blocks = vec![SearchBlockDto {
            id: None,
            condition: None,
            filters: vec![
                datum_filter(None, "Rating", "rating", ">=", Some("8")),
                datum_filter(Some("and"), "Release", "date", "<", Some("2025-01-01")),
                datum_filter(
                    Some("and"),
                    "Genres",
                    "choice-list",
                    "contains",
                    Some("Sci-Fi"),
                ),
                datum_filter(Some("and"), "Cover", "image", "not-empty", None),
                datum_filter(Some("and"), "Notes", "text", "does-not-exist", None),
            ],
        }];

        let built = build_advanced_search_query("owner-1", &blocks).unwrap();
        assert!(built.sql.contains("LEFT JOIN koi_datum d_0"));
        assert!(built
            .sql
            .contains("CAST(d_0.value AS DOUBLE PRECISION) >= CAST($4 AS DOUBLE PRECISION)"));
        assert!(built
            .sql
            .contains("CAST(d_1.value AS DATE) < CAST($7 AS DATE)"));
        assert!(built.sql.contains("d_2.normalized_value LIKE $10"));
        assert!(built
            .sql
            .contains("d_3.image IS NOT NULL AND d_3.image != '' AND d_3.image != '[]'"));
        assert!(built.sql.contains("d_4.id IS NULL"));
        assert_eq!(built.params[9], "%\"sci-fi\"%");
    }

    #[test]
    fn wildcards_of_like_are_ordinary_characters() {
        let blocks = [SearchBlockDto {
            id: None,
            condition: None,
            filters: vec![
                filter(None, "name", "contains", Some("100%")),
                filter(None, "name", "does-not-contain", Some("a_b")),
                datum_filter(None, "Notes", "text", "contains", Some(r"a\b")),
                // Stored as JSON, so the pattern escapes the backslash of the JSON text
                datum_filter(None, "Names", "list", "contains", Some(r"a\b")),
            ],
        }];
        let built = build_advanced_search_query("owner-1", &blocks).unwrap();
        assert_eq!(built.params[1], r"%100\%%");
        assert_eq!(built.params[2], r"%a\_b%");
        assert_eq!(built.params[5], r"%a\\b%");
        assert_eq!(built.params[8], r#"%"a\\\\b"%"#);
    }

    #[test]
    fn rejects_invalid_numeric_or_date_values() {
        let bad_num = vec![SearchBlockDto {
            id: None,
            condition: None,
            filters: vec![datum_filter(
                None,
                "Rating",
                "rating",
                "superior",
                Some("8; DROP TABLE koi_item; --"),
            )],
        }];
        assert!(build_advanced_search_query("owner-1", &bad_num).is_err());

        for value in ["", "12,50", "1 000", "abc", "NaN", "inf", "1e999"] {
            let price = datum_filter(None, "Price", "price", "equal", Some(value));
            let block = SearchBlockDto {
                id: None,
                condition: None,
                filters: vec![price],
            };
            assert!(
                build_advanced_search_query("owner-1", &[block]).is_err(),
                "{value}"
            );
        }

        let bad_date = vec![SearchBlockDto {
            id: None,
            condition: None,
            filters: vec![datum_filter(
                None,
                "Release",
                "date",
                "inferior",
                Some("not-a-date"),
            )],
        }];
        assert!(build_advanced_search_query("owner-1", &bad_date).is_err());
    }

    #[test]
    fn sql_injection_payload_is_strictly_bound_as_parameter() {
        let payload = "'; DROP TABLE koi_item; --";
        let blocks = vec![SearchBlockDto {
            id: None,
            condition: None,
            filters: vec![
                filter(None, "name", "contains", Some(payload)),
                datum_filter(Some("and"), payload, "text", "equal", Some(payload)),
            ],
        }];

        let built = build_advanced_search_query("owner-1", &blocks).unwrap();
        assert!(!built.sql.contains("DROP TABLE"));
        assert!(built.params.iter().any(|p| p.contains("drop table")));
    }

    #[test]
    fn uses_group_by_instead_of_select_distinct_with_lower_order_by() {
        let blocks = vec![SearchBlockDto {
            id: None,
            condition: None,
            filters: vec![filter(None, "name", "contains", Some("dune"))],
        }];

        let built = build_advanced_search_query("owner-1", &blocks).unwrap();
        assert!(
            !built.sql.contains("SELECT DISTINCT"),
            "PostgreSQL rejects SELECT DISTINCT with ORDER BY i.name COLLATE koi_natural"
        );
        assert!(built
            .sql
            .contains("GROUP BY i.id ORDER BY i.name COLLATE koi_natural ASC, i.id ASC"));
    }
}
