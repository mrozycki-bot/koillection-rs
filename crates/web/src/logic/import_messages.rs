//! Texts for the errors and warnings of an import.

use koillection_shared::ImportJobErrorDto;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportMessage {
    pub warning: bool,
    pub text: String,
}

/// One text for each different message, with all CSV lines it is about. A file with hundreds of
/// broken images would otherwise fill the page.
pub fn import_messages(errors: &[ImportJobErrorDto]) -> Vec<ImportMessage> {
    let mut groups: Vec<ImportJobErrorDto> = Vec::new();
    for error in errors {
        match groups
            .iter_mut()
            .find(|group| group.warning == error.warning && group.message == error.message)
        {
            Some(group) => group.lines.extend(&error.lines),
            None => groups.push(error.clone()),
        }
    }
    groups
        .into_iter()
        .map(|group| ImportMessage {
            warning: group.warning,
            text: match line_ranges(group.lines) {
                Some(lines) => format!("{lines}: {}", group.message),
                None => group.message,
            },
        })
        .collect()
}

/// `Line 3` or `Lines 2-21, 40`, or `None` without lines.
fn line_ranges(mut lines: Vec<usize>) -> Option<String> {
    lines.sort_unstable();
    lines.dedup();
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for &line in &lines {
        match ranges.last_mut() {
            Some((_, end)) if *end + 1 == line => *end = line,
            _ => ranges.push((line, line)),
        }
    }
    let ranges: Vec<String> = ranges
        .into_iter()
        .map(|(start, end)| {
            if start == end {
                start.to_string()
            } else {
                format!("{start}-{end}")
            }
        })
        .collect();
    match lines.len() {
        0 => None,
        1 => Some(format!("Line {}", ranges[0])),
        _ => Some(format!("Lines {}", ranges.join(", "))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(lines: &[usize], message: &str, warning: bool) -> ImportJobErrorDto {
        ImportJobErrorDto {
            lines: lines.to_vec(),
            message: message.to_string(),
            warning,
        }
    }

    fn message(text: &str, warning: bool) -> ImportMessage {
        ImportMessage {
            warning,
            text: text.to_string(),
        }
    }

    #[test]
    fn equal_messages_share_one_text() {
        let messages = import_messages(&[
            error(&[9], "No image", true),
            error(&[3], "Too large", true),
            error(&[4], "No image", true),
            error(&[5], "No image", true),
            error(&[22, 23, 24], "No image", false),
        ]);
        assert_eq!(
            messages,
            [
                message("Lines 4-5, 9: No image", true),
                message("Line 3: Too large", true),
                message("Lines 22-24: No image", false),
            ]
        );
    }

    #[test]
    fn messages_without_lines_stand_alone() {
        assert_eq!(
            import_messages(&[error(&[], "Restarted", false)]),
            [message("Restarted", false)]
        );
        assert!(import_messages(&[]).is_empty());
    }
}
