//! Texts for what is wrong with a CSV file before it is imported.

use std::collections::BTreeSet;

use koillection_shared::ImportValidationErrorDto;

/// Where the problem is and what is wrong, e.g. `Row 7, Year: “196O” is not a number.`
pub fn problem_text(problem: &ImportValidationErrorDto) -> String {
    let ImportValidationErrorDto {
        line,
        column,
        value,
        message,
    } = problem;
    let code = message.strip_prefix("error.import.").unwrap_or(message);
    let what = match code {
        "missing_name_mapping" => return "No column is the name of the items.".to_string(),
        "empty_name" => return format!("Row {line}, {column}: the cell is empty."),
        "invalid_quantity" => "is not a whole number from 1.",
        "invalid_visibility" => "is not public, internal or private.",
        "image_not_found" => "is not in the ZIP file.",
        "invalid_image_type" => "is not an image that can be imported.",
        "image_too_large" => "is too large.",
        "archive_too_large" => {
            "was left out, because the images of the ZIP file are too large together."
        }
        "invalid_number" => "is not a number.",
        "invalid_rating" => "is not a whole number from 1 to 10.",
        "invalid_checkbox" => "is not 1 or 0.",
        "invalid_country" => "is not a country code of two letters, like PL.",
        "invalid_date" => "is not a date like 2026-12-31.",
        "invalid_price" => "is not a price like 8.50 EUR.",
        _ => return format!("Row {line}, {column}: “{value}” cannot be imported ({message})."),
    };
    format!("Row {line}, {column}: “{value}” {what}")
}

/// Title above the problems.
pub fn problems_title(problems: &[ImportValidationErrorDto]) -> String {
    let rows: BTreeSet<usize> = problems.iter().map(|problem| problem.line).collect();
    match rows.len() {
        1 => "1 row needs a look".to_string(),
        rows => format!("{rows} rows need a look"),
    }
}

/// Why the file could not be read.
pub fn upload_error_text(filename: &str, error: &str) -> String {
    if error.contains("UTF-8") {
        format!(
            "{filename} could not be read. It is not saved as UTF-8. Save it again as \
             “CSV UTF-8” and choose it once more."
        )
    } else {
        format!("{filename} could not be read: {error}")
    }
}

/// How the earlier imports ended.
pub fn imports_summary(all: usize, stopped: usize) -> String {
    match (all, stopped) {
        (0, _) => "Files you import are listed here with their result.".to_string(),
        (1, 0) => "1 file imported.".to_string(),
        (_, 0) => format!("{all} files imported."),
        (1, _) => "1 file, which was stopped by an error.".to_string(),
        (_, 1) => format!("{all} files, 1 was stopped by an error."),
        _ => format!("{all} files, {stopped} were stopped by errors."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(line: usize, column: &str, value: &str, code: &str) -> ImportValidationErrorDto {
        ImportValidationErrorDto {
            line,
            column: column.to_string(),
            value: value.to_string(),
            message: format!("error.import.{code}"),
        }
    }

    #[test]
    fn problems_name_the_row_the_column_and_the_value() {
        assert_eq!(
            problem_text(&problem(7, "Year", "196O", "invalid_number")),
            "Row 7, Year: “196O” is not a number."
        );
        assert_eq!(
            problem_text(&problem(11, "title", "", "empty_name")),
            "Row 11, title: the cell is empty."
        );
        assert_eq!(
            problem_text(&problem(1, "name", "", "missing_name_mapping")),
            "No column is the name of the items."
        );
        assert_eq!(
            problem_text(&problem(2, "Color", "x", "invalid_color")),
            "Row 2, Color: “x” cannot be imported (error.import.invalid_color)."
        );
    }

    #[test]
    fn a_row_with_two_problems_counts_once() {
        let year = problem(7, "Year", "x", "invalid_number");
        let name = problem(7, "Name", "", "empty_name");
        let other = problem(9, "Name", "", "empty_name");
        assert_eq!(
            problems_title(&[year.clone(), name.clone()]),
            "1 row needs a look"
        );
        assert_eq!(problems_title(&[year, name, other]), "2 rows need a look");
    }

    #[test]
    fn the_wrong_encoding_is_explained() {
        let text = upload_error_text("a.csv", "Invalid CSV row: invalid UTF-8 in field 1");
        assert!(text.contains("Save it again as “CSV UTF-8”"));
        assert_eq!(
            upload_error_text("a.csv", "CSV file has no header row."),
            "a.csv could not be read: CSV file has no header row."
        );
    }

    #[test]
    fn the_summary_counts_files_that_were_stopped() {
        assert_eq!(imports_summary(1, 0), "1 file imported.");
        assert_eq!(imports_summary(6, 1), "6 files, 1 was stopped by an error.");
        assert_eq!(imports_summary(6, 2), "6 files, 2 were stopped by errors.");
    }
}
