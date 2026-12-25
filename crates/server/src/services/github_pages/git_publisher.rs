use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub use super::git_runner::is_git_available;
pub use super::git_runner::GitFailure;
use super::git_runner::{fetch_host_key, run_ssh_keygen, GitError, GitRunner, RunOptions, WorkDir};
use super::git_server_rules::GitServerRules;
use super::git_target::{CheckedTarget, GitTarget, Protocol};
use super::host_key::{is_github, HostKey};
use super::site_sync::{previously_exported, sync_site};
use super::submodules::make_room_for_site;

const AUTHOR_EMAIL: &str = "koillection-export@localhost";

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
    /// The commit of the last successful export, if any
    pub last_export_commit: Option<String>,
}

#[derive(Debug, Clone)]
pub struct GitPublishResult {
    /// The head of the branch, which holds the site. Without changes it can be a commit by someone
    /// else.
    pub commit_sha: String,
    pub pushed_changes: bool,
}

/// Checks the form of a repository URL and returns it without surrounding spaces. Whether its
/// server may be used is checked before each run, as the rules and the DNS records can change.
pub fn validate_repo_url(url: &str) -> Result<String, String> {
    GitTarget::parse(url).map(|_| url.trim().to_string())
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
        // `.git` is matched case-insensitively: on a case-insensitive filesystem `.GIT` is the
        // repository's own metadata directory.
        if segment.is_empty()
            || segment == "."
            || segment == ".."
            || segment.eq_ignore_ascii_case(".git")
        {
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
    let options = RunOptions::default();
    let work_dir = WorkDir::create(&options.temp_root)?;
    run_ssh_keygen(
        &work_dir,
        &[
            "-t",
            "ed25519",
            "-N",
            "",
            "-C",
            "koillection-github-pages",
            "-f",
            "id_ed25519",
        ],
        &options,
    )
    .await?;

    let private_key = fs::read_to_string(work_dir.path().join("id_ed25519"))
        .map_err(|e| format!("Failed to read generated private key: {e}"))?;
    let public_key = fs::read_to_string(work_dir.path().join("id_ed25519.pub"))
        .map_err(|e| format!("Failed to read generated public key: {e}"))?
        .trim()
        .to_string();
    Ok((private_key, public_key))
}

/// The repository of a run. Nothing connects to a server without a [`CheckedTarget`].
enum Remote {
    /// With the key that the user confirmed, if any
    Server(CheckedTarget, Option<HostKey>),
    /// A repository on disk
    #[cfg(test)]
    Directory(PathBuf),
}

impl Remote {
    /// Checks the repository URL. A login only works with its own kind of URL: git would otherwise
    /// try the keys of the server's own account.
    async fn check(
        url: &str,
        auth: &GitAuth,
        rules: &GitServerRules,
        confirmed: Option<&HostKey>,
    ) -> Result<Self, String> {
        let target = GitTarget::parse(url)?;
        match (auth, target.protocol()) {
            (GitAuth::Pat(_), Protocol::Ssh) => Err(
                "An access token only works with a repository URL that starts with https://. Change the URL or use an SSH key."
                    .to_string(),
            ),
            (GitAuth::SshPrivateKey(_), Protocol::Http | Protocol::Https) => Err(
                "An SSH key only works with a repository URL that starts with ssh:// or git@. Change the URL or use an access token."
                    .to_string(),
            ),
            _ => Ok(Self::Server(target.check(rules).await?, confirmed.cloned())),
        }
    }

    fn url(&self) -> String {
        match self {
            Self::Server(checked, _) => checked.target().to_string(),
            #[cfg(test)]
            Self::Directory(path) => path.to_string_lossy().to_string(),
        }
    }

    async fn runner(
        &self,
        work_dir: WorkDir,
        auth: &GitAuth,
        options: RunOptions,
    ) -> Result<GitRunner, GitFailure> {
        match self {
            Self::Server(checked, confirmed) => {
                GitRunner::connect(work_dir, auth, checked, confirmed.as_ref(), options).await
            }
            #[cfg(test)]
            Self::Directory(_) => GitRunner::new(
                work_dir,
                auth,
                "file",
                &super::git_runner::Pin::None,
                options,
            )
            .map_err(GitFailure::from),
        }
    }
}

/// Tests connectivity AND write/push authorization against the remote repository without mutating it.
///
/// Uses `git ls-remote` to verify repository reachability, followed by a `git push --dry-run`
/// against `git-receive-pack` so read-only / mis-scoped credentials on public repositories
/// are rejected instead of falsely passing.
pub async fn test_git_connection(
    repo_url: &str,
    auth: &GitAuth,
    rules: &GitServerRules,
    confirmed: Option<&HostKey>,
) -> Result<String, GitFailure> {
    let remote = Remote::check(repo_url, auth, rules, confirmed).await?;
    test_remote(&remote, auth, RunOptions::default()).await
}

/// Asks the server of an export over SSH for its key, so that the user can confirm it.
pub async fn fetch_unconfirmed_host_key(
    repo_url: &str,
    rules: &GitServerRules,
) -> Result<HostKey, GitFailure> {
    let checked = GitTarget::parse(repo_url)?.check(rules).await?;
    fetch_host_key(&checked, &RunOptions::default()).await
}

/// The name, as in `known_hosts`, of the server whose key the user has to confirm. `None` for
/// GitHub and for repository URLs that do not use SSH.
pub fn server_to_confirm(repo_url: &str) -> Option<String> {
    GitTarget::parse(repo_url)
        .ok()
        .filter(|target| target.protocol() == Protocol::Ssh && !is_github(target))
        .map(|target| target.known_hosts_name())
}

async fn test_remote(
    remote: &Remote,
    auth: &GitAuth,
    options: RunOptions,
) -> Result<String, GitFailure> {
    let repo_url = remote.url();
    let work_dir = WorkDir::create(&options.temp_root)?;
    let probe_dir = work_dir.path().join("probe");
    let runner = remote.runner(work_dir.clone(), auth, options).await?;

    let ls_out = runner
        .git(work_dir.path(), &["ls-remote", "--heads", "--", &repo_url])
        .await?;
    let branch_count = ls_out.lines().filter(|l| !l.trim().is_empty()).count();

    // Probe git-receive-pack write authorization with a zero-mutation --dry-run push
    fs::create_dir_all(&probe_dir).map_err(|e| format!("Failed to create probe directory: {e}"))?;
    runner.git(&probe_dir, &["init"]).await?;
    runner
        .git(
            &probe_dir,
            &["config", "user.name", "Koillection Connection Test"],
        )
        .await?;
    runner
        .git(
            &probe_dir,
            &["config", "user.email", "koillection-test@localhost"],
        )
        .await?;
    runner
        .git(
            &probe_dir,
            &["commit", "--allow-empty", "-m", "koillection write test"],
        )
        .await?;

    let probe_ref = format!(
        "HEAD:refs/heads/__koillection_write_test_{}",
        uuid::Uuid::now_v7()
    );
    if let Err(err) = runner
        .git(
            &probe_dir,
            &["push", "--dry-run", "--", &repo_url, &probe_ref],
        )
        .await
    {
        if err == GitError::HostKeyChanged || err == GitError::NotGitHub {
            return Err(err.into());
        }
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
        )
        .into());
    }

    Ok(format!(
        "Successfully connected with write/push access ({branch_count} remote branch{} found).",
        if branch_count == 1 { "" } else { "es" }
    ))
}

