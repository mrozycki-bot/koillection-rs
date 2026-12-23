//! The only place that starts `git`, `ssh` and `ssh-keygen`.
//!
//! The servers they talk to are chosen by users, so every run
//! - has a time limit that also covers the helpers git starts (`git-remote-https`, `ssh`),
//! - sees neither the server's environment nor any git or ssh configuration of the machine,
//! - reports failures as a fixed [`GitError`], never as text that came from the other server,
//! - connects only to addresses that were checked before, see [`Pin`],
//! - leaves no process or file behind, also when the calling task is cancelled or panics.
//!
//! Options that depend on the repository or on the login belong in [`connection_options`].

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::net::IpAddr;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use regex::Regex;
use rustix::io::Errno;
use rustix::process::{
    kill_process_group, test_kill_process, waitpgid, Pid, Signal, WaitOptions, WaitStatus,
};
use tempfile::TempDir;
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, Command};

use super::git_publisher::GitAuth;
use super::git_target::{CheckedTarget, Protocol};
use super::host_key::{HostKey, TrustedKeys};

/// Start of the name of every temporary directory, followed by the process ID of the server.
const WORK_DIR_PREFIX: &str = "koillection-git-";

/// How much of a program's output is kept. The rest is read and dropped.
const MAX_OUTPUT_BYTES: u64 = 1024 * 1024;

/// How long to wait for killed processes to disappear.
const STOP_LIMIT: Duration = Duration::from_secs(5);

/// The only variables passed on from the server's environment. Proxy variables are left out on
/// purpose, as in [`crate::services::ssrf`].
const INHERITED_VARIABLES: [&str; 5] = [
    "GIT_SSL_CAINFO",
    "GIT_SSL_CAPATH",
    "NIX_SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "SSL_CERT_FILE",
];

/// A name in quotes, but not the apostrophe in "couldn't".
static QUOTED_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\B'.*?'\B").expect("valid regex"));

/// Why a run failed. The messages are shown to users.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum GitError {
    #[error("{0} could not be started. Is it installed on the server?")]
    NotStarted(&'static str),
    #[error("The git installed on the server is too old. Exports over https and http need git 2.37 or later. Update git, or use an SSH key.")]
    TooOld,
    #[error("The git server did not answer in time.")]
    TimedOut,
    #[error("The git server redirects to another address, which is not followed. Enter the repository's current address, exactly as its host shows it for cloning.")]
    Redirected,
    #[error("The git server did not accept the login, or the login may not do this.")]
    AccessDenied,
    #[error("The repository was not found, or the login may not see it.")]
    NotFound,
    #[error("The git server could not be reached.")]
    Unreachable,
    #[error("The identity of the git server could not be verified.")]
    UntrustedServer,
    #[error("The identity of the git server is not confirmed yet, so nothing was sent to it. Use \"Test Saved Connection\" on the export page, compare the fingerprint of the server's key, and confirm it.")]
    HostKeyNotConfirmed,
    #[error("The git server has another key than the one you confirmed, so nothing was sent to it. The server may have a new key, or another server may be posing as it. Ask whoever runs the server. If the change is expected, use \"Test Saved Connection\" on the export page to compare and confirm the new key.")]
    HostKeyChanged,
    #[error("The server did not identify itself with one of GitHub's published keys, so nothing was sent to it. Another server may be posing as GitHub: check the network and the DNS settings of the Koillection server. If GitHub has announced new keys, update Koillection.")]
    NotGitHub,
    #[error("The git server rejected the push. The branch may be protected, or it changed at the same time.")]
    PushRejected,
    #[error("{0} failed.")]
    Failed(&'static str),
}

impl From<GitError> for String {
    fn from(error: GitError) -> Self {
        error.to_string()
    }
}

/// Why a connection test or an export failed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum GitFailure {
    #[error("{0}")]
    Git(#[from] GitError),
    #[error("{0}")]
    Other(String),
}

impl From<String> for GitFailure {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}

impl GitFailure {
    /// Whether the user has to confirm the key of the server before anything is sent to it.
    pub fn needs_host_key(&self) -> bool {
        matches!(
            self,
            Self::Git(GitError::HostKeyNotConfirmed | GitError::HostKeyChanged)
        )
    }
}

impl GitError {
    /// Picks the message for a failed run from what git and ssh print in the C locale. A server
    /// can influence the choice, but not the text.
    ///
    /// The output also names the repository, its host and the branch. Quoted names are removed.
    /// Others remain, so every pattern has a character that a host or branch name cannot have.
    fn from_output(program: &'static str, stderr: &str) -> Self {
        const PATTERNS: [(&str, GitError); 30] = [
            ("returned error: 30", GitError::Redirected),
            ("host key verification failed", GitError::UntrustedServer),
            ("ssl certificate problem", GitError::UntrustedServer),
            ("certificate verification failed", GitError::UntrustedServer),
            ("certificate verify failed", GitError::UntrustedServer),
            ("certificate subject name", GitError::UntrustedServer),
            ("server verification failed", GitError::UntrustedServer),
            ("gnutls_handshake() failed", GitError::UntrustedServer),
            ("tls connect error", GitError::UntrustedServer),
            ("returned error: 401", GitError::AccessDenied),
            ("returned error: 403", GitError::AccessDenied),
            ("authentication failed", GitError::AccessDenied),
            ("could not read username", GitError::AccessDenied),
            ("could not read password", GitError::AccessDenied),
            ("permission denied", GitError::AccessDenied),
            ("permission to ", GitError::AccessDenied),
            ("marked as read only", GitError::AccessDenied),
            ("returned error: 404", GitError::NotFound),
            ("' not found", GitError::NotFound),
            ("repository not found", GitError::NotFound),
            ("could not resolve", GitError::Unreachable),
            ("couldn't connect", GitError::Unreachable),
            ("failed to connect", GitError::Unreachable),
            ("connection refused", GitError::Unreachable),
            ("connection timed out", GitError::Unreachable),
            ("connection reset", GitError::Unreachable),
            ("no route to host", GitError::Unreachable),
            ("empty reply", GitError::Unreachable),
            ("[rejected]", GitError::PushRejected),
            ("[remote rejected]", GitError::PushRejected),
        ];
        let text = stderr
            .lines()
            .filter(|line| !line.starts_with("remote:"))
            .collect::<Vec<_>>()
            .join("\n")
            .to_lowercase();
        let text = QUOTED_NAME.replace_all(&text, "''");
        PATTERNS
            .iter()
            .find(|(pattern, _)| text.contains(pattern))
            .map_or(Self::Failed(program), |(_, error)| *error)
    }
}

/// Settings of all runs that belong to one job.
#[derive(Debug, Clone)]
pub struct RunOptions {
    /// Where temporary directories are created.
    pub temp_root: PathBuf,
    /// Search path for programs.
    pub path: Option<OsString>,
    /// Limit for runs that move little data.
    pub short_limit: Duration,
    /// Limit for runs that may move the whole site.
    pub transfer_limit: Duration,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            temp_root: std::env::temp_dir(),
            path: std::env::var_os("PATH"),
            short_limit: Duration::from_secs(60),
            transfer_limit: Duration::from_secs(30 * 60),
        }
    }
}

