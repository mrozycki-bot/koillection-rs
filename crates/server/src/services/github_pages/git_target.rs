//! The address of a repository: strict parsing, and the check of the server it names.
//!
//! git, curl and ssh each read an address in their own way. To make sure that they all contact the
//! host that was checked, they only get an address that was put together again from its parts.

use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use tokio::net::TcpStream;
use url::Host;

use super::git_runner::GitError;
use super::git_server_rules::GitServerRules;
use crate::services::ssrf::{parse_host, resolve_checked};

/// Limit for looking up the name of a server.
const LOOKUP_LIMIT: Duration = Duration::from_secs(10);

/// Limit for trying one address of a server that has several.
const CONNECT_LIMIT: Duration = Duration::from_secs(5);

const UNSUPPORTED: &str = "Repository URL must start with https://, ssh://, or git@ (e.g. https://github.com/user/repo.git or git@github.com:user/repo.git)";

/// Deliberately the same for unknown names, names that point to a local address, and names whose
/// lookup takes too long: users must not learn which local servers exist.
const NOT_USABLE: &str = "This git server cannot be used. Either it was not found, or it is a local server that an admin has not allowed for exports. Check the address, or ask an admin to allow the server in the configuration.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Http,
    Https,
    Ssh,
}

/// A parsed repository address. Its text form is the one to pass to git.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitTarget {
    protocol: Protocol,
    /// Only for ssh
    user: Option<String>,
    host: Host,
    port: u16,
    path: String,
    /// Written as `git@host:path`, where the path starts in the home directory
    short_form: bool,
}

impl GitTarget {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err("Repository URL is required".to_string());
        }
        if raw.starts_with('-') {
            return Err("Repository URL must not start with '-'".to_string());
        }
        if raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
        {
            return Err("Repository URL contains invalid characters".to_string());
        }

        let (protocol, rest) = if let Some(rest) = raw.strip_prefix("https://") {
            (Protocol::Https, rest)
        } else if let Some(rest) = raw.strip_prefix("http://") {
            (Protocol::Http, rest)
        } else if let Some(rest) = raw.strip_prefix("ssh://") {
            (Protocol::Ssh, rest)
        } else if let Some(rest) = raw.strip_prefix("git@") {
            return Self::parse_short_form(rest);
        } else {
            return Err(UNSUPPORTED.to_string());
        };

        if rest.contains(['?', '#']) {
            return Err("Repository URL must not contain '?' or '#'".to_string());
        }
        let (authority, path) = match rest.find('/') {
            Some(slash) => rest.split_at(slash),
            None => (rest, ""),
        };
        if path.trim_matches('/').is_empty() {
            return Err("Repository URL has no path to a repository".to_string());
        }
        let (user, server) = match authority.rsplit_once('@') {
            Some((user, server)) => (Some(user), server),
            None => (None, authority),
        };
        if let Some(user) = user {
            if user.contains(':') {
                return Err("Repository URL must not contain a password. Enter the access token in its own field.".to_string());
            }
            if !is_plain_user(user) {
                return Err("Repository URL has an invalid user name".to_string());
            }
        }
        let (host, port) = split_host_port(server).ok_or_else(invalid_host)?;
        let port = match port {
            Some(port) => {
                parse_port(port).ok_or_else(|| "Repository URL has an invalid port".to_string())?
            }
            None => protocol.default_port(),
        };
        Ok(Self {
            protocol,
            // Access tokens are sent with a fixed user name
            user: user
                .filter(|_| protocol == Protocol::Ssh)
                .map(str::to_string),
            host: parse_plain_host(host).ok_or_else(invalid_host)?,
            port,
            path: path.to_string(),
            short_form: false,
        })
    }

    /// Parses what follows `git@` in `git@host:path`.
    fn parse_short_form(rest: &str) -> Result<Self, String> {
        let end = match rest.strip_prefix('[') {
            Some(_) => rest.find(']').map(|bracket| bracket + 1),
            None => rest.find(':'),
        };
        let (host, path) = end
            .map(|end| rest.split_at(end))
            .and_then(|(host, path)| Some((host, path.strip_prefix(':')?)))
            .ok_or_else(|| UNSUPPORTED.to_string())?;
        // Git gives these a special meaning
        if path.trim_matches('/').is_empty() || path.starts_with(['-', ':']) || path.contains("://")
        {
            return Err("Repository URL has no valid path to a repository".to_string());
        }
        Ok(Self {
            protocol: Protocol::Ssh,
            user: Some("git".to_string()),
            host: parse_plain_host(host).ok_or_else(invalid_host)?,
            port: Protocol::Ssh.default_port(),
            path: path.to_string(),
            short_form: true,
        })
    }

    pub fn protocol(&self) -> Protocol {
        self.protocol
    }

    pub fn host(&self) -> &Host {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The user name to ask an SSH server for its key with.
    pub fn ssh_user(&self) -> &str {
        self.user.as_deref().unwrap_or("git")
    }

    /// The name under which `known_hosts` lists the server.
    pub fn known_hosts_name(&self) -> String {
        let host = match &self.host {
            Host::Ipv6(ip) => ip.to_string(),
            host => host.to_string(),
        };
        match self.port {
            22 => host,
            port => format!("[{host}]:{port}"),
        }
    }

    /// Checks the server against the rules of the admin, and finds the addresses to connect to.
    pub async fn check(self, rules: &GitServerRules) -> Result<CheckedTarget, String> {
        rules.check_name(&self)?;
        let lookup = resolve_checked(&self.host, self.port, |ip| rules.allows(&self, ip));
        match tokio::time::timeout(LOOKUP_LIMIT, lookup).await {
            Ok(Ok(addresses)) => Ok(CheckedTarget {
                target: self,
                addresses,
            }),
            Ok(Err(_)) | Err(_) => Err(NOT_USABLE.to_string()),
        }
    }
}