/// Publishes the contents of `site_dir` to `options.repo_url` on `options.branch`.
pub async fn publish_site_to_git(
    site_dir: &Path,
    options: &GitPublishOptions,
    rules: &GitServerRules,
    confirmed: Option<&HostKey>,
) -> Result<GitPublishResult, GitFailure> {
    let remote = Remote::check(&options.repo_url, &options.auth, rules, confirmed).await?;
    publish_to_remote(site_dir, options, &remote, RunOptions::default()).await
}

async fn publish_to_remote(
    site_dir: &Path,
    options: &GitPublishOptions,
    remote: &Remote,
    run_options: RunOptions,
) -> Result<GitPublishResult, GitFailure> {
    let repo_url = remote.url();
    let branch = validate_branch_name(&options.branch)?;
    let target_subdir = normalize_target_subdir(&options.target_subdir)?;

    let work_dir = WorkDir::create(&run_options.temp_root)?;
    let repo_dir = work_dir.path().join("repo");
    let runner = remote
        .runner(work_dir.clone(), &options.auth, run_options)
        .await?;

    // Check if target branch already exists on remote
    let ls_out = runner
        .git(
            work_dir.path(),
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
        // Do not add `-c core.symlinks=false` here: git would then keep the symlink mode of
        // any repository link that the export replaces with a regular file, and commit the
        // page's HTML as a link target. `resolve_dest_dir` and `sync_site` handle links.
        runner
            .git_transfer(
                work_dir.path(),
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
        runner.git(&repo_dir, &["init"]).await?;
        runner
            .git(&repo_dir, &["checkout", "--orphan", &branch])
            .await?;
        runner
            .git(&repo_dir, &["remote", "add", "origin", &repo_url])
            .await?;
    }

    // Configure commit author inside the temporary repo
    runner
        .git(&repo_dir, &["config", "user.name", "Koillection Export"])
        .await?;
    runner
        .git(&repo_dir, &["config", "user.email", AUTHOR_EMAIL])
        .await?;

    if branch_exists {
        make_room_for_site(&runner, &repo_dir, &target_subdir, site_dir).await?;
    }

    // Sync generated site files into destination directory
    let dest_dir = resolve_dest_dir(&repo_dir, &target_subdir)?;
    let head_is_last_export = match &options.last_export_commit {
        Some(last) if branch_exists => {
            let head = runner
                .git(&repo_dir, &["log", "-1", "--format=%H %ae"])
                .await?;
            head.trim() == format!("{last} {AUTHOR_EMAIL}")
        }
        _ => false,
    };
    let previous = previously_exported(&repo_dir, &dest_dir, head_is_last_export)?;
    sync_site(site_dir, &dest_dir, &previous)?;

    // Stage everything, including deletions and pages that a `.gitignore` of the user matches
    runner
        .git_transfer(&repo_dir, &["add", "--all", "--force"])
        .await?;

    let status = runner
        .git_transfer(&repo_dir, &["status", "--porcelain"])
        .await?;
    if status.trim().is_empty() {
        let head = runner
            .git(&repo_dir, &["rev-parse", "HEAD"])
            .await?
            .trim()
            .to_string();
        return Ok(GitPublishResult {
            commit_sha: head,
            pushed_changes: false,
        });
    }

    runner
        .git_transfer(&repo_dir, &["commit", "-m", &options.commit_message])
        .await?;

    runner
        .git_transfer(
            &repo_dir,
            &["push", "origin", &format!("HEAD:refs/heads/{branch}")],
        )
        .await?;

    let commit_sha = runner
        .git(&repo_dir, &["rev-parse", "HEAD"])
        .await?
        .trim()
        .to_string();

    Ok(GitPublishResult {
        commit_sha,
        pushed_changes: true,
    })
}

/// Returns the export destination inside `repo_dir`, creating missing directories.
///
/// The repository content is untrusted: every existing component of `target_subdir` must be a real
/// directory. A symlink there (dangling or not) could point anywhere on the server, so it is
/// rejected rather than followed. Nothing is created or deleted when this fails.
fn resolve_dest_dir(repo_dir: &Path, target_subdir: &str) -> Result<PathBuf, String> {
    let mut dest = repo_dir.to_path_buf();
    let mut missing: Vec<PathBuf> = Vec::new();

    for segment in target_subdir.split('/').filter(|s| !s.is_empty()) {
        dest.push(segment);
        if !missing.is_empty() {
            missing.push(dest.clone());
            continue;
        }
        let shown = dest.strip_prefix(repo_dir).unwrap_or(&dest).display();
        match fs::symlink_metadata(&dest) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(format!(
                    "Target subdirectory '{target_subdir}' cannot be used: '{shown}' is a symbolic link in the repository. Replace it with a regular directory or choose another target subdirectory."
                ));
            }
            Ok(meta) if !meta.is_dir() => {
                return Err(format!(
                    "Target subdirectory '{target_subdir}' cannot be used: '{shown}' already exists in the repository and is not a directory. Remove it or choose another target subdirectory."
                ));
            }
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => missing.push(dest.clone()),
            Err(e) => {
                return Err(format!(
                    "Failed to inspect target subdirectory '{shown}': {e}"
                ));
            }
        }
    }

    for dir in &missing {
        fs::create_dir(dir).map_err(|e| format!("Failed to create destination directory: {e}"))?;
    }
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::super::git_runner::test_git;
    use super::*;
    use base64::engine::general_purpose::STANDARD as BASE64;
    use base64::Engine;
    use koillection_shared::{GitExportServersDto, LocalGitServers};

    /// Rules that allow the test servers of this module, as an admin would.
    fn loopback_rules() -> GitServerRules {
        GitServerRules::from_dto(&GitExportServersDto {
            local: LocalGitServers::Listed,
            local_list: vec!["127.0.0.1".to_string()],
            ..Default::default()
        })
        .unwrap()
    }

    async fn publish_to_directory(
        site_dir: &Path,
        options: &GitPublishOptions,
    ) -> Result<GitPublishResult, GitFailure> {
        let remote = Remote::Directory(PathBuf::from(&options.repo_url));
        publish_to_remote(site_dir, options, &remote, RunOptions::default()).await
    }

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

    #[test]
    fn rejects_git_dir_in_any_case_as_target_subdir() {
        for raw in [".git", ".GIT", ".Git", "docs/.gIt", ".GIT/hooks", "/.GIT/"] {
            assert!(normalize_target_subdir(raw).is_err(), "{raw}");
        }
        assert_eq!(normalize_target_subdir(".github").unwrap(), ".github");
    }

    #[cfg(unix)]
    mod symlinks {
        use super::test_git as git;
        use super::*;
        use std::os::unix::fs::symlink;

        /// A bare remote whose `gh-pages` branch is populated by `populate`, a one-page site, and
        /// a directory outside the repository holding a sentinel file.
        struct Fixture {
            tmp: tempfile::TempDir,
            opts: GitPublishOptions,
        }

        impl Fixture {
            fn new(target_subdir: &str, populate: impl FnOnce(&Path, &Path)) -> Self {
                let tmp = tempfile::tempdir().expect("tempdir");
                let root = tmp.path();
                fs::create_dir_all(root.join("outside/b")).unwrap();
                fs::write(root.join("outside/sentinel"), "keep").unwrap();
                fs::write(root.join("outside/b/sentinel"), "keep").unwrap();
                fs::create_dir_all(root.join("site/assets")).unwrap();
                fs::write(root.join("site/index.html"), "<h1>site</h1>").unwrap();
                fs::write(root.join("site/assets/style.css"), "body{}").unwrap();

                git(root, &["init", "--bare", "remote.git"]);
                git(root, &["init", "seed"]);
                let seed = root.join("seed");
                git(&seed, &["checkout", "--orphan", "gh-pages"]);
                fs::write(seed.join("README.md"), "readme").unwrap();
                populate(&seed, &root.join("outside"));
                git(&seed, &["add", "-A"]);
                git(&seed, &["commit", "-m", "seed"]);
                git(
                    &seed,
                    &["push", "../remote.git", "HEAD:refs/heads/gh-pages"],
                );

                let opts = GitPublishOptions {
                    repo_url: root.join("remote.git").to_string_lossy().to_string(),
                    branch: "gh-pages".to_string(),
                    target_subdir: target_subdir.to_string(),
                    auth: GitAuth::Pat("dummy-token".to_string()),
                    commit_message: "Export".to_string(),
                    last_export_commit: None,
                };
                Self { tmp, opts }
            }

            async fn publish(&self) -> Result<GitPublishResult, GitFailure> {
                publish_to_directory(&self.tmp.path().join("site"), &self.opts).await
            }

            /// `git ls-tree -r` of the remote branch.
            fn remote_tree(&self) -> String {
                git(
                    &self.tmp.path().join("remote.git"),
                    &["ls-tree", "-r", "gh-pages"],
                )
            }

            fn assert_outside_untouched(&self) {
                let outside = self.tmp.path().join("outside");
                let names = |dir: &Path| {
                    let mut v: Vec<String> = fs::read_dir(dir)
                        .unwrap()
                        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
                        .collect();
                    v.sort();
                    v
                };
                assert_eq!(names(&outside), ["b", "sentinel"]);
                assert_eq!(names(&outside.join("b")), ["sentinel"]);
                for f in ["sentinel", "b/sentinel"] {
                    assert_eq!(fs::read_to_string(outside.join(f)).unwrap(), "keep");
                }
            }

            async fn assert_rejected(&self, expected: &str) {
                let before = self.remote_tree();
                let result = self.publish().await;
                self.assert_outside_untouched();
                let err = result.expect_err("export must be refused").to_string();
                assert!(err.contains(expected), "{err}");
                assert_eq!(self.remote_tree(), before);
            }
        }

        #[tokio::test]
        async fn rejects_symlink_at_target() {
            let f = Fixture::new("docs", |seed, outside| {
                symlink(outside, seed.join("docs")).unwrap();
            });
            f.assert_rejected("'docs' is a symbolic link").await;
        }

        #[tokio::test]
        async fn rejects_symlink_at_intermediate_component() {
            // `a/b` exists behind the link, `a/new` does not; both must be refused.
            for subdir in ["a/b", "a/new"] {
                let f = Fixture::new(subdir, |seed, outside| {
                    symlink(outside, seed.join("a")).unwrap();
                });
                f.assert_rejected("'a' is a symbolic link").await;
            }
        }

        #[tokio::test]
        async fn rejects_dangling_symlinks_in_target_path() {
            for (subdir, link) in [("docs", "docs"), ("a/b", "a")] {
                let f = Fixture::new(subdir, |seed, outside| {
                    symlink(outside.join("missing"), seed.join(link)).unwrap();
                });
                f.assert_rejected("is a symbolic link").await;
            }
        }

        #[tokio::test]
        async fn rejects_symlink_that_stays_inside_the_repo() {
            let f = Fixture::new("docs", |seed, _| {
                fs::create_dir(seed.join("real")).unwrap();
                fs::write(seed.join("real/file"), "x").unwrap();
                symlink("real", seed.join("docs")).unwrap();
            });
            f.assert_rejected("is a symbolic link").await;
        }

        #[tokio::test]
        async fn rejects_regular_file_in_target_path() {
            for subdir in ["docs", "docs/site"] {
                let f = Fixture::new(subdir, |seed, _| {
                    fs::write(seed.join("docs"), "file").unwrap();
                });
                f.assert_rejected("is not a directory").await;
            }
        }

        #[tokio::test]
        async fn replaces_only_symlinks_at_site_paths_without_following_them() {
            for subdir in ["docs", ""] {
                let f = Fixture::new(subdir, |seed, outside| {
                    let dest = seed.join(subdir);
                    fs::create_dir_all(dest.join("deep")).unwrap();
                    symlink(outside, dest.join("linkdir")).unwrap();
                    symlink(outside, dest.join("deep/linkdir")).unwrap();
                    // Links at paths the site itself writes to.
                    symlink(outside, dest.join("assets")).unwrap();
                    symlink(outside.join("created-by-export"), dest.join("index.html")).unwrap();
                    // A link elsewhere in the repository.
                    symlink(outside, seed.join("elsewhere")).unwrap();
                });
                let result = f.publish().await;
                f.assert_outside_untouched();
                assert!(result.expect("publish").pushed_changes);

                let tree = f.remote_tree();
                let prefix = if subdir.is_empty() { "" } else { "docs/" };
                // Links that the site does not need stay links.
                for path in ["linkdir", "deep/linkdir"] {
                    let link = tree
                        .lines()
                        .find(|l| l.ends_with(&format!("\t{prefix}{path}")))
                        .unwrap_or_else(|| panic!("{path} missing: {tree}"));
                    assert!(link.starts_with("120000 "), "{link}");
                }
                for path in ["index.html", "assets/style.css"] {
                    let line = tree
                        .lines()
                        .find(|l| l.ends_with(&format!("\t{prefix}{path}")))
                        .unwrap_or_else(|| panic!("{path} missing: {tree}"));
                    assert!(line.starts_with("100644 "), "{line}");
                }
                if !subdir.is_empty() {
                    // Content outside the target is kept, links included.
                    assert!(tree.contains("\tREADME.md"), "{tree}");
                    let link = tree.lines().find(|l| l.ends_with("\telsewhere")).unwrap();
                    assert!(link.starts_with("120000 "), "{link}");
                }
            }
        }
    }

    /// A token whose plain and encoded forms are easy to search for.
    const TOKEN: &str = "ghp_secretTestToken";

    fn assert_no_token(text: &str) {
        let encoded = BASE64.encode(format!("x-access-token:{TOKEN}"));
        assert!(!text.contains(TOKEN), "{text}");
        assert!(!text.contains(&encoded), "{text}");
    }

    /// An HTTP server on the loopback address that gives every request the same `response`, and
    /// records the requests.
    struct HttpServer {
        url: String,
        requests: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl HttpServer {
        fn start(response: String) -> Self {
            use std::io::{Read, Write};
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/site.git", listener.local_addr().unwrap());
            let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let seen = std::sync::Arc::clone(&requests);
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { break };
                    let mut request = Vec::new();
                    let mut buf = [0u8; 4096];
                    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                        match stream.read(&mut buf) {
                            Ok(n) if n > 0 => request.extend_from_slice(&buf[..n]),
                            _ => break,
                        }
                    }
                    seen.lock()
                        .unwrap()
                        .push(String::from_utf8_lossy(&request).to_string());
                    let _ = stream.write_all(response.as_bytes());
                }
            });
            Self { url, requests }
        }

        fn requests(&self) -> Vec<String> {
            self.requests.lock().unwrap().clone()
        }
    }

    fn http_response(status: &str, headers: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn redirects_are_refused_and_their_target_gets_no_request() {
        let target = HttpServer::start(http_response("404 Not Found", "", ""));
        let auth = GitAuth::Pat(TOKEN.to_string());
        for status in [
            "301 Moved Permanently",
            "302 Found",
            "307 Temporary Redirect",
        ] {
            let location = format!(
                "Location: {}/info/refs?service=git-upload-pack\r\n",
                target.url
            );
            let first = HttpServer::start(http_response(status, &location, ""));

            let err = test_git_connection(&first.url, &auth, &loopback_rules(), None)
                .await
                .expect_err("a redirect must be refused")
                .to_string();

            assert_eq!(target.requests(), Vec::<String>::new());
            assert_eq!(first.requests().len(), 1);
            assert!(err.contains("redirects to another address"), "{err}");
            assert_no_token(&err);
        }
    }

    #[tokio::test]
    async fn a_server_that_is_not_allowed_gets_no_request() {
        let server = HttpServer::start(http_response("404 Not Found", "", ""));
        let site = tempfile::tempdir().unwrap();
        let options = GitPublishOptions {
            repo_url: server.url.clone(),
            branch: "gh-pages".to_string(),
            target_subdir: String::new(),
            auth: GitAuth::Pat(TOKEN.to_string()),
            commit_message: "Export".to_string(),
            last_export_commit: None,
        };
        let all_local = GitServerRules::from_dto(&GitExportServersDto {
            local: LocalGitServers::All,
            ..Default::default()
        })
        .unwrap();
        for rules in [GitServerRules::default(), all_local] {
            let export = publish_site_to_git(site.path(), &options, &rules, None).await;
            let test = test_git_connection(&server.url, &options.auth, &rules, None).await;
            for err in [
                export.unwrap_err().to_string(),
                test.unwrap_err().to_string(),
            ] {
                assert!(err.contains("git server cannot be used"), "{err}");
                assert!(!err.contains("127.0.0.1"), "{err}");
            }
        }
        assert_eq!(server.requests(), Vec::<String>::new());
    }

    /// The name cannot be resolved, so git reaches the server only through the checked addresses.
    #[tokio::test]
    async fn git_connects_to_the_checked_addresses_and_keeps_the_name() {
        let server = HttpServer::start(http_response("404 Not Found", "", ""));
        let address = server.url.strip_prefix("http://").unwrap();
        let address = address.split('/').next().unwrap();
        let port = address.rsplit(':').next().unwrap();
        let auth = GitAuth::Pat(TOKEN.to_string());
        // Nothing listens on the first of the two addresses
        for addresses in [
            vec![address.to_string()],
            vec![format!("[::1]:{port}"), address.to_string()],
        ] {
            let seen = server.requests().len();
            let remote = Remote::Server(
                CheckedTarget::new(
                    GitTarget::parse(&format!("http://git.invalid:{port}/a/b.git")).unwrap(),
                    addresses.iter().map(|a| a.parse().unwrap()).collect(),
                ),
                None,
            );
            let err = test_remote(&remote, &auth, RunOptions::default())
                .await
                .unwrap_err()
                .to_string();
            assert!(
                err.contains("repository was not found"),
                "{addresses:?}: {err}"
            );
            let requests = server.requests();
            assert_eq!(requests.len(), seen + 1);
            assert!(
                requests[seen].contains(&format!("Host: git.invalid:{port}\r\n")),
                "{requests:?}"
            );
        }
    }

    #[tokio::test]
    async fn error_messages_contain_neither_the_token_nor_server_replies() {
        let encoded = BASE64.encode(format!("x-access-token:{TOKEN}"));
        let reply = format!("SERVER-REPLY {TOKEN} {encoded}");
        let plain = "Content-Type: text/plain\r\n";
        for status in [
            "400 Bad Request",
            "401 Unauthorized",
            "403 Forbidden",
            "404 Not Found",
            "500 SERVER-REPLY",
        ] {
            let server = HttpServer::start(http_response(status, plain, &reply));
            let err = test_git_connection(
                &server.url,
                &GitAuth::Pat(TOKEN.to_string()),
                &loopback_rules(),
                None,
            )
            .await
            .expect_err("the server refuses")
            .to_string();
            assert!(
                server.requests()[0].contains(&encoded),
                "token was not sent"
            );
            assert!(!err.contains("SERVER-REPLY"), "{status}: {err}");
            assert!(!err.contains("remote:"), "{status}: {err}");
            assert!(!err.contains("127.0.0.1"), "{status}: {err}");
            assert_no_token(&err);
        }

        // A git-level error message, which git prints as "fatal: remote error: ...".
        let packet = format!("ERR {reply}");
        let body = format!(
            "001e# service=git-upload-pack\n0000{:04x}{packet}",
            packet.len() + 4
        );
        let advert = "Content-Type: application/x-git-upload-pack-advertisement\r\n";
        let server = HttpServer::start(http_response("200 OK", advert, &body));
        let err = test_git_connection(
            &server.url,
            &GitAuth::Pat(TOKEN.to_string()),
            &loopback_rules(),
            None,
        )
        .await
        .expect_err("the server refuses")
        .to_string();
        assert!(!err.contains("SERVER-REPLY"), "{err}");
        assert_no_token(&err);
    }

    #[tokio::test]
    async fn a_silent_server_times_out_and_nothing_is_left() {
        use std::io::Read;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/site.git", listener.local_addr().unwrap());
        // Accepts connections, never answers, and reports when the other side is gone.
        let (closed_tx, mut closed_rx) = tokio::sync::mpsc::unbounded_channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut buf = [0u8; 4096];
                while matches!(stream.read(&mut buf), Ok(n) if n > 0) {}
                let _ = closed_tx.send(());
            }
        });

        let temp_root = tempfile::tempdir().unwrap();
        let limits = RunOptions {
            temp_root: temp_root.path().to_path_buf(),
            short_limit: std::time::Duration::from_secs(2),
            ..RunOptions::default()
        };
        let site = tempfile::tempdir().unwrap();
        let options = GitPublishOptions {
            repo_url: url.clone(),
            branch: "gh-pages".to_string(),
            target_subdir: String::new(),
            auth: GitAuth::Pat(TOKEN.to_string()),
            commit_message: "Export".to_string(),
            last_export_commit: None,
        };
        let remote = Remote::check(&url, &options.auth, &loopback_rules(), None)
            .await
            .unwrap();
        let export = publish_to_remote(site.path(), &options, &remote, limits.clone())
            .await
            .expect_err("the export must time out")
            .to_string();
        let test = test_remote(&remote, &options.auth, limits)
            .await
            .expect_err("the connection test must time out")
            .to_string();
        for err in [export, test] {
            assert!(err.contains("did not answer in time"), "{err}");
            // The helper that held the connection has stopped.
            tokio::time::timeout(std::time::Duration::from_secs(10), closed_rx.recv())
                .await
                .expect("the connection is still open");
        }
        assert_eq!(fs::read_dir(temp_root.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn a_login_is_only_used_with_its_own_kind_of_url() {
        let pat = GitAuth::Pat(TOKEN.to_string());
        let key = GitAuth::SshPrivateKey("key".to_string());
        for url in ["git@localhost:a/b.git", "ssh://git@localhost/a/b.git"] {
            let err = test_git_connection(url, &pat, &loopback_rules(), None)
                .await
                .unwrap_err()
                .to_string();
            assert!(err.contains("access token only works"), "{err}");
        }
        for url in ["https://localhost/a/b.git", "http://localhost/a/b.git"] {
            let err = test_git_connection(url, &key, &loopback_rules(), None)
                .await
                .unwrap_err()
                .to_string();
            assert!(err.contains("SSH key only works"), "{err}");
        }
    }

    #[test]
    fn only_ssh_servers_other_than_github_are_confirmed() {
        for (url, server) in [
            ("git@git.lan:a/b", Some("git.lan")),
            ("ssh://git@git.lan:2222/a", Some("[git.lan]:2222")),
            ("git@github.com:a/b", None),
            ("ssh://git@ssh.github.com:443/a", None),
            ("https://git.lan/a", None),
            ("", None),
        ] {
            assert_eq!(server_to_confirm(url).as_deref(), server, "{url}");
        }
    }

    #[tokio::test]
    async fn an_ssh_server_without_a_confirmed_key_gets_no_connection() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!("ssh://git@127.0.0.1:{port}/a.git");
        // Confirmed for the usual port
        let other = HostKey::parse(
            "127.0.0.1 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl",
        )
        .unwrap();
        let auth = GitAuth::SshPrivateKey("key".to_string());
        for confirmed in [None, Some(&other)] {
            let result = test_git_connection(&url, &auth, &loopback_rules(), confirmed).await;
            assert_eq!(result, Err(GitError::HostKeyNotConfirmed.into()));
        }
        let accepted = listener.accept().map(drop).map_err(|e| e.kind());
        assert_eq!(accepted, Err(ErrorKind::WouldBlock));
    }

    #[tokio::test]
    async fn publishes_and_updates_local_bare_git_repo() {
        if !is_git_available() {
            return;
        }
        let tmp = tempfile::tempdir().expect("tempdir");
        let bare_repo = tmp.path().join("remote.git");
        test_git(tmp.path(), &["init", "--bare", "remote.git"]);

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
            last_export_commit: None,
        };

        let first = publish_to_directory(&site_dir, &opts)
            .await
            .expect("first publish");
        assert!(first.pushed_changes);
        assert!(!first.commit_sha.is_empty());

        // Second publish with identical content should be a no-op
        let second = publish_to_directory(&site_dir, &opts)
            .await
            .expect("second publish");
        assert!(!second.pushed_changes);
        assert_eq!(second.commit_sha, first.commit_sha);

        // Third publish with updated content should create a new commit
        fs::write(site_dir.join("index.html"), "<h1>Hello v2</h1>").unwrap();
        let third = publish_to_directory(&site_dir, &opts)
            .await
            .expect("third publish");
        assert!(third.pushed_changes);
        assert_ne!(third.commit_sha, first.commit_sha);
    }

    #[tokio::test]
    async fn commits_only_pages_that_changed_apart_from_the_time() {
        use super::super::page_time::time_element;
        use super::super::site_builder::{
            build_static_site, ExportCollection, ExportDataset, ExportDatum, ImageMode,
            SiteBuildOptions,
        };

        let tmp = tempfile::tempdir().unwrap();
        let (bare_repo, options) = seeded_repo(tmp.path(), &[("README.md", "readme")]);
        let collection = |id: &str| ExportCollection {
            position: 0,
            id: id.to_string(),
            parent_id: None,
            title: format!("Collection {id}"),
            color: String::new(),
            image: None,
            data: vec![],
            visibility: "public".to_string(),
        };
        let mut dataset = ExportDataset {
            root_collection_ids: vec!["a".to_string(), "b".to_string()],
            collections: vec![collection("a"), collection("b")],
            ..Default::default()
        };
        let time = |minute: i64| chrono::DateTime::from_timestamp(minute * 60, 0).unwrap();
        let export = async |dataset: &ExportDataset, minute: i64| {
            let site = tmp.path().join(format!("site-{minute}"));
            let build_options = SiteBuildOptions {
                site_title: "Export".to_string(),
                username: "alice".to_string(),
                custom_domain: None,
                image_mode: ImageMode::Full,
                interactive_js: true,
                max_file_size: u64::MAX,
                skipped_non_public: 0,
                generated_at: time(minute),
            };
            build_static_site(dataset, tmp.path(), &site, &build_options).unwrap();
            publish_to_directory(&site, &options).await.unwrap()
        };

        let first = export(&dataset, 1).await;
        assert!(first.pushed_changes);
        let second = export(&dataset, 2).await;
        assert!(!second.pushed_changes);
        assert_eq!(second.commit_sha, first.commit_sha);

        // The title is on more pages than a field
        dataset.collections[0].data.push(ExportDatum {
            id: "field".to_string(),
            datum_type: "text".to_string(),
            label: Some("Time".to_string()),
            value: Some(time_element(time(1))),
            currency: None,
            image: None,
            image_small_thumbnail: None,
            image_large_thumbnail: None,
            file: None,
            video: None,
            original_filename: None,
            visibility: "public".to_string(),
        });
        let third = export(&dataset, 3).await;
        assert!(third.pushed_changes);
        let changed = || {
            test_git(
                &bare_repo,
                &["diff", "--name-only", "gh-pages~", "gh-pages"],
            )
        };
        assert_eq!(changed().trim(), "collections/a/index.html");

        // A time that a user entered is content
        dataset.collections[0].data[0].value = Some(time_element(time(2)));
        assert!(export(&dataset, 4).await.pushed_changes);
        assert_eq!(changed().trim(), "collections/a/index.html");
        assert!(!export(&dataset, 5).await.pushed_changes);
    }

    /// The files on the export branch, without the list of exported files.
    fn published_files(bare_repo: &Path) -> Vec<String> {
        test_git(bare_repo, &["ls-tree", "-r", "--name-only", "gh-pages"])
            .lines()
            .filter(|file| !file.ends_with(super::super::site_sync::LIST_FILE))
            .map(str::to_string)
            .collect()
    }

    /// A repository with the given files on its export branch, and options to export to it.
    fn seeded_repo(root: &Path, files: &[(&str, &str)]) -> (PathBuf, GitPublishOptions) {
        let seed = root.join("seed");
        test_git(root, &["init", "--bare", "remote.git"]);
        test_git(root, &["init", "seed"]);
        for (file, content) in files {
            let path = seed.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        test_git(&seed, &["add", "--all", "--force"]);
        let author = format!("user.email={AUTHOR_EMAIL}");
        test_git(&seed, &["-c", &author, "commit", "-m", "seed"]);
        let push = ["push", "../remote.git", "HEAD:refs/heads/gh-pages"];
        test_git(&seed, &push);

        let bare_repo = root.join("remote.git");
        let options = GitPublishOptions {
            repo_url: bare_repo.to_string_lossy().to_string(),
            branch: "gh-pages".to_string(),
            target_subdir: String::new(),
            auth: GitAuth::Pat("dummy-token".to_string()),
            commit_message: "Export".to_string(),
            last_export_commit: None,
        };
        (bare_repo, options)
    }

    #[tokio::test]
    async fn keeps_files_that_no_export_created() {
        for (subdir, prefix) in [("", ""), ("docs", "docs/")] {
            let tmp = tempfile::tempdir().unwrap();
            let foreign = [
                ".github/workflows/ci.yml",
                ".gitignore",
                "CNAME",
                "README.md",
                "docs/CNAME",
                "docs/manual.md",
                "src/main.rs",
            ];
            // The site is published although the user's rules ignore its files.
            let (bare_repo, mut options) = seeded_repo(tmp.path(), &foreign.map(|f| (f, "*\n")));
            options.target_subdir = subdir.to_string();
            let site = tmp.path().join("site");
            fs::create_dir(&site).unwrap();
            for page in ["index.html", "old.html"] {
                fs::write(site.join(page), page).unwrap();
            }
            let expected = |pages: &[&str]| {
                let mut files: Vec<String> = foreign.iter().map(|f| f.to_string()).collect();
                files.extend(pages.iter().map(|page| format!("{prefix}{page}")));
                files.sort();
                files
            };

            publish_to_directory(&site, &options).await.unwrap();
            let files = published_files(&bare_repo);
            assert_eq!(files, expected(&["index.html", "old.html"]));

            fs::remove_file(site.join("old.html")).unwrap();
            publish_to_directory(&site, &options).await.unwrap();
            assert_eq!(published_files(&bare_repo), expected(&["index.html"]));
        }
    }

    /// Like [`seeded_repo`], with submodules that cannot be fetched.
    fn seeded_repo_with_submodules(
        root: &Path,
        files: &[(&str, &str)],
        submodules: &[&str],
    ) -> (PathBuf, GitPublishOptions) {
        let (bare_repo, options) = seeded_repo(root, files);
        let seed = root.join("seed");
        for (i, path) in submodules.iter().enumerate() {
            let info = format!("160000,{},{path}", "1".repeat(40));
            test_git(&seed, &["update-index", "--add", "--cacheinfo", &info]);
            for (key, value) in [("path", *path), ("url", "file:///missing.git")] {
                let key = format!("submodule.Module {i}.x.{key}");
                test_git(&seed, &["config", "--file", ".gitmodules", &key, value]);
            }
        }
        test_git(&seed, &["add", ".gitmodules"]);
        test_git(&seed, &["commit", "-m", "submodules"]);
        let push = ["push", "../remote.git", "HEAD:refs/heads/gh-pages"];
        test_git(&seed, &push);
        (bare_repo, options)
    }

    fn small_site(root: &Path) -> PathBuf {
        let site = root.join("site");
        for file in ["index.html", "assets/media/a.png", "items/1/index.html"] {
            let path = site.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, file).unwrap();
        }
        site
    }

    /// The paths of the submodules on the export branch, from its files and from `.gitmodules`.
    fn published_submodules(bare_repo: &Path) -> (Vec<String>, Vec<String>) {
        let links = test_git(bare_repo, &["ls-tree", "-r", "gh-pages"])
            .lines()
            .filter(|line| line.starts_with("160000 "))
            .filter_map(|line| line.split_once('\t'))
            .map(|(_, path)| path.to_string())
            .collect();
        let has_file = published_files(bare_repo).contains(&".gitmodules".to_string());
        let mut entries: Vec<String> = if has_file {
            test_git(bare_repo, &["show", "gh-pages:.gitmodules"])
                .lines()
                .filter_map(|line| line.trim().strip_prefix("path = "))
                .map(str::to_string)
                .collect()
        } else {
            Vec::new()
        };
        entries.sort();
        (links, entries)
    }

    #[tokio::test]
    async fn replaces_only_submodules_at_paths_of_the_site() {
        for (subdir, prefix) in [("", ""), ("docs", "docs/")] {
            let tmp = tempfile::tempdir().unwrap();
            let in_target = |path: &str| format!("{prefix}{path}");
            // At and below a folder of the site, and below a path that is a file of the site
            let replaced = ["assets", "items/1", "index.html/theme"].map(in_target);
            let mut kept = vec![
                in_target("items/2"),
                in_target("asset"),
                "theme".to_string(),
            ];
            if !subdir.is_empty() {
                kept.push("assets".to_string());
            }
            kept.sort();
            let submodules: Vec<&str> = replaced.iter().chain(&kept).map(String::as_str).collect();
            let (bare_repo, mut options) =
                seeded_repo_with_submodules(tmp.path(), &[("README.md", "readme")], &submodules);
            options.target_subdir = subdir.to_string();
            let site = small_site(tmp.path());

            assert!(
                publish_to_directory(&site, &options)
                    .await
                    .unwrap()
                    .pushed_changes
            );
            let files = published_files(&bare_repo);
            for file in ["index.html", "assets/media/a.png", "items/1/index.html"] {
                assert!(files.contains(&in_target(file)), "{file}: {files:?}");
            }
            assert!(files.contains(&"README.md".to_string()));
            assert_eq!(published_submodules(&bare_repo), (kept.clone(), kept));

            let again = publish_to_directory(&site, &options).await.unwrap();
            assert!(!again.pushed_changes);
        }
    }

    #[tokio::test]
    async fn removes_an_empty_list_of_submodules() {
        let tmp = tempfile::tempdir().unwrap();
        let files = [("README.md", "readme")];
        let (bare_repo, options) = seeded_repo_with_submodules(tmp.path(), &files, &["assets"]);
        let site = small_site(tmp.path());
        publish_to_directory(&site, &options).await.unwrap();
        assert_eq!(
            published_files(&bare_repo),
            [
                "README.md",
                "assets/media/a.png",
                "index.html",
                "items/1/index.html"
            ]
        );
    }

    #[tokio::test]
    async fn refuses_a_target_folder_in_a_submodule() {
        for subdir in ["docs", "docs/site"] {
            let tmp = tempfile::tempdir().unwrap();
            let files = [("README.md", "readme")];
            let (bare_repo, mut options) =
                seeded_repo_with_submodules(tmp.path(), &files, &["docs"]);
            options.target_subdir = subdir.to_string();
            let before = test_git(&bare_repo, &["rev-parse", "gh-pages"]);
            let error = publish_to_directory(&small_site(tmp.path()), &options)
                .await
                .expect_err("must be refused")
                .to_string();
            assert!(error.contains("'docs' is a git submodule"), "{error}");
            assert_eq!(test_git(&bare_repo, &["rev-parse", "gh-pages"]), before);
        }
    }

    #[tokio::test]
    async fn cleans_up_an_export_without_a_list_only_if_it_is_the_last_commit() {
        let page = "<footer class=\"footer\">Generated by Koillection &middot; 2026-01-02 03:04 UTC</footer>";
        for known in [true, false] {
            let tmp = tempfile::tempdir().unwrap();
            let (bare_repo, mut options) =
                seeded_repo(tmp.path(), &[("index.html", page), ("old.html", page)]);
            let head = test_git(&bare_repo, &["rev-parse", "gh-pages"]);
            options.last_export_commit = known.then(|| head.trim().to_string());
            let site = tmp.path().join("site");
            fs::create_dir(&site).unwrap();
            fs::write(site.join("index.html"), "new").unwrap();

            publish_to_directory(&site, &options).await.unwrap();
            let expected: &[&str] = if known {
                &["index.html"]
            } else {
                &["index.html", "old.html"]
            };
            assert_eq!(published_files(&bare_repo), expected);
        }

        // The same commit by someone else
        let tmp = tempfile::tempdir().unwrap();
        let (bare_repo, mut options) =
            seeded_repo(tmp.path(), &[("index.html", page), ("old.html", page)]);
        let seed = tmp.path().join("seed");
        test_git(&seed, &["commit", "--allow-empty", "-m", "by hand"]);
        test_git(
            &seed,
            &["push", "../remote.git", "HEAD:refs/heads/gh-pages"],
        );
        let head = test_git(&bare_repo, &["rev-parse", "gh-pages"]);
        options.last_export_commit = Some(head.trim().to_string());
        let site = tmp.path().join("site");
        fs::create_dir(&site).unwrap();
        fs::write(site.join("index.html"), "new").unwrap();
        publish_to_directory(&site, &options).await.unwrap();
        assert_eq!(published_files(&bare_repo), ["index.html", "old.html"]);
    }

    #[tokio::test]
    async fn test_connection_verifies_write_access_without_mutating_remote() {
        if !is_git_available() {
            return;
        }
        let tmp = tempfile::tempdir().expect("tempdir");
        let bare_repo = tmp.path().join("remote.git");
        test_git(tmp.path(), &["init", "--bare", "remote.git"]);

        let auth = GitAuth::Pat("dummy-token".to_string());

        let msg = test_remote(
            &Remote::Directory(bare_repo.clone()),
            &auth,
            RunOptions::default(),
        )
        .await
        .expect("dry-run write test should succeed on writable bare repo");
        assert!(msg.contains("write/push access"));

        // Confirm dry-run did not create any branches on the remote
        let refs = test_git(&bare_repo, &["for-each-ref"]);
        assert!(refs.trim().is_empty());
    }
}