/// A private temporary directory, removed when the last clone is dropped. Running processes hold
/// a clone, so it is never removed while one of them could still write to it.
#[derive(Debug, Clone)]
pub struct WorkDir(Arc<TempDir>);

impl WorkDir {
    pub fn create(temp_root: &Path) -> Result<Self, String> {
        // `tempfile` creates it with mode 0700.
        tempfile::Builder::new()
            .prefix(&format!("{WORK_DIR_PREFIX}{}-", std::process::id()))
            .tempdir_in(temp_root)
            .map(|dir| Self(Arc::new(dir)))
            .map_err(|e| format!("Failed to create temp directory: {e}"))
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }
}

/// Removes temporary directories of servers that no longer run. They can hold a private key when
/// a server was killed during an export. Only call this before the first run: directories with
/// this process's own ID are taken for those of an earlier server, as a container always starts
/// with the same ID.
pub fn remove_stale_work_dirs(temp_root: &Path) {
    let Ok(entries) = fs::read_dir(temp_root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .and_then(|name| name.strip_prefix(WORK_DIR_PREFIX))
            .and_then(|rest| rest.split('-').next())
            .and_then(|pid| pid.parse::<i32>().ok())
            .filter(|pid| *pid > 0)
            .and_then(Pid::from_raw)
        else {
            continue;
        };
        let abandoned =
            pid == rustix::process::getpid() || test_kill_process(pid) == Err(Errno::SRCH);
        if abandoned && entry.file_type().is_ok_and(|t| t.is_dir()) {
            if let Err(e) = fs::remove_dir_all(entry.path()) {
                tracing::warn!(error = %e, "Failed to remove an old temporary export directory");
            }
        }
    }
}

/// Runs git with one login.
pub struct GitRunner {
    work_dir: WorkDir,
    options: RunOptions,
    connection: ConnectionOptions,
    protocols: String,
}

/// The checked addresses that git or ssh must use instead of looking up the name of the server.
/// Certificates and host keys are still checked against the name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pin {
    /// Nothing to look up
    None,
    /// For `http.curloptResolve`
    Curl(String),
    Ssh {
        address: IpAddr,
        /// The name to use in `known_hosts`
        known_hosts_name: String,
        /// The only keys the server may have
        trusted_keys: TrustedKeys,
    },
}

struct ConnectionOptions {
    git_config: Vec<(&'static str, String)>,
    ssh_command: Option<String>,
    /// What it means when ssh does not accept the key of the server
    untrusted: GitError,
}

/// Builds the git settings and the ssh command line for a login and a server.
fn connection_options(
    work_dir: &Path,
    auth: &GitAuth,
    pin: &Pin,
) -> Result<ConnectionOptions, String> {
    let mut git_config = vec![
        // Otherwise the login is sent to whatever server the redirect names.
        ("http.followRedirects", "false".to_string()),
        ("credential.helper", String::new()),
        ("core.askPass", String::new()),
        ("core.hooksPath", "/dev/null".to_string()),
        ("core.fsmonitor", "false".to_string()),
        // Clean-up would continue in the background, outside of the process group.
        ("gc.auto", "0".to_string()),
        ("maintenance.auto", "false".to_string()),
    ];
    if let Pin::Curl(resolve) = pin {
        git_config.push(("http.curloptResolve", resolve.clone()));
    }

    match auth {
        GitAuth::Pat(token) => {
            let token = token.trim();
            if token.is_empty() {
                return Err("GitHub Personal Access Token (PAT) is not configured".to_string());
            }
            let basic = BASE64.encode(format!("x-access-token:{token}"));
            git_config.push(("http.extraHeader", format!("AUTHORIZATION: basic {basic}")));
            Ok(ConnectionOptions {
                git_config,
                ssh_command: None,
                untrusted: GitError::UntrustedServer,
            })
        }
        GitAuth::SshPrivateKey(private_key) => {
            let private_key = private_key.trim();
            if private_key.is_empty() {
                return Err("SSH private key is not configured".to_string());
            }
            let key_path = work_dir.join("deploy_key");
            // OpenSSH requires the trailing newline.
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&key_path)
                .and_then(|mut file| writeln!(file, "{private_key}"))
                .map_err(|e| format!("Failed to write temporary SSH key: {e}"))?;

            let Pin::Ssh {
                address,
                known_hosts_name,
                trusted_keys,
            } = pin
            else {
                return Err(GitError::HostKeyNotConfirmed.into());
            };
            let known_hosts = work_dir.join("known_hosts");
            fs::write(&known_hosts, trusted_keys.known_hosts(known_hosts_name))
                .map_err(|e| format!("Failed to write temporary SSH file: {e}"))?;
            let mut ssh_options = vec![
                "IdentitiesOnly=yes".to_string(),
                "IdentityAgent=none".to_string(),
                "StrictHostKeyChecking=yes".to_string(),
            ];
            ssh_options.extend(server_options(&known_hosts, *address, known_hosts_name));
            // `-F /dev/null` ignores the ssh configuration of the machine and of the account.
            let mut ssh_command = format!(
                "ssh -F /dev/null -i {}",
                shell_quote(&key_path.to_string_lossy())
            );
            for option in &ssh_options {
                ssh_command.push_str(" -o ");
                ssh_command.push_str(&shell_quote(option));
            }
            Ok(ConnectionOptions {
                git_config,
                ssh_command: Some(ssh_command),
                untrusted: match trusted_keys {
                    TrustedKeys::GitHub => GitError::NotGitHub,
                    TrustedKeys::Confirmed(_) => GitError::HostKeyChanged,
                },
            })
        }
    }
}