impl Protocol {
    fn default_port(self) -> u16 {
        match self {
            Self::Http => 80,
            Self::Https => 443,
            Self::Ssh => 22,
        }
    }

    /// The name in addresses and in `GIT_ALLOW_PROTOCOL`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
            Self::Ssh => "ssh",
        }
    }
}

impl fmt::Display for GitTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { host, path, .. } = self;
        if self.short_form {
            return write!(f, "git@{host}:{path}");
        }
        write!(f, "{}://", self.protocol.name())?;
        if let Some(user) = &self.user {
            write!(f, "{user}@")?;
        }
        write!(f, "{host}")?;
        if self.port != self.protocol.default_port() {
            write!(f, ":{}", self.port)?;
        }
        write!(f, "{path}")
    }
}

/// Splits `host:port`. An IPv6 address must be in brackets, which stay part of the host.
pub(super) fn split_host_port(text: &str) -> Option<(&str, Option<&str>)> {
    let end = match text.strip_prefix('[') {
        Some(_) => text.find(']')? + 1,
        None => text.find(':').unwrap_or(text.len()),
    };
    let (host, rest) = text.split_at(end);
    match rest.strip_prefix(':') {
        Some(port) => Some((host, Some(port))),
        None => rest.is_empty().then_some((host, None)),
    }
}

/// Unlike [`str::parse`], this does not accept a sign.
pub(super) fn parse_port(text: &str) -> Option<u16> {
    text.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| text.parse().ok())
        .flatten()
        .filter(|port| *port != 0)
}

fn invalid_host() -> String {
    "Repository URL has an invalid host".to_string()
}

/// Like [`parse_host`], but only for hosts that git, curl and ssh all read in the same way.
pub(super) fn parse_plain_host(raw: &str) -> Option<Host> {
    // Hosts of URLs may be percent-encoded, but git and ssh do not agree on decoding them
    if raw.contains('%') {
        return None;
    }
    parse_host(raw).filter(|host| match host {
        Host::Domain(name) => is_plain_name(name),
        _ => true,
    })
}

