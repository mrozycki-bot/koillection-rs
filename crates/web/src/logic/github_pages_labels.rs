//! Labels of the GitHub Pages export page.

use koillection_shared::{VisibilityWarningItemDto, GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION};

pub fn status_label(status: Option<&str>) -> &str {
    match status {
        None => "Never run",
        Some(GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION) => "Needs your confirmation",
        Some(other) => other,
    }
}

pub fn warning_label(w: &VisibilityWarningItemDto) -> String {
    let kind = match w.kind.as_str() {
        "datum" => "custom field",
        other => other,
    };
    format!("[{kind}] {} ({})", w.name, w.visibility)
}

/// Whether an export to this address sends the access token without encryption.
pub fn sends_token_unencrypted(repo_url: &str, auth_method: &str) -> bool {
    auth_method == "pat" && repo_url.trim_start().starts_with("http://")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warning(kind: &str) -> VisibilityWarningItemDto {
        VisibilityWarningItemDto {
            kind: kind.to_string(),
            id: "1".to_string(),
            name: "Purchase price".to_string(),
            visibility: "private".to_string(),
            is_root_selection: false,
        }
    }

    #[test]
    fn status_label_explains_special_states_and_keeps_others() {
        assert_eq!(status_label(None), "Never run");
        assert_eq!(
            status_label(Some(GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION)),
            "Needs your confirmation"
        );
        assert_eq!(status_label(Some("success")), "success");
    }

    #[test]
    fn warning_label_calls_a_datum_a_custom_field() {
        assert_eq!(
            warning_label(&warning("datum")),
            "[custom field] Purchase price (private)"
        );
        assert_eq!(
            warning_label(&warning("item")),
            "[item] Purchase price (private)"
        );
    }

    #[test]
    fn only_tokens_over_http_are_unencrypted() {
        assert!(sends_token_unencrypted(" http://nas.lan/a.git", "pat"));
        assert!(!sends_token_unencrypted("http://nas.lan/a.git", "ssh"));
        assert!(!sends_token_unencrypted("https://nas.lan/a.git", "pat"));
        assert!(!sends_token_unencrypted("", "pat"));
    }
}
