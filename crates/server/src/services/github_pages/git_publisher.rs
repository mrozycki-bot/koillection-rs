use std::fs;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use tokio::process::Command;

#[derive(Debug, Clone)]
pub enum GitAuth {
    Pat(String),
    SshPrivateKey(String),
}

#[derive(Debug, Clone)]
pub struct GitPublishOptions {
    pub repo_url: String,
    pub branch: String,
    pub target_subdir: String,
    pub auth: GitAuth,
    pub commit_message: String,
}

#[derive(Debug, Clone)]
pub struct GitPublishResult {
    pub commit_sha: String,
    pub pushed_changes: bool,
}

/// Returns true if the `git` CLI binary is available on PATH.
pub fn is_git_available() -> bool {
    std::process::Command::new("git")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Validates a repository URL before passing it to `git`.
pub fn validate_repo_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("Repository URL is required".to_string());
    }
    if trimmed.starts_with('-') {
        return Err("Repository URL must not start with '-'".to_string());
    }
    if trimmed.contains('\n') || trimmed.contains('\r') || trimmed.contains('\0') {
        return Err("Repository URL contains invalid characters".to_string());
    }
    let valid_scheme = trimmed.starts_with("https://")
        || trimmed.starts_with("http://")
        || trimmed.starts_with("ssh://")
        || trimmed.starts_with("git@");
    if !valid_scheme {
        return Err(
            "Repository URL must start with https://, ssh://, or git@ (e.g. https://github.com/user/repo.git or git@github.com:user/repo.git)"
                .to_string(),
        );
    }
    Ok(trimmed.to_string())
}

/// Validates a git branch name.
pub fn validate_branch_name(branch: &str) -> Result<String, String> {
    let trimmed = branch.trim();
    if trimmed.is_empty() {
        return Err("Branch name is required".to_string());
    }
    if trimmed.starts_with('-')
        || trimmed.contains("..")
        || trimmed.contains(' ')
        || trimmed.contains('\n')
        || trimmed.contains('\r')
        || trimmed.starts_with('/')
        || trimmed.ends_with('/')
        || trimmed.ends_with(".lock")
    {
        return Err("Invalid git branch name".to_string());
    }
    Ok(trimmed.to_string())
}

/// Validates and normalizes an optional target subdirectory inside the repository.
pub fn normalize_target_subdir(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    for segment in trimmed.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." || segment == ".git" {
            return Err(format!("Invalid target subdirectory segment: '{segment}'"));
        }
        if segment.contains('\\') || segment.contains('\0') {
            return Err("Target subdirectory contains invalid characters".to_string());
        }
    }
    Ok(trimmed.to_string())
}

