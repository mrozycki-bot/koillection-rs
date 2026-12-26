//! The fields of the git export page.

use std::collections::BTreeSet;

use koillection_shared::{
    GitHubPagesConfigDto, GitHubPagesVisibilityCheckRequest, UpdateGitHubPagesConfigRequest,
};

/// A token or key. The server never sends a saved one, so the form only knows what to do with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Secret {
    #[default]
    Keep,
    /// Changes nothing while it is empty.
    Replace(String),
    Remove,
}

impl Secret {
    fn request(&self) -> Option<String> {
        match self {
            Self::Replace(text) if !text.trim().is_empty() => Some(text.clone()),
            Self::Keep | Self::Replace(_) => None,
            Self::Remove => Some(String::new()),
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Self::Replace(text) => text,
            Self::Keep | Self::Remove => "",
        }
    }
}

/// The ids stay selected also if the user cannot see the entries, for example because a feature is
/// switched off.
#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub collections: BTreeSet<String>,
    pub wishlists: BTreeSet<String>,
    pub albums: BTreeSet<String>,
    pub public_only: bool,
}

impl Selection {
    pub fn check_request(&self) -> GitHubPagesVisibilityCheckRequest {
        GitHubPagesVisibilityCheckRequest {
            selected_collection_ids: self.collections.iter().cloned().collect(),
            selected_wishlist_ids: self.wishlists.iter().cloned().collect(),
            selected_album_ids: self.albums.iter().cloned().collect(),
            respect_public_visibility_only: self.public_only,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportForm {
    pub automatic: bool,
    pub repo_url: String,
    pub branch: String,
    pub folder: String,
    pub auth_method: String,
    pub token: Secret,
    pub ssh_key: Secret,
    pub title: String,
    pub domain: String,
    pub selection: Selection,
    pub image_mode: String,
    pub interactive: bool,
    /// Text, so that a field can be empty while the user types.
    pub delay: String,
    pub max_file_size: String,
}

impl From<&GitHubPagesConfigDto> for ExportForm {
    fn from(config: &GitHubPagesConfigDto) -> Self {
        let ids = |ids: &[String]| ids.iter().cloned().collect();
        Self {
            automatic: config.enabled,
            repo_url: config.repo_url.clone(),
            branch: config.branch.clone(),
            folder: config.target_subdir.clone(),
            auth_method: config.auth_method.clone(),
            token: Secret::Keep,
            ssh_key: Secret::Keep,
            title: config.site_title.clone(),
            domain: config.custom_domain.clone().unwrap_or_default(),
            selection: Selection {
                collections: ids(&config.selected_collection_ids),
                wishlists: ids(&config.selected_wishlist_ids),
                albums: ids(&config.selected_album_ids),
                public_only: config.respect_public_visibility_only,
            },
            image_mode: config.image_mode.clone(),
            interactive: config.interactive_js,
            delay: config.debounce_seconds.to_string(),
            max_file_size: config.max_file_size_mib.to_string(),
        }
    }
}

impl ExportForm {
    /// Whether the server would export or connect with other settings than those in the form.
    pub fn has_changes(&self, saved: &GitHubPagesConfigDto) -> bool {
        let same_secrets = Self {
            token: self.token.request().map_or(Secret::Keep, Secret::Replace),
            ssh_key: self.ssh_key.request().map_or(Secret::Keep, Secret::Replace),
            ..self.clone()
        };
        same_secrets != Self::from(saved)
    }

    pub fn request(&self) -> Result<UpdateGitHubPagesConfigRequest, String> {
        let number = |text: &str, name: &str| {
            text.trim()
                .parse::<i32>()
                .map_err(|_| format!("The {name} must be a whole number."))
        };
        let ids = self.selection.check_request();
        Ok(UpdateGitHubPagesConfigRequest {
            enabled: self.automatic,
            repo_url: self.repo_url.clone(),
            branch: self.branch.clone(),
            target_subdir: self.folder.clone(),
            auth_method: self.auth_method.clone(),
            pat_token: self.token.request(),
            ssh_private_key: self.ssh_key.request(),
            site_title: self.title.clone(),
            custom_domain: Some(self.domain.clone()).filter(|domain| !domain.trim().is_empty()),
            selected_collection_ids: ids.selected_collection_ids,
            selected_wishlist_ids: ids.selected_wishlist_ids,
            selected_album_ids: ids.selected_album_ids,
            respect_public_visibility_only: self.selection.public_only,
            image_mode: self.image_mode.clone(),
            interactive_js: self.interactive,
            debounce_seconds: number(&self.delay, "waiting time")?,
            max_file_size_mib: Some(number(&self.max_file_size, "largest file size")?),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> GitHubPagesConfigDto {
        serde_json::from_value(serde_json::json!({
            "enabled": true,
            "repoUrl": "https://git.example.test/a/b.git",
            "branch": "gh-pages",
            "targetSubdir": "",
            "authMethod": "pat",
            "hasPatToken": true,
            "hasSshPrivateKey": false,
            "siteTitle": "",
            "selectedCollectionIds": ["2", "1"],
            "selectedWishlistIds": ["3"],
            "selectedAlbumIds": [],
            "respectPublicVisibilityOnly": true,
            "imageMode": "full",
            "interactiveJs": true,
            "debounceSeconds": 30,
            "maxFileSizeMib": 100,
            "gitAvailable": true,
        }))
        .unwrap()
    }

    #[test]
    fn an_unchanged_form_keeps_everything() {
        let form = ExportForm::from(&config());
        assert!(!form.has_changes(&config()));
        let request = form.request().unwrap();
        assert_eq!(request.selected_collection_ids, ["1", "2"]);
        assert_eq!(request.selected_wishlist_ids, ["3"]);
        assert_eq!((request.pat_token, request.ssh_private_key), (None, None));
        assert_eq!(request.custom_domain, None);
        assert_eq!(request.debounce_seconds, 30);
        assert_eq!(request.max_file_size_mib, Some(100));
    }

    #[test]
    fn a_secret_is_only_sent_to_replace_or_remove_it() {
        assert_eq!(Secret::Keep.request(), None);
        assert_eq!(Secret::Replace(" ".to_string()).request(), None);
        assert_eq!(Secret::Remove.request().unwrap(), "");
        assert_eq!(Secret::Replace("abc".to_string()).request().unwrap(), "abc");
    }

    #[test]
    fn only_real_changes_have_to_be_saved() {
        let mut form = ExportForm::from(&config());
        form.token = Secret::Replace(String::new());
        assert!(!form.has_changes(&config()));
        form.token = Secret::Remove;
        assert!(form.has_changes(&config()));
        form.token = Secret::Keep;
        form.selection.public_only = false;
        assert!(form.has_changes(&config()));
    }

    #[test]
    fn numbers_have_to_be_whole() {
        let mut form = ExportForm::from(&config());
        form.max_file_size = "1.5".to_string();
        assert_eq!(
            form.request().unwrap_err(),
            "The largest file size must be a whole number."
        );
    }
}
