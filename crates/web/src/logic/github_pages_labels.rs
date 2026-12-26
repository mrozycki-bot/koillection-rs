//! What the git export page says about the state of the export.

use koillection_shared::{
    GitHubPagesConfigDto, GitHubPagesExportStatsDto, VisibilityWarningItemDto,
    GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION, GITHUB_PAGES_STATUS_NEEDS_HOST_KEY,
};

pub fn is_running(config: &GitHubPagesConfigDto) -> bool {
    config.last_export_status.as_deref() == Some("running")
}

/// Whether the last export stopped because it contains entries that nobody has confirmed. If only
/// public entries are published from now on, there is nothing left to ask.
pub fn waits_for_confirmation(config: &GitHubPagesConfigDto) -> bool {
    config.last_export_status.as_deref() == Some(GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION)
        && !config.respect_public_visibility_only
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportState {
    Never,
    Running,
    /// The last export succeeded, and changes are exported by themselves.
    UpToDate,
    /// The last export succeeded. Later changes are not in it.
    Exported,
    NeedsConfirmation,
    NeedsHostKey,
    Failed,
}

impl ExportState {
    /// `exporting`: the user has just started an export, which the server may not know yet.
    pub fn of(config: &GitHubPagesConfigDto, exporting: bool) -> Self {
        if exporting {
            return Self::Running;
        }
        match config.last_export_status.as_deref() {
            None => Self::Never,
            Some("running") => Self::Running,
            Some("success") if config.enabled => Self::UpToDate,
            Some("success") => Self::Exported,
            Some(GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION) => Self::NeedsConfirmation,
            Some(GITHUB_PAGES_STATUS_NEEDS_HOST_KEY) => Self::NeedsHostKey,
            Some(_) => Self::Failed,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Never => "Not exported yet",
            Self::Running => "Exporting",
            Self::UpToDate => "Up to date",
            Self::Exported => "Exported",
            Self::NeedsConfirmation => "Waiting for your answer",
            Self::NeedsHostKey => "Waiting for you to confirm the server's key",
            Self::Failed => "The last export failed",
        }
    }

    pub fn published(self) -> bool {
        matches!(self, Self::UpToDate | Self::Exported)
    }
}

pub fn short_commit(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

/// An error of the server with the names that this page uses.
pub fn error_text(error: &str) -> String {
    error.replace("Respect public visibility only", "Only what is public")
}

pub fn files_text(stats: &GitHubPagesExportStatsDto) -> String {
    let written = match stats.files_written {
        1 => "1 file written.".to_string(),
        count => format!("{count} files written."),
    };
    match stats.skipped_non_public {
        0 => written,
        1 => format!("{written} 1 entry was left out because it is not public."),
        count => format!("{written} {count} entries were left out because they are not public."),
    }
}

/// What a selection with entries that are not public means.
pub fn selection_warning(ticked: usize, inside: usize, public_only: bool) -> String {
    if public_only {
        return match ticked {
            1 => "1 ticked entry is not public, so it is not published:".to_string(),
            count => format!("{count} ticked entries are not public, so they are not published:"),
        };
    }
    let entries = |count| match count {
        1 => "1 entry".to_string(),
        count => format!("{count} entries"),
    };
    let found = match (ticked, inside) {
        (0, inside) => format!("{} inside what you ticked", entries(inside)),
        (ticked, 0) => format!("{} that you ticked", entries(ticked)),
        (ticked, inside) => format!(
            "{} that you ticked and {inside} more inside",
            entries(ticked)
        ),
    };
    format!("Not public: {found}. On the website everybody can see them, unless you turn on \"Only what is public\":")
}

/// The address of the website, if it can be worked out: the user's own domain, or GitHub Pages.
/// `None` before the first export.
pub fn site_address(config: &GitHubPagesConfigDto) -> Option<String> {
    config.last_export_commit.as_ref()?;
    // GitHub publishes the top folder or `docs`, which is then the top of the website
    let folder = match config.target_subdir.trim_matches('/') {
        "" | "docs" => String::new(),
        folder => format!("{folder}/"),
    };
    let domain = config.custom_domain.as_deref().unwrap_or_default().trim();
    if !domain.is_empty() {
        return Some(format!("https://{domain}/{folder}"));
    }
    let url = config.repo_url.trim();
    let path = ["https://", "ssh://git@", "git@"]
        .into_iter()
        .find_map(|start| url.strip_prefix(start))?
        .strip_prefix("github.com")?
        .strip_prefix(['/', ':'])?;
    let path = path.trim_end_matches('/');
    let (owner, name) = path.strip_suffix(".git").unwrap_or(path).split_once('/')?;
    if owner.is_empty() || name.is_empty() || name.contains('/') {
        return None;
    }
    let host = format!("{}.github.io", owner.to_lowercase());
    Some(if name.eq_ignore_ascii_case(&host) {
        format!("https://{host}/{folder}")
    } else {
        format!("https://{host}/{name}/{folder}")
    })
}

pub fn warning_label(w: &VisibilityWarningItemDto) -> String {
    let kind = match w.kind.as_str() {
        "datum" => "field",
        other => other,
    };
    format!("{}: {} {kind}", w.name, w.visibility)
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

    fn config() -> GitHubPagesConfigDto {
        serde_json::from_value(serde_json::json!({
            "enabled": false,
            "repoUrl": "",
            "branch": "gh-pages",
            "targetSubdir": "",
            "authMethod": "ssh",
            "hasPatToken": false,
            "hasSshPrivateKey": false,
            "siteTitle": "",
            "selectedCollectionIds": [],
            "selectedWishlistIds": [],
            "selectedAlbumIds": [],
            "respectPublicVisibilityOnly": false,
            "imageMode": "full",
            "interactiveJs": true,
            "debounceSeconds": 30,
            "maxFileSizeMib": 100,
            "lastExportCommit": "4c1f9ae0123456789",
            "gitAvailable": true,
        }))
        .unwrap()
    }

    #[test]
    fn the_warning_counts_what_is_not_public() {
        let warning = |ticked, inside| selection_warning(ticked, inside, false);
        assert!(warning(1, 2).starts_with("Not public: 1 entry that you ticked and 2 more inside."));
        assert!(warning(0, 1).starts_with("Not public: 1 entry inside what you ticked."));
        assert!(warning(3, 0).starts_with("Not public: 3 entries that you ticked."));
    }

    #[test]
    fn only_an_automatic_export_is_up_to_date() {
        let mut config = config();
        let state = |config: &GitHubPagesConfigDto| ExportState::of(config, false);
        assert_eq!(state(&config), ExportState::Never);
        config.last_export_status = Some("success".to_string());
        assert_eq!(state(&config), ExportState::Exported);
        config.enabled = true;
        assert_eq!(state(&config), ExportState::UpToDate);
        assert_eq!(ExportState::of(&config, true), ExportState::Running);
        config.last_export_status = Some("error".to_string());
        assert_eq!(state(&config), ExportState::Failed);
        config.last_export_status = Some(GITHUB_PAGES_STATUS_NEEDS_HOST_KEY.to_string());
        assert_eq!(state(&config), ExportState::NeedsHostKey);
    }

    #[test]
    fn nothing_is_asked_if_only_public_entries_are_published() {
        let mut config = config();
        config.last_export_status = Some(GITHUB_PAGES_STATUS_NEEDS_CONFIRMATION.to_string());
        assert!(waits_for_confirmation(&config));
        config.respect_public_visibility_only = true;
        assert!(!waits_for_confirmation(&config));
    }

    #[test]
    fn the_address_is_known_for_an_own_domain_and_for_github() {
        let address = |repo: &str, folder: &str, domain: Option<&str>| {
            site_address(&GitHubPagesConfigDto {
                repo_url: repo.to_string(),
                target_subdir: folder.to_string(),
                custom_domain: domain.map(str::to_string),
                ..config()
            })
        };
        for repo in [
            "https://github.com/Ann/Shelf.git",
            "https://github.com/Ann/Shelf/",
            "git@github.com:Ann/Shelf.git",
            "ssh://git@github.com/Ann/Shelf",
        ] {
            let expected = Some("https://ann.github.io/Shelf/".to_string());
            assert_eq!(address(repo, "", None), expected, "{repo}");
            assert_eq!(address(repo, "docs", None), expected, "{repo}");
        }
        assert_eq!(
            address("https://github.com/ann/ann.github.io.git", "old/2025", None).unwrap(),
            "https://ann.github.io/old/2025/"
        );
        assert_eq!(
            address("git@git.lan:a/b.git", "", Some("shelf.example.com")).unwrap(),
            "https://shelf.example.com/"
        );
        for repo in [
            "git@git.lan:a/b.git",
            "https://github.com.example.com/a/b.git",
            "https://github.com/a",
            "",
        ] {
            assert_eq!(address(repo, "", None), None, "{repo}");
        }
    }

    #[test]
    fn there_is_no_address_before_the_first_export() {
        let config = GitHubPagesConfigDto {
            custom_domain: Some("shelf.example.com".to_string()),
            last_export_commit: None,
            ..config()
        };
        assert_eq!(site_address(&config), None);
    }

    #[test]
    fn counts_use_the_right_number() {
        let stats = |files_written, skipped_non_public| {
            files_text(&GitHubPagesExportStatsDto {
                files_written,
                skipped_non_public,
                ..Default::default()
            })
        };
        assert_eq!(stats(1, 0), "1 file written.");
        assert_eq!(
            stats(9, 2),
            "9 files written. 2 entries were left out because they are not public."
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
    fn warning_label_calls_a_datum_a_field() {
        assert_eq!(
            warning_label(&warning("datum")),
            "Purchase price: private field"
        );
        assert_eq!(
            warning_label(&warning("item")),
            "Purchase price: private item"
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