/// Generates a fresh Ed25519 SSH keypair using `ssh-keygen` and returns `(private_key_pem, public_key_line)`.
pub async fn generate_ssh_deploy_keypair() -> Result<(String, String), String> {
    let temp_dir = create_temp_dir("koillection-ssh-keygen")?;
    let key_path = temp_dir.join("id_ed25519");
    let pub_path = temp_dir.join("id_ed25519.pub");

    let output = Command::new("ssh-keygen")
        .arg("-t")
        .arg("ed25519")
        .arg("-N")
        .arg("")
        .arg("-C")
        .arg("koillection-github-pages")
        .arg("-f")
        .arg(&key_path)
        .output()
        .await
        .map_err(|e| {
            let _ = fs::remove_dir_all(&temp_dir);
            format!("Failed to run ssh-keygen (is openssh-client installed?): {e}")
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(format!("ssh-keygen failed: {stderr}"));
    }

    let private_key = fs::read_to_string(&key_path)
        .map_err(|e| format!("Failed to read generated private key: {e}"))?;
    let public_key = fs::read_to_string(&pub_path)
        .map_err(|e| format!("Failed to read generated public key: {e}"))?
        .trim()
        .to_string();

    let _ = fs::remove_dir_all(&temp_dir);
    Ok((private_key, public_key))
}

/// Tests connectivity AND write/push authorization against the remote repository without mutating it.
///
/// Uses `git ls-remote` to verify repository reachability, followed by a `git push --dry-run`
/// against `git-receive-pack` so read-only / mis-scoped credentials on public repositories
/// are rejected instead of falsely passing.
pub async fn test_git_connection(repo_url: &str, auth: &GitAuth) -> Result<String, String> {
    test_git_connection_internal(repo_url, auth, true).await
}

async fn test_git_connection_internal(
    repo_url: &str,
    auth: &GitAuth,
    strict_url: bool,
) -> Result<String, String> {
    let repo_url = if strict_url {
        validate_repo_url(repo_url)?
    } else {
        repo_url.trim().to_string()
    };
    let work_dir = create_temp_dir("koillection-git-test")?;
    let probe_dir = work_dir.join("probe");

    let result = async {
        let auth_ctx = prepare_auth_env(&work_dir, auth)?;

        let ls_out = run_git(
            &work_dir,
            &auth_ctx,
            &["ls-remote", "--heads", "--", &repo_url],
        )
        .await?;
        let branch_count = ls_out.lines().filter(|l| !l.trim().is_empty()).count();

        // Probe git-receive-pack write authorization with a zero-mutation --dry-run push
        fs::create_dir_all(&probe_dir)
            .map_err(|e| format!("Failed to create probe directory: {e}"))?;
        run_git(&probe_dir, &auth_ctx, &["init"]).await?;
        run_git(
            &probe_dir,
            &auth_ctx,
            &["config", "user.name", "Koillection Connection Test"],
        )
        .await?;
        run_git(
            &probe_dir,
            &auth_ctx,
            &["config", "user.email", "koillection-test@localhost"],
        )
        .await?;
        run_git(
            &probe_dir,
            &auth_ctx,
            &["commit", "--allow-empty", "-m", "koillection write test"],
        )
        .await?;

        let probe_ref = format!(
            "HEAD:refs/heads/__koillection_write_test_{}",
            uuid::Uuid::now_v7()
        );
        if let Err(err) = run_git(
            &probe_dir,
            &auth_ctx,
            &["push", "--dry-run", "--", &repo_url, &probe_ref],
        )
        .await
        {
            let hint = match auth {
                GitAuth::Pat(_) => {
                    "Verify your PAT has 'Contents: Read and write' on this repository \
                     (fine-grained token) or 'public_repo'/'repo' (classic token)."
                }
                GitAuth::SshPrivateKey(_) => {
                    "Verify your SSH deploy key is added to this repository with \
                     'Allow write access' enabled."
                }
            };
            return Err(format!(
                "Repository is reachable, but write/push permission check failed. {hint} ({err})"
            ));
        }

        Ok(format!(
            "Successfully connected with write/push access ({branch_count} remote branch{} found).",
            if branch_count == 1 { "" } else { "es" }
        ))
    }
    .await;

    let _ = fs::remove_dir_all(&work_dir);
    result
}

/// Publishes the contents of `site_dir` to `options.repo_url` on `options.branch`.
pub async fn publish_site_to_git(
    site_dir: &Path,
    options: &GitPublishOptions,
) -> Result<GitPublishResult, String> {
    publish_site_to_git_internal(site_dir, options, true).await
}

async fn publish_site_to_git_internal(
    site_dir: &Path,
    options: &GitPublishOptions,
    strict_url: bool,
) -> Result<GitPublishResult, String> {
    let repo_url = if strict_url {
        validate_repo_url(&options.repo_url)?
    } else {
        options.repo_url.trim().to_string()
    };
    let branch = validate_branch_name(&options.branch)?;
    let target_subdir = normalize_target_subdir(&options.target_subdir)?;

    let work_dir = create_temp_dir("koillection-gh-pages")?;
    let repo_dir = work_dir.join("repo");
    let result = async {
        let auth_ctx = prepare_auth_env(&work_dir, &options.auth)?;

        // Check if target branch already exists on remote
        let ls_out = run_git(
            &work_dir,
            &auth_ctx,
            &[
                "ls-remote",
                "--heads",
                "--",
                &repo_url,
                &format!("refs/heads/{branch}"),
            ],
        )
        .await?;

        let branch_exists = !ls_out.trim().is_empty();

        if branch_exists {
            run_git(
                &work_dir,
                &auth_ctx,
                &[
                    "clone",
                    "--depth",
                    "1",
                    "--branch",
                    &branch,
                    "--single-branch",
                    "--",
                    &repo_url,
                    &repo_dir.to_string_lossy(),
                ],
            )
            .await?;
        } else {
            fs::create_dir_all(&repo_dir)
                .map_err(|e| format!("Failed to create repo working directory: {e}"))?;
            run_git(&repo_dir, &auth_ctx, &["init"]).await?;
            run_git(&repo_dir, &auth_ctx, &["checkout", "--orphan", &branch]).await?;
            run_git(
                &repo_dir,
                &auth_ctx,
                &["remote", "add", "origin", &repo_url],
            )
            .await?;
        }

        // Configure commit author inside the temporary repo
        run_git(
            &repo_dir,
            &auth_ctx,
            &["config", "user.name", "Koillection Export"],
        )
        .await?;
        run_git(
            &repo_dir,
            &auth_ctx,
            &["config", "user.email", "koillection-export@localhost"],
        )
        .await?;

        // Sync generated site files into destination directory
        let dest_dir = if target_subdir.is_empty() {
            repo_dir.clone()
        } else {
            repo_dir.join(&target_subdir)
        };
        sync_directory(site_dir, &dest_dir, target_subdir.is_empty())?;

        // Stage everything (including deletions)
        run_git(&repo_dir, &auth_ctx, &["add", "-A"]).await?;

        let status = run_git(&repo_dir, &auth_ctx, &["status", "--porcelain"]).await?;
        if status.trim().is_empty() {
            let head = run_git(&repo_dir, &auth_ctx, &["rev-parse", "HEAD"])
                .await
                .unwrap_or_default()
                .trim()
                .to_string();
            return Ok(GitPublishResult {
                commit_sha: head,
                pushed_changes: false,
            });
        }

        run_git(
            &repo_dir,
            &auth_ctx,
            &["commit", "-m", &options.commit_message],
        )
        .await?;

        run_git(
            &repo_dir,
            &auth_ctx,
            &["push", "origin", &format!("HEAD:refs/heads/{branch}")],
        )
        .await?;

        let commit_sha = run_git(&repo_dir, &auth_ctx, &["rev-parse", "HEAD"])
            .await?
            .trim()
            .to_string();

        Ok(GitPublishResult {
            commit_sha,
            pushed_changes: true,
        })
    }
    .await;

    let _ = fs::remove_dir_all(&work_dir);
    result
}

struct AuthEnv {
    envs: Vec<(String, String)>,
    redact_token: Option<String>,
}

fn prepare_auth_env(work_dir: &Path, auth: &GitAuth) -> Result<AuthEnv, String> {
    let mut envs = vec![("GIT_TERMINAL_PROMPT".to_string(), "0".to_string())];

    match auth {
        GitAuth::Pat(token) => {
            let trimmed = token.trim();
            if trimmed.is_empty() {
                return Err("GitHub Personal Access Token (PAT) is not configured".to_string());
            }
            // Pass PAT via GIT_CONFIG_* environment variables so it never appears on the
            // process command line or inside .git/config.
            let basic = BASE64.encode(format!("x-access-token:{trimmed}"));
            envs.push(("GIT_CONFIG_COUNT".to_string(), "1".to_string()));
            envs.push((
                "GIT_CONFIG_KEY_0".to_string(),
                "http.extraHeader".to_string(),
            ));
            envs.push((
                "GIT_CONFIG_VALUE_0".to_string(),
                format!("AUTHORIZATION: basic {basic}"),
            ));
            Ok(AuthEnv {
                envs,
                redact_token: Some(trimmed.to_string()),
            })
        }
        GitAuth::SshPrivateKey(private_key) => {
            let trimmed = private_key.trim();
            if trimmed.is_empty() {
                return Err("SSH private key is not configured".to_string());
            }
            let key_path = work_dir.join("deploy_key");
            let known_hosts = work_dir.join("known_hosts");
            // Ensure trailing newline (OpenSSH requires it)
            let content = format!("{trimmed}\n");
            fs::write(&key_path, content)
                .map_err(|e| format!("Failed to write temporary SSH key: {e}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600))
                    .map_err(|e| format!("Failed to chmod temporary SSH key: {e}"))?;
            }
            let ssh_cmd = format!(
                "ssh -i '{}' -o IdentitiesOnly=yes -o StrictHostKeyChecking=accept-new -o UserKnownHostsFile='{}' -o BatchMode=yes",
                key_path.to_string_lossy().replace('\'', "'\\''"),
                known_hosts.to_string_lossy().replace('\'', "'\\''"),
            );
            envs.push(("GIT_SSH_COMMAND".to_string(), ssh_cmd));
            Ok(AuthEnv {
                envs,
                redact_token: None,
            })
        }
    }
}

async fn run_git(cwd: &Path, auth: &AuthEnv, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(cwd);
    cmd.args(args);
    for (k, v) in &auth.envs {
        cmd.env(k, v);
    }

    let output = cmd
        .output()
        .await
        .map_err(|e| format!("Failed to execute git (is git installed?): {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    if !output.status.success() {
        let mut msg = if stderr.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            stderr.trim().to_string()
        };
        if let Some(ref token) = auth.redact_token {
            if !token.is_empty() {
                msg = msg.replace(token, "***");
            }
        }
        return Err(format!(
            "git {} failed: {msg}",
            args.first().copied().unwrap_or("")
        ));
    }

    Ok(stdout)
}

fn create_temp_dir(prefix: &str) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::now_v7()));
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create temp directory: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }
    Ok(dir)
}