/// The ssh options that name the server and the only file with keys of servers.
fn server_options(known_hosts: &Path, address: IpAddr, known_hosts_name: &str) -> [String; 6] {
    [
        "BatchMode=yes".to_string(),
        format!("UserKnownHostsFile=\"{}\"", known_hosts.display()),
        // `-F` does not turn off the file of the machine
        "GlobalKnownHostsFile=/dev/null".to_string(),
        "UpdateHostKeys=no".to_string(),
        format!("HostName={address}"),
        format!("HostKeyAlias={known_hosts_name}"),
    ]
}

fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

impl GitRunner {
    /// Prepares runs that can connect to `remote` and to no other server. An SSH server other than
    /// GitHub must have the key that the user `confirmed`.
    pub async fn connect(
        work_dir: WorkDir,
        auth: &GitAuth,
        remote: &CheckedTarget,
        confirmed: Option<&HostKey>,
        options: RunOptions,
    ) -> Result<Self, GitFailure> {
        let protocol = remote.target().protocol();
        let pin = if protocol == Protocol::Ssh {
            Pin::Ssh {
                trusted_keys: TrustedKeys::find(remote.target(), confirmed)
                    .ok_or(GitError::HostKeyNotConfirmed)?,
                address: remote.ssh_address().await?,
                known_hosts_name: remote.known_hosts_name(),
            }
        } else {
            remote.curl_resolve().map_or(Pin::None, Pin::Curl)
        };
        let runner = Self::new(work_dir, auth, protocol.name(), &pin, options)?;
        if protocol != Protocol::Ssh {
            // An older git ignores the setting without a word, and looks the name up again
            let version = runner.git(runner.work_dir.path(), &["--version"]).await?;
            if !can_pin_http(&version) {
                return Err(GitError::TooOld.into());
            }
        }
        Ok(runner)
    }

    /// `protocols` lists the transports git may use, separated by colons.
    pub fn new(
        work_dir: WorkDir,
        auth: &GitAuth,
        protocols: &str,
        pin: &Pin,
        options: RunOptions,
    ) -> Result<Self, String> {
        let connection = connection_options(work_dir.path(), auth, pin)?;
        Ok(Self {
            work_dir,
            options,
            connection,
            protocols: protocols.to_string(),
        })
    }

    /// Runs a git command that moves little data, and returns what it prints.
    pub async fn git(&self, cwd: &Path, args: &[&str]) -> Result<String, GitError> {
        self.run(cwd, args, self.options.short_limit).await
    }

    /// Like [`Self::git`], for commands whose duration depends on the size of the site.
    pub async fn git_transfer(&self, cwd: &Path, args: &[&str]) -> Result<String, GitError> {
        self.run(cwd, args, self.options.transfer_limit).await
    }

    async fn run(&self, cwd: &Path, args: &[&str], limit: Duration) -> Result<String, GitError> {
        let mut cmd = git_command(&self.options);
        cmd.current_dir(cwd)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ALLOW_PROTOCOL", &self.protocols);
        // Passed in the environment, so that the login is neither in the arguments, which every
        // user of the machine can read, nor in `.git/config`.
        let git_config = &self.connection.git_config;
        cmd.env("GIT_CONFIG_COUNT", git_config.len().to_string());
        for (i, (key, value)) in git_config.iter().enumerate() {
            cmd.env(format!("GIT_CONFIG_KEY_{i}"), key)
                .env(format!("GIT_CONFIG_VALUE_{i}"), value);
        }
        if let Some(ssh_command) = &self.connection.ssh_command {
            cmd.env("GIT_SSH_COMMAND", ssh_command)
                .env("GIT_SSH_VARIANT", "ssh");
        }
        run(cmd, "git", &self.work_dir, limit)
            .await
            .map_err(|error| match error {
                GitError::UntrustedServer => self.connection.untrusted,
                other => other,
            })
    }
}