/// Whether `name` consists only of characters that host names have. [`parse_host`] lets others
/// through that mean something to git, curl or ssh, such as `*`, `,` and `$`.
fn is_plain_name(name: &str) -> bool {
    name.len() <= 253
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

fn is_plain_user(user: &str) -> bool {
    !user.is_empty()
        && !user.starts_with('-')
        && user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
}

/// A repository on a server that may be used, with the addresses that were checked. Git and ssh
/// must connect to these and not look the name up again, as it can point elsewhere by then.
#[derive(Debug, Clone)]
pub struct CheckedTarget {
    target: GitTarget,
    addresses: Vec<SocketAddr>,
}

impl CheckedTarget {
    #[cfg(test)]
    pub fn new(target: GitTarget, addresses: Vec<SocketAddr>) -> Self {
        Self { target, addresses }
    }

    pub fn target(&self) -> &GitTarget {
        &self.target
    }

    /// The value of git's `http.curloptResolve`, or `None` if the host is an address itself.
    /// Certificates are still checked against the name.
    pub fn curl_resolve(&self) -> Option<String> {
        let Host::Domain(name) = &self.target.host else {
            return None;
        };
        let addresses: Vec<_> = self
            .addresses
            .iter()
            .map(|address| match address.ip() {
                IpAddr::V4(ip) => ip.to_string(),
                IpAddr::V6(ip) => format!("[{ip}]"),
            })
            .collect();
        Some(format!(
            "{name}:{}:{}",
            self.target.port,
            addresses.join(",")
        ))
    }

    /// The address for ssh, which takes only one: the first that accepts a connection.
    pub async fn ssh_address(&self) -> Result<IpAddr, GitError> {
        if let [only] = self.addresses[..] {
            return Ok(only.ip());
        }
        for address in &self.addresses {
            let attempt = tokio::time::timeout(CONNECT_LIMIT, TcpStream::connect(address)).await;
            if matches!(attempt, Ok(Ok(_))) {
                return Ok(address.ip());
            }
        }
        Err(GitError::Unreachable)
    }

    /// See [`GitTarget::known_hosts_name`].
    pub fn known_hosts_name(&self) -> String {
        self.target.known_hosts_name()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koillection_shared::{GitExportServersDto, LocalGitServers};

    fn target(url: &str) -> GitTarget {
        GitTarget::parse(url).unwrap_or_else(|e| panic!("{url}: {e}"))
    }

    fn checked(url: &str, addresses: &[&str]) -> CheckedTarget {
        CheckedTarget::new(
            target(url),
            addresses.iter().map(|a| a.parse().unwrap()).collect(),
        )
    }

    #[test]
    fn addresses_are_put_together_again_in_one_form() {
        for (raw, url, port) in [
            (
                "https://github.com/a/b.git",
                "https://github.com/a/b.git",
                443,
            ),
            (" https://GitHub.COM./a/b ", "https://github.com/a/b", 443),
            ("https://github.com:443/a/b", "https://github.com/a/b", 443),
            (
                "https://me@bitbucket.org/a/b",
                "https://bitbucket.org/a/b",
                443,
            ),
            ("https://h/a@b:c/d.git", "https://h/a@b:c/d.git", 443),
            ("http://nas.lan:3000/a/b", "http://nas.lan:3000/a/b", 3000),
            ("http://[FD00::5]:81/a", "http://[fd00::5]:81/a", 81),
            (
                "https://bücher.example/a",
                "https://xn--bcher-kva.example/a",
                443,
            ),
            ("ssh://git@h/a/b", "ssh://git@h/a/b", 22),
            ("ssh://h:2222/~me/b", "ssh://h:2222/~me/b", 2222),
            (
                "ssh://git@[fd00::5]:443/a",
                "ssh://git@[fd00::5]:443/a",
                443,
            ),
            ("git@GitHub.com:a/b.git", "git@github.com:a/b.git", 22),
            ("git@h:/srv/b.git", "git@h:/srv/b.git", 22),
            ("git@h:2222/b.git", "git@h:2222/b.git", 22),
            ("git@[fd00::5]:a/b", "git@[fd00::5]:a/b", 22),
        ] {
            let target = target(raw);
            assert_eq!(target.to_string(), url);
            assert_eq!(target.port(), port, "{raw}");
            assert_eq!(GitTarget::parse(url).unwrap(), target);
        }
    }

    #[test]
    fn unusual_forms_of_an_ip_address_are_recognised() {
        for (host, ip) in [
            ("127.1", "127.0.0.1"),
            ("0x7f.0.0.1", "127.0.0.1"),
            ("0177.0.0.1", "127.0.0.1"),
            ("2130706433", "127.0.0.1"),
            ("127.0.0.1.", "127.0.0.1"),
            ("１２７.0.0.1", "127.0.0.1"),
            ("127。0。0。1", "127.0.0.1"),
            ("0", "0.0.0.0"),
            ("[::ffff:127.0.0.1]", "::ffff:127.0.0.1"),
            ("[0:0::1]", "::1"),
        ] {
            let ip: IpAddr = ip.parse().unwrap();
            let expected: Host = match ip {
                IpAddr::V4(ip) => Host::Ipv4(ip),
                IpAddr::V6(ip) => Host::Ipv6(ip),
            };
            for url in [
                format!("https://{host}/a"),
                format!("ssh://git@{host}/a"),
                format!("git@{host}:a"),
            ] {
                assert_eq!(target(&url).host(), &expected, "{url}");
            }
        }
    }

    #[test]
    fn dubious_addresses_are_refused() {
        for (url, message) in [
            ("", "is required"),
            ("  ", "is required"),
            ("-u/evil", "must not start with '-'"),
            ("/local/path", "must start with"),
            ("file:///srv/repo", "must start with"),
            ("git://h/a", "must start with"),
            ("ext::sh -c id", "invalid characters"),
            ("HTTPS://h/a", "must start with"),
            ("me@h:a/b", "must start with"),
            ("git@h/a/b", "must start with"),
            ("git@h", "must start with"),
            ("https://h/a b", "invalid characters"),
            ("https://h/a\nb", "invalid characters"),
            ("https://h\\@evil.test/a", "invalid characters"),
            ("https://me:secret@h/a", "must not contain a password"),
            ("https://me:@h/a", "must not contain a password"),
            ("ssh://git:secret@h/a", "must not contain a password"),
            ("https://@h/a", "invalid user name"),
            ("ssh://-oProxyCommand=id@h/a", "invalid user name"),
            ("https://a@b@h/a", "invalid user name"),
            ("https://h/a?x=1", "'?' or '#'"),
            ("https://h/a#x", "'?' or '#'"),
            ("https://h?@evil.test/a", "'?' or '#'"),
            ("https://h", "no path"),
            ("https://h/", "no path"),
            ("ssh://git@h//", "no path"),
            ("git@h:", "no valid path"),
            ("git@h:-x", "no valid path"),
            ("git@h::x", "no valid path"),
            ("git@h:x://y", "no valid path"),
            ("https:///a", "invalid host"),
            ("https://-h/a", "invalid host"),
            ("ssh://-oProxyCommand=id/a", "invalid host"),
            ("git@-oProxyCommand=id:a", "invalid host"),
            ("https://a.-b/a", "invalid host"),
            ("https://a..b/a", "invalid host"),
            ("https://%6c%6fcalhost/a", "invalid host"),
            ("https://[fe80::1%25eth0]/a", "invalid host"),
            ("https://::1/a", "invalid"),
            ("https://[::1/a", "invalid host"),
            ("https://[h]/a", "invalid host"),
            ("git@[h:22]:a", "invalid host"),
            ("https://a,b/a", "invalid host"),
            ("https://a$b/a", "invalid host"),
            ("https://*.b/a", "invalid host"),
            ("https://1.2.3.4.5/a", "invalid host"),
            ("https://h:/a", "invalid port"),
            ("https://h:0/a", "invalid port"),
            ("https://h:+443/a", "invalid port"),
            ("https://h:65536/a", "invalid port"),
            ("https://h:443:80/a", "invalid port"),
        ] {
            let error = GitTarget::parse(url).expect_err(url);
            assert!(error.contains(message), "{url}: {error}");
        }
    }

    #[tokio::test]
    async fn the_answer_does_not_tell_whether_a_local_server_exists() {
        let rules = GitServerRules::default();
        for url in [
            "https://localhost/a",
            "https://127.0.0.1/a",
            "https://192.168.1.5/a",
            "ssh://git@[fd00::5]/a",
            "https://169.254.169.254/a",
            "https://missing.invalid/a",
        ] {
            let error = target(url).check(&rules).await.unwrap_err();
            assert_eq!(error, NOT_USABLE, "{url}");
        }
    }

    #[tokio::test]
    async fn a_listed_loopback_server_keeps_its_checked_address() {
        let rules = GitServerRules::from_dto(&GitExportServersDto {
            local: LocalGitServers::Listed,
            local_list: vec!["127.0.0.1:3000".to_string()],
            ..Default::default()
        })
        .unwrap();
        let checked = target("http://127.0.0.1:3000/a").check(&rules).await;
        assert_eq!(
            checked.unwrap().addresses,
            ["127.0.0.1:3000".parse().unwrap()]
        );
        assert!(target("http://127.0.0.1:3001/a")
            .check(&rules)
            .await
            .is_err());
    }

    #[test]
    fn describes_the_addresses_for_curl_and_known_hosts() {
        let many = checked(
            "https://git.example.com:8443/a",
            &["192.0.2.1:8443", "[2001:db8::1]:8443"],
        );
        assert_eq!(
            many.curl_resolve().as_deref(),
            Some("git.example.com:8443:192.0.2.1,[2001:db8::1]")
        );
        let literal = checked("https://[fd00::5]/a", &["[fd00::5]:443"]);
        assert_eq!(literal.curl_resolve(), None);

        for (url, name) in [
            ("git@github.com:a/b", "github.com"),
            ("ssh://git@ssh.github.com:443/a", "[ssh.github.com]:443"),
            ("ssh://git@[fd00::5]/a", "fd00::5"),
            ("ssh://git@[fd00::5]:23/a", "[fd00::5]:23"),
        ] {
            assert_eq!(checked(url, &[]).known_hosts_name(), name);
        }
    }

    #[tokio::test]
    async fn ssh_uses_the_first_address_that_answers() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = listener.local_addr().unwrap();
        // Nothing listens on port 1, and the system never hands it out to other tests
        let closed = "[::1]:1";
        let target = checked("git@git.example.com:a", &[closed, &open.to_string()]);
        assert_eq!(target.ssh_address().await, Ok(open.ip()));

        // Bound without listening, this socket refuses connections and keeps its port from others.
        // Dropping the listener would not do: a child process that another test starts at that
        // moment can hold a copy of it, and the port would still answer.
        let refusing = tokio::net::TcpSocket::new_v4().unwrap();
        refusing.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let refused = refusing.local_addr().unwrap().to_string();
        let target = checked("git@git.example.com:a", &[closed, &refused]);
        assert_eq!(target.ssh_address().await, Err(GitError::Unreachable));
        // A single address is left to ssh
        let single = checked("git@git.example.com:a", &[closed]);
        assert_eq!(single.ssh_address().await, Ok("::1".parse().unwrap()));
    }
}