/// Replaces the contents of `dest` with `src`, preserving `.git` when `preserve_git_dir` is true.
fn sync_directory(src: &Path, dest: &Path, preserve_git_dir: bool) -> Result<(), String> {
    if dest.exists() {
        let entries =
            fs::read_dir(dest).map_err(|e| format!("Failed to read destination directory: {e}"))?;
        for entry in entries.flatten() {
            let name = entry.file_name();
            if preserve_git_dir && name == ".git" {
                continue;
            }
            let path = entry.path();
            if path.is_dir() {
                fs::remove_dir_all(&path)
                    .map_err(|e| format!("Failed to clean old directory: {e}"))?;
            } else {
                fs::remove_file(&path).map_err(|e| format!("Failed to clean old file: {e}"))?;
            }
        }
    } else {
        fs::create_dir_all(dest)
            .map_err(|e| format!("Failed to create destination directory: {e}"))?;
    }

    copy_dir_recursive(src, dest)
}

fn copy_dir_recursive(src: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| format!("Failed to create directory: {e}"))?;
    let entries = fs::read_dir(src).map_err(|e| format!("Failed to read source directory: {e}"))?;
    for entry in entries.flatten() {
        let from = entry.path();
        let to = dest.join(entry.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            fs::copy(&from, &to).map_err(|e| format!("Failed to copy file: {e}"))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_repo_urls_and_branches() {
        assert!(validate_repo_url("https://github.com/user/repo.git").is_ok());
        assert!(validate_repo_url("git@github.com:user/repo.git").is_ok());
        assert!(validate_repo_url("-u/evil").is_err());
        assert!(validate_repo_url("/local/path").is_err());

        assert!(validate_branch_name("gh-pages").is_ok());
        assert!(validate_branch_name("main").is_ok());
        assert!(validate_branch_name("--bad").is_err());
        assert!(validate_branch_name("a..b").is_err());

        assert_eq!(normalize_target_subdir("/docs/").unwrap(), "docs");
        assert_eq!(normalize_target_subdir("").unwrap(), "");
        assert!(normalize_target_subdir("../escape").is_err());
        assert!(normalize_target_subdir(".git").is_err());
    }

    #[tokio::test]
    async fn publishes_and_updates_local_bare_git_repo() {
        if !is_git_available() {
            return;
        }
        let tmp = tempfile::tempdir().expect("tempdir");
        let bare_repo = tmp.path().join("remote.git");
        let status = std::process::Command::new("git")
            .args(["init", "--bare", &bare_repo.to_string_lossy()])
            .status()
            .expect("git init --bare");
        assert!(status.success());

        let site_dir = tmp.path().join("site");
        fs::create_dir_all(&site_dir).unwrap();
        fs::write(site_dir.join("index.html"), "<h1>Hello v1</h1>").unwrap();
        fs::write(site_dir.join(".nojekyll"), "").unwrap();

        let opts = GitPublishOptions {
            repo_url: bare_repo.to_string_lossy().to_string(),
            branch: "gh-pages".to_string(),
            target_subdir: String::new(),
            auth: GitAuth::Pat("dummy-token".to_string()),
            commit_message: "Export v1".to_string(),
        };

        let first = publish_site_to_git_internal(&site_dir, &opts, false)
            .await
            .expect("first publish");
        assert!(first.pushed_changes);
        assert!(!first.commit_sha.is_empty());

        // Second publish with identical content should be a no-op
        let second = publish_site_to_git_internal(&site_dir, &opts, false)
            .await
            .expect("second publish");
        assert!(!second.pushed_changes);
        assert_eq!(second.commit_sha, first.commit_sha);

        // Third publish with updated content should create a new commit
        fs::write(site_dir.join("index.html"), "<h1>Hello v2</h1>").unwrap();
        let third = publish_site_to_git_internal(&site_dir, &opts, false)
            .await
            .expect("third publish");
        assert!(third.pushed_changes);
        assert_ne!(third.commit_sha, first.commit_sha);
    }

    #[tokio::test]
    async fn test_connection_verifies_write_access_without_mutating_remote() {
        if !is_git_available() {
            return;
        }
        let tmp = tempfile::tempdir().expect("tempdir");
        let bare_repo = tmp.path().join("remote.git");
        let status = std::process::Command::new("git")
            .args(["init", "--bare", &bare_repo.to_string_lossy()])
            .status()
            .expect("git init --bare");
        assert!(status.success());

        let repo_url = bare_repo.to_string_lossy().to_string();
        let auth = GitAuth::Pat("dummy-token".to_string());

        let msg = test_git_connection_internal(&repo_url, &auth, false)
            .await
            .expect("dry-run write test should succeed on writable bare repo");
        assert!(msg.contains("write/push access"));

        // Confirm dry-run did not create any branches on the remote
        let refs = std::process::Command::new("git")
            .args(["--git-dir", &repo_url, "for-each-ref"])
            .output()
            .expect("git for-each-ref");
        assert!(String::from_utf8_lossy(&refs.stdout).trim().is_empty());
    }
}