/// Asks an SSH server for its key, without logging in. The key is not trusted by that: the user
/// has to confirm it.
pub async fn fetch_host_key(
    remote: &CheckedTarget,
    options: &RunOptions,
) -> Result<HostKey, GitFailure> {
    let target = remote.target();
    let name = remote.known_hosts_name();
    let work_dir = WorkDir::create(&options.temp_root)?;
    let known_hosts = work_dir.path().join("known_hosts");

    let mut cmd = clean_command("ssh", options);
    cmd.current_dir(work_dir.path())
        .args(["-F", "/dev/null", "-T", "-p", &target.port().to_string()])
        .args(["-l", target.ssh_user()]);
    let address = remote.ssh_address().await?;
    let options_for_key = [
        // Writes the key to the empty file
        "StrictHostKeyChecking=accept-new".to_string(),
        "HashKnownHosts=no".to_string(),
        // Never offers a key or a password
        "PreferredAuthentications=none".to_string(),
        "IdentityAgent=none".to_string(),
    ];
    for option in options_for_key
        .into_iter()
        .chain(server_options(&known_hosts, address, &name))
    {
        cmd.args(["-o", &option]);
    }
    cmd.args(["--", &target.host().to_string(), "true"]);
    let result = run(cmd, "ssh", &work_dir, options.short_limit).await;

    // The login is refused as a rule, which comes after the key
    fs::read_to_string(&known_hosts)
        .unwrap_or_default()
        .lines()
        .find_map(HostKey::parse)
        .filter(|key| key.server() == name)
        .ok_or_else(|| result.err().unwrap_or(GitError::Failed("ssh")).into())
}

/// Whether git knows `http.curloptResolve`, from the output of `git --version`.
fn can_pin_http(version: &str) -> bool {
    let mut numbers = version
        .trim()
        .strip_prefix("git version ")
        .unwrap_or_default()
        .split('.')
        .map_while(|part| part.parse::<u32>().ok());
    match (numbers.next(), numbers.next()) {
        (Some(major), Some(minor)) => (major, minor) >= (2, 37),
        _ => false,
    }
}

/// Runs `ssh-keygen` with `args`.
pub async fn run_ssh_keygen(
    work_dir: &WorkDir,
    args: &[&str],
    options: &RunOptions,
) -> Result<(), GitError> {
    let mut cmd = clean_command("ssh-keygen", options);
    cmd.current_dir(work_dir.path()).args(args);
    run(cmd, "ssh-keygen", work_dir, options.short_limit)
        .await
        .map(drop)
}

/// Returns true if the `git` CLI binary is available on PATH.
pub fn is_git_available() -> bool {
    let mut cmd = git_command(&RunOptions::default());
    cmd.arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    let deadline = Instant::now() + STOP_LIMIT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(2)),
            _ => {
                if let Some(pgid) = i32::try_from(child.id()).ok().and_then(Pid::from_raw) {
                    let _ = kill_process_group(pgid, Signal::KILL);
                }
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// Git without the configuration of the machine and of the account.
fn git_command(options: &RunOptions) -> std::process::Command {
    let mut cmd = clean_command("git", options);
    cmd.env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null");
    cmd
}

/// Runs git for the setup and the checks of a test, and returns what it prints. Tests must not
/// start git in another way: with an inherited `GIT_DIR`, as in a git hook, it would change the
/// repository that variable names instead of the one in `cwd`.
#[cfg(test)]
pub fn test_git(cwd: &Path, args: &[&str]) -> String {
    let out = git_command(&RunOptions::default())
        .current_dir(cwd)
        .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
        .args(args)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

/// A command in its own process group that inherits nothing but [`INHERITED_VARIABLES`].
fn clean_command(program: &str, options: &RunOptions) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    cmd.env_clear().process_group(0).stdin(Stdio::null());
    if let Some(path) = &options.path {
        cmd.env("PATH", path);
    }
    for name in INHERITED_VARIABLES {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    // The messages matched in `GitError::from_output` are English.
    cmd.env("LC_ALL", "C");
    cmd
}

async fn run(
    mut cmd: std::process::Command,
    program: &'static str,
    work_dir: &WorkDir,
    limit: Duration,
) -> Result<String, GitError> {
    cmd.env("HOME", work_dir.path())
        .env("XDG_CONFIG_HOME", work_dir.path())
        .env("TMPDIR", work_dir.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = Command::from(cmd)
        .spawn()
        .map_err(|_| GitError::NotStarted(program))?;
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let mut group = ProcessGroup::new(child, work_dir.clone());

    // The pipes stay open as long as any helper has them, so this waits for helpers as well.
    let finished = tokio::time::timeout(limit, async {
        tokio::join!(read_output(stdout), read_output(stderr), group.wait())
    })
    .await;
    group.stop().await;

    let Ok((stdout, stderr, succeeded)) = finished else {
        return Err(GitError::TimedOut);
    };
    if succeeded {
        Ok(stdout)
    } else {
        Err(GitError::from_output(program, &stderr))
    }
}

/// Reads until the end, and returns the first [`MAX_OUTPUT_BYTES`].
async fn read_output(pipe: Option<impl AsyncRead + Unpin>) -> String {
    let Some(mut pipe) = pipe else {
        return String::new();
    };
    let mut kept = Vec::new();
    let _ = (&mut pipe)
        .take(MAX_OUTPUT_BYTES)
        .read_to_end(&mut kept)
        .await;
    let _ = tokio::io::copy(&mut pipe, &mut tokio::io::sink()).await;
    String::from_utf8_lossy(&kept).to_string()
}

/// A running program and everything it started. Dropping it kills them all.
struct ProcessGroup {
    /// `None` once the whole group is gone.
    child: Option<Child>,
    id: Option<Pid>,
    work_dir: WorkDir,
}

impl ProcessGroup {
    fn new(child: Child, work_dir: WorkDir) -> Self {
        let id = child
            .id()
            .and_then(|id| i32::try_from(id).ok())
            .and_then(Pid::from_raw);
        Self {
            child: Some(child),
            id,
            work_dir,
        }
    }

    /// Waits for the program itself, and returns whether it succeeded.
    async fn wait(&mut self) -> bool {
        match &mut self.child {
            Some(child) => child.wait().await.is_ok_and(|status| status.success()),
            None => false,
        }
    }

    /// Kills what is left of the group, and waits until it is gone.
    async fn stop(&mut self) {
        if let (Some(child), Some(id)) = (&mut self.child, self.id) {
            stop_group(child, id).await;
        }
        self.child = None;
    }
}

impl Drop for ProcessGroup {
    fn drop(&mut self) {
        let (Some(mut child), Some(id)) = (self.child.take(), self.id) else {
            return;
        };
        let _ = kill_process_group(id, Signal::KILL);
        // Dying processes can still hold or create files, so the directory must outlive them.
        let work_dir = self.work_dir.clone();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                stop_group(&mut child, id).await;
                drop(work_dir);
            });
        }
    }
}

