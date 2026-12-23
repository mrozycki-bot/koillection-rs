//! Labels of the GitHub Pages export page.

use koillection_shared::{
    VisibilityWarningItemDto, GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION,
    GITHUB_PAGES_STATUS_NEEDS_HOST_KEY,
};

pub fn status_label(status: Option<&str>) -> &str {
    match status {
        None => "Never run",
        Some(GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION) => "Needs your confirmation",
        Some(GITHUB_PAGES_STATUS_NEEDS_HOST_KEY) => "Waiting for you to confirm the server's key",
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

/// The file on an SSH server that holds the key, for `ssh-keygen -lf`.
pub fn host_key_file(algorithm: &str) -> String {
    let kind = match algorithm {
        "ssh-rsa" => "rsa",
        other if other.starts_with("ecdsa-") => "ecdsa",
        _ => "ed25519",
    };
    format!("/etc/ssh/ssh_host_{kind}_key.pub")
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
        assert_eq!(
            status_label(Some(GITHUB_PAGES_STATUS_NEEDS_HOST_KEY)),
            "Waiting for you to confirm the server's key"
        );
    }

    #[test]
    fn host_key_file_follows_the_algorithm() {
        for (algorithm, file) in [
            ("ssh-ed25519", "/etc/ssh/ssh_host_ed25519_key.pub"),
            ("ssh-rsa", "/etc/ssh/ssh_host_rsa_key.pub"),
            ("ecdsa-sha2-nistp256", "/etc/ssh/ssh_host_ecdsa_key.pub"),
        ] {
            assert_eq!(host_key_file(algorithm), file);
        }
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
