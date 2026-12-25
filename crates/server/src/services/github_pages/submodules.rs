//! Makes room for the site where the repository has git submodules.
//!
//! `git add` leaves out all files below the path of a submodule without a word, so the site would
//! be incomplete. The submodules themselves are never fetched.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use super::git_runner::{GitFailure, GitRunner};
use super::site_sync::{list_files, LIST_FILE};

const MODULES_FILE: &str = ".gitmodules";

/// Removes the submodules at the paths of the site from the index and from `.gitmodules`. All others
/// stay. Fails if the target folder itself is or lies in a submodule, like for files and links
/// there: replacing that submodule would remove more than the paths of the site.
///
/// Must run on a fresh clone, before the site is copied into it.
pub async fn make_room_for_site(
    runner: &GitRunner,
    repo_dir: &Path,
    target_subdir: &str,
    site_dir: &Path,
) -> Result<(), GitFailure> {
    let submodules =
        find_submodules(repo_dir).map_err(|e| format!("Failed to look for submodules: {e}"))?;
    if let Some(submodule) = submodules
        .iter()
        .find(|submodule| is_at_or_below(target_subdir, submodule))
    {
        return Err(format!(
            "Target subdirectory '{target_subdir}' cannot be used: '{submodule}' is a git submodule in the repository. Remove the submodule or choose another target subdirectory."
        )
        .into());
    }

    let mut site = list_files(site_dir)?;
    site.insert(LIST_FILE.to_string());
    let replaced: BTreeSet<&str> = submodules
        .iter()
        .map(String::as_str)
        .filter(|submodule| {
            let path = if target_subdir.is_empty() {
                Some(*submodule)
            } else {
                submodule
                    .strip_prefix(target_subdir)
                    .and_then(|rest| rest.strip_prefix('/'))
            };
            path.is_some_and(|path| {
                site.iter()
                    .any(|file| is_at_or_below(file, path) || is_at_or_below(path, file))
            })
        })
        .collect();
    for submodule in &replaced {
        runner
            .git(
                repo_dir,
                &["update-index", "--force-remove", "--", submodule],
            )
            .await?;
    }
    if !replaced.is_empty() {
        remove_from_modules_file(runner, repo_dir, &replaced).await;
    }
    Ok(())
}

/// The paths of all submodules, separated by `/`.
///
/// A clone has an empty directory for each submodule, and no other empty directories, as git does
/// not store those. The list of all files from git could be too long for [`GitRunner::git`]. Names
/// that are not UTF-8 are left out: the export does not create any.
fn find_submodules(repo_dir: &Path) -> std::io::Result<Vec<String>> {
    fn walk(dir: &Path, path: &str, found: &mut Vec<String>) -> std::io::Result<()> {
        let mut is_empty = true;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            is_empty = false;
            // Does not follow links
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if path.is_empty() {
                if !name.eq_ignore_ascii_case(".git") {
                    walk(&entry.path(), &name, found)?;
                }
            } else {
                walk(&entry.path(), &format!("{path}/{name}"), found)?;
            }
        }
        if is_empty && !path.is_empty() {
            found.push(path.to_string());
        }
        Ok(())
    }

    let mut found = Vec::new();
    walk(repo_dir, "", &mut found)?;
    Ok(found)
}

fn is_at_or_below(path: &str, dir: &str) -> bool {
    path.strip_prefix(dir)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Removes the sections of `submodules`. The site is complete without this, so a file that git
/// cannot read stays as it is.
async fn remove_from_modules_file(
    runner: &GitRunner,
    repo_dir: &Path,
    submodules: &BTreeSet<&str>,
) {
    let path = repo_dir.join(MODULES_FILE);
    // Git does not check out a link with this name. Changing one could write anywhere on the server.
    if !fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file()) {
        return;
    }
    let get_paths = [
        "config",
        "--file",
        MODULES_FILE,
        "--null",
        "--get-regexp",
        r"^submodule\..*\.path$",
    ];
    // Also fails if there are no paths
    let Ok(paths) = runner.git(repo_dir, &get_paths).await else {
        return;
    };
    let sections: BTreeSet<&str> = paths
        .split('\0')
        .filter_map(|entry| entry.split_once('\n'))
        .filter(|(_, path)| submodules.contains(path.trim_end_matches('/')))
        .filter_map(|(key, _)| key.strip_suffix(".path"))
        .collect();
    for section in sections {
        let remove = [
            "config",
            "--file",
            MODULES_FILE,
            "--remove-section",
            section,
        ];
        if let Err(error) = runner.git(repo_dir, &remove).await {
            tracing::warn!(%error, "Could not remove a submodule from .gitmodules in a repository");
        }
    }
    if fs::read(&path).is_ok_and(|content| content.trim_ascii().is_empty()) {
        let _ = fs::remove_file(&path);
    }
}
