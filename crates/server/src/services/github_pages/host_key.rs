//! The keys by which SSH servers prove their identity.
//!
//! GitHub's keys are part of this program. The key of any other server is confirmed by the user
//! who set up the export, and stored together with the name and the port of the server.

use std::fmt;

use base64::engine::general_purpose::{STANDARD as BASE64, STANDARD_NO_PAD as BASE64_NO_PAD};
use base64::Engine;
use ring::digest::{digest, SHA256};
use url::Host;

use super::git_target::GitTarget;

/// From <https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/githubs-ssh-key-fingerprints>,
/// compared with `ssh_keys` of <https://api.github.com/meta> on 2026-12-23.
const GITHUB_KEYS: [(&str, &str); 3] = [
    (
        "ssh-ed25519",
        "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl",
    ),
    (
        "ecdsa-sha2-nistp256",
        "AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBEmKSENjQEezOmxkZMy7opKgwFB9nkt5YRrYMjNuG5N87uRgg6CLrbo5wAdT/y6v0mKV0U2w0WZ2YB/++Tpockg=",
    ),
    (
        "ssh-rsa",
        "AAAAB3NzaC1yc2EAAAADAQABAAABgQCj7ndNxQowgcQnjshcLrqPEiiphnt+VTTvDP6mHBL9j1aNUkY4Ue1gvwnGLVlOhGeYrnZaMgRK6+PKCUXaDbC7qtbW8gIkhL7aGCsOr/C56SJMy/BCZfxd1nWzAOxSDPgVsmerOBYfNqltV9/hWCqBywINIR+5dIg6JTJ72pcEpEjcYgXkE2YEFXV1JHnsKgbLWNlhScqb2UmyRkQyytRLtL+38TGxkxCflmO+5Z8CSSNY7GidjMIZ7Q4zMjA2n1nGrlTDkzwDCsw+wqFPGQA179cnfGWOWRVruj16z6XyvxvjJwbz0wQZ75XK5tKSb7FNyeIEs4TT4jk+S4dhPeAUC5y+bDYirYgM4GC7uEnztnZyaVWQ7B381AK4Qdrwt51ZqExKbQpTUNn+EjqoTwvqNj4kqx5QUCI0ThS/YkOxJCXmPUWZbhjpCg56i+2aB6CmK2JGhn57K5mj0MNdBXA4/WnwH6XoPWJzK5Nyu2zB3nAZp+S5hpQs+p1vN1/wsjk=",
    ),
];

/// The key of one server. Its text form is a line of a `known_hosts` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostKey {
    /// The name in `known_hosts`, which includes an unusual port
    server: String,
    algorithm: String,
    blob: Vec<u8>,
}

impl HostKey {
    /// Reads a line `server algorithm key`. Everything else that `known_hosts` allows, such as
    /// markers, patterns and hashed names, is refused.
    pub fn parse(line: &str) -> Option<Self> {
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        let [server, algorithm, key] = fields[..] else {
            return None;
        };
        if server.starts_with(['@', '|', '#', '!']) || server.contains(['*', '?', ',']) {
            return None;
        }
        let blob = BASE64.decode(key).ok()?;
        // A key starts with the length and the name of its algorithm
        let (length, rest) = blob.split_first_chunk::<4>()?;
        let length = usize::try_from(u32::from_be_bytes(*length)).ok()?;
        if rest.len() <= length || &rest[..length] != algorithm.as_bytes() {
            return None;
        }
        Some(Self {
            server: server.to_string(),
            algorithm: algorithm.to_string(),
            blob,
        })
    }

    pub fn server(&self) -> &str {
        &self.server
    }

    pub fn algorithm(&self) -> &str {
        &self.algorithm
    }

    /// The fingerprint in the form that ssh and git hosts show.
    pub fn fingerprint(&self) -> String {
        let hash = digest(&SHA256, &self.blob);
        format!("SHA256:{}", BASE64_NO_PAD.encode(hash))
    }
}

impl fmt::Display for HostKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let key = BASE64.encode(&self.blob);
        write!(f, "{} {} {key}", self.server, self.algorithm)
    }
}

/// Which keys the server of an export may have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustedKeys {
    /// GitHub's published keys. Users cannot confirm another one.
    GitHub,
    Confirmed(HostKey),
}

impl TrustedKeys {
    /// Returns `None` if the user has to confirm the key of the server first. `confirmed` counts
    /// only for the server and the port that it was confirmed for.
    pub fn find(target: &GitTarget, confirmed: Option<&HostKey>) -> Option<Self> {
        if is_github(target) {
            return Some(Self::GitHub);
        }
        confirmed
            .filter(|key| key.server == target.known_hosts_name())
            .map(|key| Self::Confirmed(key.clone()))
    }