async fn stop_group(child: &mut Child, id: Pid) {
    let deadline = Instant::now() + STOP_LIMIT;
    let _ = kill_process_group(id, Signal::KILL);
    let _ = tokio::time::timeout(STOP_LIMIT, child.wait()).await;
    loop {
        // As process 1 of a container, the server inherits helpers whose parent died, and has to
        // collect them. Elsewhere it has no such children, and the system does that.
        while let Ok(Some(_)) = reap(id) {}
        // Fails once no process is left in the group.
        if kill_process_group(id, Signal::KILL).is_err() || Instant::now() >= deadline {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn reap(group: Pid) -> rustix::io::Result<Option<(Pid, WaitStatus)>> {
    waitpgid(group, WaitOptions::NOHANG)
}

#[cfg(test)]
mod tests {
    use super::super::git_target::GitTarget;
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    /// A temporary root and an optional directory with fake programs, searched first.
    struct Fixture {
        tmp: TempDir,
        options: RunOptions,
    }

    impl Fixture {
        fn new() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            for dir in ["work", "bin"] {
                fs::create_dir(tmp.path().join(dir)).unwrap();
            }
            let mut path = tmp.path().join("bin").into_os_string();
            path.push(":");
            path.push(std::env::var_os("PATH").unwrap());
            let options = RunOptions {
                temp_root: tmp.path().join("work"),
                path: Some(path),
                ..RunOptions::default()
            };
            Self { tmp, options }
        }

        /// Adds a shell script to the search path. `$OUT` in it is a directory for its results.
        fn program(&self, name: &str, script: &str) {
            let source = self.tmp.path().join("script");
            let out = self.tmp.path().to_string_lossy().to_string();
            fs::write(
                &source,
                format!("#!/bin/sh\n{}\n", script.replace("$OUT", &out)),
            )
            .unwrap();
            // Copied by another process: this one never has the program open for writing, which
            // would make a run that starts at the same moment in another test fail.
            let status = std::process::Command::new("sh")
                .args(["-c", "cp \"$1\" \"$2\" && chmod 755 \"$2\"", "sh"])
                .arg(&source)
                .arg(self.tmp.path().join("bin").join(name))
                .status()
                .unwrap();
            assert!(status.success());
        }

        fn runner(&self, auth: &GitAuth) -> GitRunner {
            let work_dir = WorkDir::create(&self.options.temp_root).unwrap();
            let pin = match auth {
                GitAuth::Pat(_) => Pin::None,
                GitAuth::SshPrivateKey(_) => Pin::Ssh {
                    address: "192.0.2.7".parse().unwrap(),
                    known_hosts_name: "[git.invalid]:2222".to_string(),
                    trusted_keys: TrustedKeys::Confirmed(host_key("[git.invalid]:2222")),
                },
            };
            GitRunner::new(work_dir, auth, "ssh", &pin, self.options.clone()).unwrap()
        }

        fn output(&self, name: &str) -> String {
            fs::read_to_string(self.tmp.path().join(name)).unwrap_or_default()
        }

        async fn wait_for_pids(&self, count: usize) -> Vec<Pid> {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                let text = self.output("pids");
                if text.ends_with('\n') && text.lines().count() == count {
                    return text
                        .lines()
                        .map(|line| Pid::from_raw(line.trim().parse().unwrap()).unwrap())
                        .collect();
                }
                assert!(Instant::now() < deadline, "processes did not start: {text}");
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }

        /// Checks that the processes and all temporary files disappear.
        async fn assert_nothing_left(&self, pids: &[Pid]) {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let running = pids.iter().filter(|pid| is_running(**pid)).count();
                let files = fs::read_dir(&self.options.temp_root).unwrap().count();
                if running == 0 && files == 0 {
                    return;
                }
                assert!(
                    Instant::now() < deadline,
                    "{running} processes and {files} directories left"
                );
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
    }

    /// A killed process whose new parent never collects it stays listed as a zombie ("Z"). That
    /// depends on process 1 of the machine: the one in the container of the Nix checks does not.
    fn is_running(pid: Pid) -> bool {
        let stat = fs::read_to_string(format!("/proc/{}/stat", pid.as_raw_nonzero()));
        let zombie = stat.is_ok_and(|stat| {
            stat.rsplit_once(") ")
                .is_some_and(|(_, state)| state.starts_with('Z'))
        });
        !zombie && test_kill_process(pid).is_ok()
    }

    fn host_key(server: &str) -> HostKey {
        HostKey::parse(&format!(
            "{server} ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl"
        ))
        .unwrap()
    }

    fn checked(url: &str) -> CheckedTarget {
        CheckedTarget::new(
            GitTarget::parse(url).unwrap(),
            vec!["192.0.2.7:443".parse().unwrap()],
        )
    }

    fn token() -> GitAuth {
        GitAuth::Pat("ghp_secretTestToken".to_string())
    }

    /// A git that starts a helper, and hangs together with it.
    const HANGING_GIT: &str = "sleep 600 &\nprintf '%s\\n%s\\n' $$ $! > $OUT/pids\nwait";

    #[tokio::test]
    async fn the_time_limit_also_stops_helpers() {
        let mut f = Fixture::new();
        f.options.short_limit = Duration::from_secs(1);
        f.program("git", HANGING_GIT);
        let runner = f.runner(&token());
        let result = runner.git(runner.work_dir.path(), &["ls-remote"]).await;
        assert_eq!(result, Err(GitError::TimedOut));
        drop(runner);
        let pids = f.wait_for_pids(2).await;
        f.assert_nothing_left(&pids).await;
    }

    #[tokio::test]
    async fn a_helper_that_outlives_git_is_stopped() {
        let f = Fixture::new();
        f.program(
            "git",
            "sleep 600 > /dev/null 2>&1 &\necho $! > $OUT/pids\necho done",
        );
        let runner = f.runner(&token());
        let result = runner.git(runner.work_dir.path(), &["push"]).await;
        assert_eq!(result.as_deref(), Ok("done\n"));
        drop(runner);
        let pids = f.wait_for_pids(1).await;
        f.assert_nothing_left(&pids).await;
    }

    #[tokio::test]
    async fn cancelled_and_panicking_tasks_leave_nothing_behind() {
        for panics in [false, true] {
            let f = Fixture::new();
            f.program("git", HANGING_GIT);
            let runner = f.runner(&token());
            let (tx, rx) = tokio::sync::oneshot::channel::<()>();
            let task = tokio::spawn(async move {
                tokio::select! {
                    _ = runner.git(runner.work_dir.path(), &["push"]) => {}
                    _ = rx => panic!("the task panics while git runs"),
                }
            });
            let pids = f.wait_for_pids(2).await;
            if panics {
                tx.send(()).unwrap();
            } else {
                task.abort();
            }
            assert!(task.await.is_err());
            f.assert_nothing_left(&pids).await;
        }
    }

    /// Variable names in the output of `env`, without those the shell sets itself.
    fn variable_names(env: &str) -> BTreeSet<&str> {
        env.lines()
            .filter_map(|line| line.split_once('=').map(|(name, _)| name))
            .filter(|name| {
                !["PWD", "OLDPWD", "SHLVL", "_", "__CF_USER_TEXT_ENCODING"].contains(name)
                    && !INHERITED_VARIABLES.contains(name)
            })
            .collect()
    }

    #[tokio::test]
    async fn git_sees_nothing_of_the_servers_environment() {
        // Cargo sets this for the tests, so it stands for the variables of the server.
        assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());

        let f = Fixture::new();
        f.program("git", "env > $OUT/env\necho \"$@\" > $OUT/args");
        let runner = f.runner(&token());
        runner
            .git(runner.work_dir.path(), &["ls-remote", "--heads"])
            .await
            .unwrap();

        let env = f.output("env");
        let names: BTreeSet<_> = variable_names(&env)
            .into_iter()
            .filter(|name| {
                !name.starts_with("GIT_CONFIG_KEY_") && !name.starts_with("GIT_CONFIG_VALUE_")
            })
            .collect();
        let expected = [
            "GIT_ALLOW_PROTOCOL",
            "GIT_CONFIG_COUNT",
            "GIT_CONFIG_GLOBAL",
            "GIT_CONFIG_NOSYSTEM",
            "GIT_TERMINAL_PROMPT",
            "HOME",
            "LC_ALL",
            "PATH",
            "TMPDIR",
            "XDG_CONFIG_HOME",
        ];
        assert_eq!(names, BTreeSet::from(expected));
        assert_eq!(f.output("args"), "ls-remote --heads\n");
    }

    #[tokio::test]
    async fn git_uses_only_the_given_configuration() {
        let f = Fixture::new();
        let runner = f.runner(&token());
        let list = runner
            .git(
                runner.work_dir.path(),
                &["config", "--list", "--show-origin"],
            )
            .await
            .unwrap();
        assert!(!list.is_empty());
        for line in list.lines() {
            assert!(line.starts_with("command line:"), "{line}");
        }
        assert!(list.contains("http.followredirects=false"), "{list}");
    }

    /// Every file below `dir` with its content.
    fn snapshot(dir: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                snapshot(&path, files);
            } else {
                files.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }

    /// Runs the tests that use git again, in a process started as if by a hook of `repo`.
    #[test]
    fn an_inherited_git_dir_leaves_a_repository_unchanged() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path();
        test_git(repo, &["init"]);
        test_git(repo, &["commit", "--allow-empty", "-m", "first"]);
        fs::write(repo.join("file"), "x").unwrap();
        test_git(repo, &["add", "file"]);
        let git_dir = repo.join(".git");
        let mut before = BTreeMap::new();
        snapshot(repo, &mut before);

        // Git refuses some commands when GIT_WORK_TREE is set, so also try without it.
        for with_work_tree in [false, true] {
            let mut command = std::process::Command::new(std::env::current_exe().unwrap());
            command
                .args(["git_publisher::tests", "hooks_do_not_run"])
                .env("GIT_DIR", &git_dir)
                .env("GIT_INDEX_FILE", git_dir.join("index"));
            if with_work_tree {
                command.env("GIT_WORK_TREE", repo);
            }
            let output = command.output().unwrap();
            let mut after = BTreeMap::new();
            snapshot(repo, &mut after);
            let changed: Vec<_> = before
                .keys()
                .chain(after.keys())
                .filter(|path| before.get(*path) != after.get(*path))
                .collect();
            assert!(changed.is_empty(), "{changed:?}");
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success(), "{stdout}");
            assert!(!stdout.contains(" 0 passed"), "{stdout}");
        }
    }

    #[tokio::test]
    async fn hooks_do_not_run() {
        let f = Fixture::new();
        let runner = f.runner(&token());
        let repo = f.tmp.path();
        runner.git(repo, &["init"]).await.unwrap();
        f.program("pre-commit", "touch $OUT/hook-ran");
        fs::create_dir_all(repo.join(".git/hooks")).unwrap();
        fs::copy(
            repo.join("bin/pre-commit"),
            repo.join(".git/hooks/pre-commit"),
        )
        .unwrap();
        for (key, value) in [("user.name", "t"), ("user.email", "t@localhost")] {
            runner.git(repo, &["config", key, value]).await.unwrap();
        }
        runner
            .git(repo, &["commit", "--allow-empty", "-m", "test"])
            .await
            .unwrap();
        assert!(!repo.join("hook-ran").exists());
    }

    #[tokio::test]
    async fn ssh_is_isolated_and_stopped_with_git() {
        let mut f = Fixture::new();
        // Git starts it through a shell, so this checks the quoting and the whole process tree.
        f.program(
            "ssh",
            "env > $OUT/env\nfor a in \"$@\"; do echo \"$a\"; done > $OUT/args\n\
             cat \"$4\" > $OUT/key\ncat \"$(dirname \"$4\")/known_hosts\" > $OUT/known_hosts\necho $$ > $OUT/pids\nexec sleep 600",
        );
        f.options.short_limit = Duration::from_secs(3);
        let runner = f.runner(&GitAuth::SshPrivateKey("PRIVATE KEY".to_string()));
        let work_dir = runner.work_dir.path().display().to_string();
        let result = runner
            .git(
                runner.work_dir.path(),
                &["ls-remote", "--", "git@git.invalid:user/site.git"],
            )
            .await;
        assert_eq!(result, Err(GitError::TimedOut));
        drop(runner);
        let pids = f.wait_for_pids(1).await;
        f.assert_nothing_left(&pids).await;

        assert_eq!(f.output("key"), "PRIVATE KEY\n");
        assert_eq!(
            f.output("known_hosts"),
            format!("{}\n", host_key("[git.invalid]:2222"))
        );
        let args = f.output("args");
        let args: Vec<_> = args.lines().collect();
        assert_eq!(args[..3], ["-F", "/dev/null", "-i"]);
        assert_eq!(args[3], format!("{work_dir}/deploy_key"));
        let known_hosts = format!("UserKnownHostsFile=\"{work_dir}/known_hosts\"");
        for option in [
            "IdentitiesOnly=yes",
            "IdentityAgent=none",
            &known_hosts,
            // Connects to the checked address, and checks the key under the name
            "HostName=192.0.2.7",
            "HostKeyAlias=[git.invalid]:2222",
            "StrictHostKeyChecking=yes",
            "GlobalKnownHostsFile=/dev/null",
            "UpdateHostKeys=no",
        ] {
            assert!(args.contains(&option), "{option}: {args:?}");
        }
        let env = f.output("env");
        for name in variable_names(&env) {
            assert!(
                !name.starts_with("CARGO") && !name.starts_with("SSH_"),
                "{name}"
            );
        }
    }

    #[tokio::test]
    async fn a_refused_host_key_says_what_to_do() {
        let f = Fixture::new();
        f.program("git", "echo 'Host key verification failed.' >&2\nexit 128");
        let ssh = GitAuth::SshPrivateKey("KEY".to_string());
        for (url, auth, expected) in [
            ("git@git.invalid:a", &ssh, GitError::HostKeyChanged),
            ("git@github.com:a", &ssh, GitError::NotGitHub),
        ] {
            let work_dir = WorkDir::create(&f.options.temp_root).unwrap();
            let key = host_key("git.invalid");
            let options = f.options.clone();
            let runner = GitRunner::connect(work_dir, auth, &checked(url), Some(&key), options)
                .await
                .unwrap();
            let result = runner.git(f.tmp.path(), &["ls-remote"]).await;
            assert_eq!(result, Err(expected), "{url}");
        }
        // Certificates of https servers are another matter
        let result = f.runner(&token()).git(f.tmp.path(), &["push"]).await;
        assert_eq!(result, Err(GitError::UntrustedServer));
    }

    #[tokio::test]
    async fn a_host_key_is_fetched_without_a_login() {
        let f = Fixture::new();
        // Like ssh, it reports the refused login after it has stored the key
        let script = |line: &str| {
            format!(
                "for a in \"$@\"; do echo \"$a\"; done > $OUT/args\n\
                 [ -z '{line}' ] || echo '{line}' > known_hosts\n\
                 echo 'me@h: Permission denied (publickey).' >&2\nexit 255"
            )
        };
        let remote = checked("ssh://me@git.invalid:2222/a");
        let key = host_key("[git.invalid]:2222");
        f.program("ssh", &script(&key.to_string()));
        assert_eq!(fetch_host_key(&remote, &f.options).await, Ok(key));
        let args = f.output("args");
        let args: Vec<_> = args.lines().collect();
        assert_eq!(
            args[..7],
            ["-F", "/dev/null", "-T", "-p", "2222", "-l", "me"]
        );
        assert!(!args.contains(&"-i"), "{args:?}");
        for option in [
            "PreferredAuthentications=none",
            "IdentityAgent=none",
            "GlobalKnownHostsFile=/dev/null",
            "HostName=192.0.2.7",
            "HostKeyAlias=[git.invalid]:2222",
        ] {
            assert!(args.contains(&option), "{option}: {args:?}");
        }

        for line in [String::new(), host_key("other.invalid").to_string()] {
            f.program("ssh", &script(&line));
            let result = fetch_host_key(&remote, &f.options).await;
            assert_eq!(result, Err(GitError::AccessDenied.into()), "{line}");
        }
        f.assert_nothing_left(&[]).await;
    }

    #[test]
    fn http_exports_need_a_git_that_can_use_the_checked_address() {
        for (version, enough) in [
            ("git version 2.37.0\n", true),
            ("git version 2.54.0 (Apple Git-157)\n", true),
            ("git version 2.47.3\n", true),
            ("git version 2.38.1.windows.1\n", true),
            ("git version 2.45.GIT\n", true),
            ("git version 3.0.0\n", true),
            ("git version 2.36.9\n", false),
            ("git version 1.99.0\n", false),
            ("git version 2\n", false),
            ("", false),
        ] {
            assert_eq!(can_pin_http(version), enough, "{version}");
        }
    }

    #[tokio::test]
    async fn an_old_git_is_refused_for_http_but_not_for_ssh() {
        let f = Fixture::new();
        f.program("git", "echo 'git version 2.36.1'");
        for (url, auth, refused) in [
            ("https://git.invalid/a", token(), true),
            ("http://git.invalid/a", token(), true),
            (
                "git@git.invalid:a",
                GitAuth::SshPrivateKey("KEY".to_string()),
                false,
            ),
        ] {
            let remote = checked(url);
            let key = host_key("git.invalid");
            let work_dir = WorkDir::create(&f.options.temp_root).unwrap();
            let result =
                GitRunner::connect(work_dir, &auth, &remote, Some(&key), f.options.clone()).await;
            let expected = refused.then(|| GitError::TooOld.to_string());
            assert_eq!(result.err().map(|e| e.to_string()), expected, "{url}");
        }
    }

    #[tokio::test]
    async fn a_missing_program_has_a_clear_message() {
        let mut f = Fixture::new();
        f.options.path = Some(f.tmp.path().join("bin").into_os_string());
        let work_dir = WorkDir::create(&f.options.temp_root).unwrap();
        let err = run_ssh_keygen(&work_dir, &[], &f.options).await;
        assert_eq!(err, Err(GitError::NotStarted("ssh-keygen")));
    }

    #[test]
    fn failures_are_recognised_without_quoting_the_server() {
        for (stderr, expected) in [
            (
                "fatal: unable to access 'https://h/x/': The requested URL returned error: 301",
                GitError::Redirected,
            ),
            (
                "remote: Permission to a/b.git denied to c.\nfatal: unable to access 'https://h/a/b.git/': The requested URL returned error: 403",
                GitError::AccessDenied,
            ),
            (
                "remote: Repository not found.\nfatal: repository 'https://h/a/b.git/' not found",
                GitError::NotFound,
            ),
            (
                "git@h: Permission denied (publickey).\nfatal: Could not read from remote repository.",
                GitError::AccessDenied,
            ),
            ("ERROR: Repository not found.", GitError::NotFound),
            (
                "ssh: Could not resolve hostname h: Name or service not known",
                GitError::Unreachable,
            ),
            ("Host key verification failed.", GitError::UntrustedServer),
            (
                " ! [remote rejected] HEAD -> gh-pages (protected branch)",
                GitError::PushRejected,
            ),
            ("remote: certificate\nfatal: other", GitError::Failed("git")),
            (
                "fatal: unable to access 'https://h/a/b.git/': SSL certificate problem: self-signed certificate",
                GitError::UntrustedServer,
            ),
            (
                "fatal: unable to access 'https://h/a/b.git/': server certificate verification failed. CAfile: none CRLfile: none",
                GitError::UntrustedServer,
            ),
            // Names chosen by the user, in the address and outside of it
            (
                "fatal: could not read Username for 'https://ssl.h': terminal prompts disabled",
                GitError::AccessDenied,
            ),
            (
                "fatal: unable to access 'https://ssl.h/a/my-certificates.git/': The requested URL returned error: 401",
                GitError::AccessDenied,
            ),
            (
                "fatal: Authentication failed for 'https://ssl.h/a/my-certificates.git/'",
                GitError::AccessDenied,
            ),
            (
                "fatal: repository 'https://ssl.h/a/my-certificates.git/' not found",
                GitError::NotFound,
            ),
            (
                "fatal: unable to access 'https://ssl.h/a/my-certificates.git/': Failed to connect to ssl.h port 443 after 0 ms: Couldn't connect to server",
                GitError::Unreachable,
            ),
            (
                "ssh: connect to host certificate.ssl.h port 22: Connection refused",
                GitError::Unreachable,
            ),
            (
                "fatal: unable to access 'https://h/a/ssl certificate problem/': The requested URL returned error: 500",
                GitError::Failed("git"),
            ),
            (
                "To https://h/a/ssl.git\n ! [rejected] HEAD -> certificate (fetch first)\nerror: failed to push some refs to 'https://h/a/ssl.git'",
                GitError::PushRejected,
            ),
        ] {
            assert_eq!(GitError::from_output("git", stderr), expected, "{stderr}");
        }
    }

    #[test]
    fn removes_only_directories_of_stopped_servers() {
        let tmp = tempfile::tempdir().unwrap();
        let own = std::process::id();
        let parent = rustix::process::getppid().unwrap();
        let removed = [
            format!("{WORK_DIR_PREFIX}{own}-a"),
            // Above the highest possible process ID
            format!("{WORK_DIR_PREFIX}{}-b", i32::MAX),
        ];
        let kept = [
            format!("{WORK_DIR_PREFIX}{parent}-c"),
            format!("{WORK_DIR_PREFIX}other"),
            "unrelated".to_string(),
        ];
        for name in removed.iter().chain(&kept) {
            fs::create_dir(tmp.path().join(name)).unwrap();
            fs::write(tmp.path().join(name).join("deploy_key"), "x").unwrap();
        }
        remove_stale_work_dirs(tmp.path());
        for name in &removed {
            assert!(!tmp.path().join(name).exists(), "{name}");
        }
        for name in &kept {
            assert!(tmp.path().join(name).join("deploy_key").exists(), "{name}");
        }
    }
}