    /// The content of a `known_hosts` file that lists only the server `name`.
    pub fn known_hosts(&self, name: &str) -> String {
        match self {
            Self::GitHub => GITHUB_KEYS
                .iter()
                .map(|(algorithm, key)| format!("{name} {algorithm} {key}\n"))
                .collect(),
            Self::Confirmed(key) => format!("{key}\n"),
        }
    }
}

/// `ssh.github.com` is GitHub's server for SSH on port 443.
pub fn is_github(target: &GitTarget) -> bool {
    matches!(target.host(), Host::Domain(name) if name == "github.com" || name == "ssh.github.com")
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";

    fn target(url: &str) -> GitTarget {
        GitTarget::parse(url).unwrap()
    }

    /// The fingerprints are on the same page of GitHub's documentation as the keys.
    #[test]
    fn github_keys_have_the_published_fingerprints() {
        let known_hosts = TrustedKeys::GitHub.known_hosts("github.com");
        let fingerprints: Vec<_> = known_hosts
            .lines()
            .map(|line| HostKey::parse(line).unwrap().fingerprint())
            .collect();
        assert_eq!(
            fingerprints,
            [
                "SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU",
                "SHA256:p2QAMXNIC1TJYWeIOttrVc98/R1BUFWu3/LiyKgUfQM",
                "SHA256:uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s",
            ]
        );
    }

    #[test]
    fn a_key_has_one_text_form() {
        let line = format!("[git.lan]:2222 ssh-ed25519 {KEY}");
        let key = HostKey::parse(&format!("  {line}\n")).unwrap();
        assert_eq!(key.to_string(), line);
        assert_eq!(key.server(), "[git.lan]:2222");
        assert_eq!(key.algorithm(), "ssh-ed25519");
    }

    #[test]
    fn other_lines_are_not_keys() {
        for line in [
            String::new(),
            format!("ssh-ed25519 {KEY}"),
            format!("git.lan ssh-ed25519 {KEY} comment"),
            format!("git.lan ssh-ed25519 {KEY}\nevil.lan ssh-ed25519 {KEY}"),
            format!("@cert-authority git.lan ssh-ed25519 {KEY}"),
            format!("@revoked ssh-ed25519 {KEY}"),
            format!("* ssh-ed25519 {KEY}"),
            format!("git.lan,evil.lan ssh-ed25519 {KEY}"),
            format!("|1|abc|def ssh-ed25519 {KEY}"),
            format!("git.lan ssh-rsa {KEY}"),
            "git.lan ssh-ed25519 !!!".to_string(),
            "git.lan ssh-ed25519 AAAA".to_string(),
            "git.lan ssh-ed25519 AAAAC3NzaC1lZDI1NTE5".to_string(),
            "git.lan ssh-ed25519 /////3NzaC1lZDI1NTE5".to_string(),
        ] {
            assert_eq!(HostKey::parse(&line), None, "{line}");
        }
    }

    #[test]
    fn a_confirmed_key_counts_only_for_its_server_and_port() {
        let key = HostKey::parse(&format!("git.lan ssh-ed25519 {KEY}")).unwrap();
        for (url, trusted) in [
            ("git@git.lan:a/b", true),
            ("ssh://me@git.lan/other", true),
            ("ssh://git@git.lan:2222/a", false),
            ("git@other.lan:a/b", false),
        ] {
            let found = TrustedKeys::find(&target(url), Some(&key));
            assert_eq!(found.is_some(), trusted, "{url}");
        }
        assert_eq!(TrustedKeys::find(&target("git@git.lan:a"), None), None);
    }

    #[test]
    fn a_confirmed_key_never_replaces_the_keys_of_github() {
        for (url, name) in [
            ("git@GitHub.com:a/b", "github.com"),
            ("ssh://git@ssh.github.com:443/a/b", "[ssh.github.com]:443"),
        ] {
            let key = HostKey::parse(&format!("{name} ssh-ed25519 {KEY}")).unwrap();
            for confirmed in [None, Some(&key)] {
                let found = TrustedKeys::find(&target(url), confirmed);
                assert_eq!(found, Some(TrustedKeys::GitHub), "{url}");
            }
        }
        for url in ["git@github.com.evil.test:a", "git@gist.github.com:a"] {
            assert_eq!(TrustedKeys::find(&target(url), None), None, "{url}");
        }
    }
}
