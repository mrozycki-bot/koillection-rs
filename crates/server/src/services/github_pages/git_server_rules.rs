//! Which git servers the export may use. An admin chooses this for all users.
//!
//! Independent of the setting, public servers are only reached over an encrypted connection on the
//! standard ports, and the addresses that [`crate::services::ssrf`] calls forbidden (cloud
//! metadata, link-local, multicast and the like) are never used.

use std::fmt;
use std::net::IpAddr;

use koillection_shared::{GitExportServersDto, LocalGitServers, PublicGitServers};
use sqlx::PgPool;
use url::Host;

use super::git_target::{parse_plain_host, parse_port, split_host_port, GitTarget, Protocol};
use crate::services::configuration::CONFIG_GIT_EXPORT_SERVERS;
use crate::services::ssrf::{classify_address, AddressClass};

const WRONG_CONNECTION: &str = "This git server cannot be used. Public servers need an address with https on port 443, or ssh on port 22 or 443. Local servers can use others, but only if an admin allows them in the configuration.";
const NOT_LISTED: &str = "This git server is not one of those that an admin allows for exports.";

/// One entry of a list: a host, or all names below a domain, and optionally one port.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    host: EntryHost,
    port: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum EntryHost {
    Exact(Host),
    /// `*.example.com`, stored as `example.com`, which it does not match itself
    Below(String),
}

impl Entry {
    fn parse(raw: &str) -> Result<Self, String> {
        let invalid = || {
            format!("'{raw}' is not a server. Use a host such as git.example.com, *.example.com, 192.168.1.5 or [fd00::5], optionally with a port such as nas.lan:3000.")
        };
        // An IPv6 address without brackets cannot have a port
        let (host, port) = if raw.parse::<std::net::Ipv6Addr>().is_ok() {
            (raw, None)
        } else {
            split_host_port(raw).ok_or_else(invalid)?
        };
        let port = port
            .map(|port| parse_port(port).ok_or_else(invalid))
            .transpose()?;
        let host = match host.strip_prefix("*.") {
            Some(domain) => match parse_plain_host(domain) {
                Some(Host::Domain(name)) => EntryHost::Below(name),
                _ => return Err(invalid()),
            },
            None => EntryHost::Exact(parse_plain_host(host).ok_or_else(invalid)?),
        };
        Ok(Self { host, port })
    }

    fn matches(&self, host: &Host, port: u16) -> bool {
        let host_matches = match (&self.host, host) {
            (EntryHost::Exact(own), host) => own == host,
            (EntryHost::Below(domain), Host::Domain(name)) => name
                .strip_suffix(domain.as_str())
                .is_some_and(|rest| rest.len() > 1 && rest.ends_with('.')),
            (EntryHost::Below(_), _) => false,
        };
        host_matches && self.port.is_none_or(|own| own == port)
    }

    fn class(&self) -> Option<AddressClass> {
        match &self.host {
            EntryHost::Exact(Host::Ipv4(ip)) => Some(classify_address(IpAddr::V4(*ip))),
            EntryHost::Exact(Host::Ipv6(ip)) => Some(classify_address(IpAddr::V6(*ip))),
            _ => None,
        }
    }
}

impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.host {
            EntryHost::Exact(host) => write!(f, "{host}")?,
            EntryHost::Below(domain) => write!(f, "*.{domain}")?,
        }
        match self.port {
            Some(port) => write!(f, ":{port}"),
            None => Ok(()),
        }
    }
}

/// Loopback, also when written as an IPv4 address inside an IPv6 one.
fn is_loopback(ip: IpAddr) -> bool {
    ip.to_canonical().is_loopback()
}

/// An entry that cannot be saved.
#[derive(Debug, PartialEq, Eq)]
pub struct RuleError {
    /// Name of the field in the JSON of the request
    pub field: &'static str,
    pub message: String,
}

/// The checked form of [`GitExportServersDto`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitServerRules {
    public: PublicGitServers,
    public_list: Vec<Entry>,
    local: LocalGitServers,
    local_list: Vec<Entry>,
}

impl GitServerRules {
    /// Checks what an admin entered. Blank and repeated entries are dropped.
    pub fn from_dto(dto: &GitExportServersDto) -> Result<Self, Vec<RuleError>> {
        let mut errors = Vec::new();
        let public_list = parse_list(
            &dto.public_list,
            "gitExportServers.publicList",
            check_public_entry,
            &mut errors,
        );
        let local_list = parse_list(
            &dto.local_list,
            "gitExportServers.localList",
            check_local_entry,
            &mut errors,
        );
        if errors.is_empty() {
            Ok(Self {
                public: dto.public,
                public_list,
                local: dto.local,
                local_list,
            })
        } else {
            Err(errors)
        }
    }

    pub fn to_dto(&self) -> GitExportServersDto {
        let texts = |list: &[Entry]| list.iter().map(ToString::to_string).collect();
        GitExportServersDto {
            public: self.public,
            public_list: texts(&self.public_list),
            local: self.local,
            local_list: texts(&self.local_list),
        }
    }

    /// Reads the value in `koi_configuration`. A value that cannot be read allows no server, as it
    /// is unknown what the admin had forbidden.
    pub fn from_stored(value: Option<&str>) -> Self {
        let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
            return Self::default();
        };
        serde_json::from_str(value)
            .ok()
            .and_then(|dto| Self::from_dto(&dto).ok())
            .unwrap_or_else(|| {
                tracing::error!(
                    "The setting '{CONFIG_GIT_EXPORT_SERVERS}' is invalid, so exports are blocked until an admin saves it again"
                );
                Self {
                    public: PublicGitServers::Listed,
                    ..Self::default()
                }
            })
    }

    pub fn to_stored(&self) -> String {
        serde_json::to_string(&self.to_dto()).expect("strings and enums are valid JSON")
    }

    pub async fn load(pool: &PgPool) -> Result<Self, String> {
        let value: Option<Option<String>> =
            sqlx::query_scalar("SELECT value FROM koi_configuration WHERE label = $1")
                .bind(CONFIG_GIT_EXPORT_SERVERS)
                .fetch_optional(pool)
                .await
                .map_err(|e| format!("Database error: {e}"))?;
        Ok(Self::from_stored(value.flatten().as_deref()))
    }

    /// Refuses a target that no address could make acceptable. This needs no DNS lookup, so the
    /// reason can be named without telling anything about the network.
    pub(super) fn check_name(&self, target: &GitTarget) -> Result<(), &'static str> {
        if self.allows_as_public(target) || self.may_be_local(target) {
            Ok(())
        } else if uses_public_connection(target) {
            Err(NOT_LISTED)
        } else {
            Err(WRONG_CONNECTION)
        }
    }

    /// Whether `target` may be reached at `ip`, one of the addresses it resolves to.
    pub(super) fn allows(&self, target: &GitTarget, ip: IpAddr) -> bool {
        match classify_address(ip) {
            AddressClass::Forbidden => false,
            AddressClass::Public => self.allows_as_public(target),
            AddressClass::Local if is_loopback(ip) => self.lists_exactly(target),
            AddressClass::Local => self.may_be_local(target),
        }
    }

    fn allows_as_public(&self, target: &GitTarget) -> bool {
        uses_public_connection(target)
            && match self.public {
                PublicGitServers::All => true,
                PublicGitServers::Listed => contains(&self.public_list, target),
            }
    }

    fn may_be_local(&self, target: &GitTarget) -> bool {
        match self.local {
            LocalGitServers::None => false,
            LocalGitServers::All => true,
            LocalGitServers::Listed => contains(&self.local_list, target),
        }
    }

    fn lists_exactly(&self, target: &GitTarget) -> bool {
        self.local != LocalGitServers::None
            && self.local_list.iter().any(|entry| {
                matches!(entry.host, EntryHost::Exact(_))
                    && entry.matches(target.host(), target.port())
            })
    }
}

fn contains(list: &[Entry], target: &GitTarget) -> bool {
    list.iter()
        .any(|entry| entry.matches(target.host(), target.port()))
}

fn uses_public_connection(target: &GitTarget) -> bool {
    match target.protocol() {
        Protocol::Https => target.port() == 443,
        Protocol::Ssh => matches!(target.port(), 22 | 443),
        Protocol::Http => false,
    }
}

fn parse_list(
    raw: &[String],
    field: &'static str,
    check: fn(&Entry) -> Option<&'static str>,
    errors: &mut Vec<RuleError>,
) -> Vec<Entry> {
    let mut entries = Vec::new();
    for raw in raw.iter().map(|raw| raw.trim()).filter(|r| !r.is_empty()) {
        let entry = Entry::parse(raw).and_then(|entry| match check(&entry) {
            Some(problem) => Err(format!("'{raw}' {problem}")),
            None => Ok(entry),
        });
        match entry {
            Ok(entry) if entries.contains(&entry) => {}
            Ok(entry) => entries.push(entry),
            Err(message) => errors.push(RuleError { field, message }),
        }
    }
    entries
}

const NEVER_ALLOWED: &str =
    "can never be used, because it is reserved, for example for cloud metadata.";

fn check_public_entry(entry: &Entry) -> Option<&'static str> {
    match (entry.class(), entry.port) {
        (Some(AddressClass::Forbidden), _) => Some(NEVER_ALLOWED),
        (Some(AddressClass::Local), _) => {
            Some("is a local address. Add it to the local servers instead.")
        }
        (_, None | Some(22 | 443)) => None,
        _ => Some("has a port that public servers cannot use. Only 443, and 22 for ssh, work."),
    }
}

fn check_local_entry(entry: &Entry) -> Option<&'static str> {
    match entry.class() {
        Some(AddressClass::Forbidden) => Some(NEVER_ALLOWED),
        Some(AddressClass::Public) => {
            Some("is a public address. Add it to the public servers instead.")
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::ssrf::check_each_address;

    fn rules(
        public: PublicGitServers,
        public_list: &[&str],
        local: LocalGitServers,
        local_list: &[&str],
    ) -> GitServerRules {
        let texts = |list: &[&str]| list.iter().map(ToString::to_string).collect();
        GitServerRules::from_dto(&GitExportServersDto {
            public,
            public_list: texts(public_list),
            local,
            local_list: texts(local_list),
        })
        .unwrap()
    }

    fn local(local: LocalGitServers, list: &[&str]) -> GitServerRules {
        rules(PublicGitServers::All, &[], local, list)
    }

    /// Whether `url` is accepted when its host resolves to `ips`.
    fn accepts(rules: &GitServerRules, url: &str, ips: &[&str]) -> bool {
        let target = GitTarget::parse(url).unwrap();
        let addresses: Vec<_> = ips
            .iter()
            .map(|ip| (ip.parse::<IpAddr>().unwrap(), target.port()).into())
            .collect();
        rules.check_name(&target).is_ok()
            && check_each_address(&addresses, |ip| rules.allows(&target, ip)).is_ok()
    }

    const PUBLIC_IP: &str = "140.82.121.4";
    const PUBLIC_IPV6: &str = "2606:2800:220:1:248:1893:25c8:1946";

    #[test]
    fn the_default_allows_public_servers_with_encryption_and_standard_ports() {
        let default = GitServerRules::default();
        for url in [
            "https://github.com/a/b.git",
            "https://github.com:443/a/b.git",
            "git@github.com:a/b.git",
            "ssh://git@github.com/a/b.git",
            "ssh://git@ssh.github.com:443/a/b.git",
        ] {
            assert!(accepts(&default, url, &[PUBLIC_IP, PUBLIC_IPV6]), "{url}");
            for ip in [
                "192.168.1.5",
                "10.0.0.1",
                "100.64.0.1",
                "127.0.0.1",
                "fd00::5",
                "::1",
            ] {
                assert!(!accepts(&default, url, &[ip]), "{url} {ip}");
            }
        }
        for url in [
            "http://github.com/a/b.git",
            "http://github.com:443/a/b.git",
            "https://github.com:8443/a/b.git",
            "https://github.com:22/a/b.git",
            "ssh://git@github.com:2222/a/b.git",
        ] {
            assert!(!accepts(&default, url, &[PUBLIC_IP]), "{url}");
            let error = default.check_name(&GitTarget::parse(url).unwrap());
            assert_eq!(error, Err(WRONG_CONNECTION), "{url}");
        }
    }

    #[test]
    fn a_list_limits_the_public_servers() {
        let listed = rules(
            PublicGitServers::Listed,
            &["github.com", "*.example.com", "ssh.example.org:443"],
            LocalGitServers::None,
            &[],
        );
        for url in [
            "https://github.com/a/b.git",
            "https://GitHub.com./a/b.git",
            "git@github.com:a/b.git",
            "https://git.example.com/a/b.git",
            "https://a.b.example.com/a/b.git",
            "ssh://git@ssh.example.org:443/a/b.git",
        ] {
            assert!(accepts(&listed, url, &[PUBLIC_IP]), "{url}");
            // A public entry is no permission for a local address
            assert!(!accepts(&listed, url, &["192.168.1.5"]), "{url}");
        }
        for url in [
            "https://gitlab.com/a/b.git",
            "https://example.com/a/b.git",
            "https://badexample.com/a/b.git",
            "https://github.com.evil.test/a/b.git",
            "https://api.github.com/a/b.git",
            "git@ssh.example.org:a/b.git",
            "https://140.82.121.4/a/b.git",
        ] {
            let error = listed.check_name(&GitTarget::parse(url).unwrap());
            assert_eq!(error, Err(NOT_LISTED), "{url}");
        }
        // Being listed does not change how the server may be reached
        assert!(!accepts(&listed, "http://github.com/a/b.git", &[PUBLIC_IP]));
    }

    #[test]
    fn all_local_servers_can_use_any_port_and_no_encryption() {
        let all = local(LocalGitServers::All, &[]);
        for url in [
            "http://nas.lan/a/b.git",
            "http://nas.lan:3000/a/b.git",
            "https://nas.lan:8443/a/b.git",
            "ssh://git@nas.lan:2222/a/b.git",
        ] {
            assert!(accepts(&all, url, &["192.168.1.5"]), "{url}");
            assert!(accepts(&all, url, &["fd00::5", "10.0.0.5"]), "{url}");
            assert!(!accepts(&all, url, &[PUBLIC_IP]), "{url}");
            for ip in ["127.0.0.1", "127.8.8.8", "::1", "::ffff:127.0.0.1"] {
                assert!(!accepts(&all, url, &[ip]), "{url} {ip}");
            }
        }
    }

    #[test]
    fn a_list_limits_the_local_servers() {
        let listed = local(
            LocalGitServers::Listed,
            &[
                "nas.lan:3000",
                "*.home.arpa",
                "192.168.1.5",
                "[fd00::5]:2222",
            ],
        );
        for (url, ip) in [
            ("http://nas.lan:3000/a/b.git", "192.168.1.9"),
            ("http://git.home.arpa:8080/a/b.git", "10.0.0.1"),
            ("http://192.168.1.5:81/a/b.git", "192.168.1.5"),
            ("ssh://git@[fd00::5]:2222/a/b.git", "fd00::5"),
        ] {
            assert!(accepts(&listed, url, &[ip]), "{url}");
        }
        for (url, ip) in [
            ("https://nas.lan/a/b.git", "192.168.1.9"),
            ("http://nas.lan:3001/a/b.git", "192.168.1.9"),
            ("https://home.arpa/a/b.git", "10.0.0.1"),
            ("https://other.lan/a/b.git", "192.168.1.5"),
            ("ssh://git@[fd00::5]/a/b.git", "fd00::5"),
        ] {
            assert!(!accepts(&listed, url, &[ip]), "{url}");
        }
    }

    #[test]
    fn the_own_loopback_address_must_be_listed_by_name() {
        for mode in [LocalGitServers::All, LocalGitServers::Listed] {
            let by_name = local(mode, &["localhost:3000", "127.0.0.1"]);
            assert!(accepts(
                &by_name,
                "http://localhost:3000/a/b.git",
                &["127.0.0.1", "::1"]
            ));
            assert!(accepts(&by_name, "http://127.0.0.1:81/a", &["127.0.0.1"]));
            assert!(!accepts(&by_name, "http://localhost:3001/a", &["::1"]));
            assert!(!accepts(&by_name, "http://127.0.0.2/a", &["127.0.0.2"]));

            // A pattern is not a name
            let by_pattern = local(mode, &["*.lan"]);
            assert!(!accepts(&by_pattern, "http://git.lan/a", &["127.0.0.1"]));
            assert!(accepts(&by_pattern, "http://git.lan/a", &["10.0.0.1"]));
        }
        let off = local(LocalGitServers::None, &["localhost"]);
        assert!(!accepts(&off, "https://localhost/a", &["127.0.0.1"]));
    }

    #[test]
    fn some_addresses_are_always_blocked() {
        let widest = local(LocalGitServers::All, &["git.lan", "*.lan"]);
        for ip in [
            "169.254.169.254",
            "169.254.0.1",
            "100.100.100.200",
            "168.63.129.16",
            "fd00:ec2::254",
            "fe80::1",
            "224.0.0.1",
            "ff02::1",
            "0.0.0.0",
            "::",
            "::ffff:169.254.169.254",
            "64:ff9b::a9fe:a9fe",
        ] {
            assert!(!accepts(&widest, "https://git.lan/a", &[ip]), "{ip}");
            assert!(
                !accepts(&widest, "https://git.lan/a", &["10.0.0.1", ip]),
                "{ip}"
            );
        }
    }

    #[test]
    fn every_address_of_a_name_must_be_allowed() {
        let url = "https://git.example.com/a/b.git";
        let mixed = [PUBLIC_IP, "192.168.1.5"];
        assert!(!accepts(&GitServerRules::default(), url, &mixed));
        assert!(!accepts(&GitServerRules::default(), url, &[]));

        let listed = local(LocalGitServers::Listed, &["git.example.com"]);
        assert!(accepts(&listed, url, &mixed));
        assert!(!accepts(
            &listed,
            url,
            &[PUBLIC_IP, "127.0.0.1", "169.254.0.1"]
        ));
        // The public address may not be reached without encryption
        let plain = "http://git.example.com/a/b.git";
        assert!(accepts(&listed, plain, &["192.168.1.5"]));
        assert!(!accepts(&listed, plain, &mixed));
    }

    #[test]
    fn entries_are_stored_in_one_form() {
        let entries = [
            (" NAS.lan. ", "nas.lan"),
            ("*.Example.com:443", "*.example.com:443"),
            ("bücher.example", "xn--bcher-kva.example"),
            ("0x0a.1", "10.0.0.1"),
            ("fd00:0::5", "[fd00::5]"),
            ("[FD00::5]:22", "[fd00::5]:22"),
            ("my_nas:80", "my_nas:80"),
        ];
        for (raw, stored) in entries {
            assert_eq!(Entry::parse(raw.trim()).unwrap().to_string(), stored);
        }
        let rules = local(
            LocalGitServers::Listed,
            &["nas.lan", "", " NAS.lan", "nas.lan:80"],
        );
        assert_eq!(rules.to_dto().local_list, ["nas.lan", "nas.lan:80"]);
        assert_eq!(GitServerRules::from_stored(Some(&rules.to_stored())), rules);
    }

    #[test]
    fn invalid_entries_are_refused_with_their_text() {
        for raw in [
            "https://git.example.com",
            "git.example.com/team",
            "user@git.example.com",
            "*",
            "*.",
            "*.*.example.com",
            "git.*.com",
            "*example.com",
            "*.192.168.1.5",
            "nas.lan:",
            "nas.lan:0",
            "nas.lan:+80",
            "nas.lan:65536",
            "nas.lan:http",
            "a b",
            "a,b",
            "-nas.lan",
            "nas..lan",
            "nas%2elan",
            "[fd00::5",
            "[nas.lan]",
            "fe80::1%eth0",
            "1.2.3.4.5",
        ] {
            let dto = GitExportServersDto {
                local_list: vec!["ok.lan".to_string(), raw.to_string()],
                ..Default::default()
            };
            let errors = GitServerRules::from_dto(&dto).unwrap_err();
            assert_eq!(errors.len(), 1, "{raw}");
            assert_eq!(errors[0].field, "gitExportServers.localList");
            assert!(errors[0].message.contains(raw), "{raw}: {errors:?}");
        }
    }

    #[test]
    fn entries_that_could_never_work_are_refused() {
        let errors = GitServerRules::from_dto(&GitExportServersDto {
            public_list: ["git.example.com:8443", "192.168.1.5", "169.254.169.254"]
                .map(str::to_string)
                .to_vec(),
            local_list: ["8.8.8.8", "fe80::1"].map(str::to_string).to_vec(),
            ..Default::default()
        })
        .unwrap_err();
        let messages: Vec<_> = errors.iter().map(|e| e.message.as_str()).collect();
        for (message, part) in messages.iter().zip([
            "port that public servers cannot use",
            "is a local address",
            "can never be used",
            "is a public address",
            "can never be used",
        ]) {
            assert!(message.contains(part), "{message}");
        }
        assert_eq!(messages.len(), 5);
    }

    #[test]
    fn a_missing_setting_is_the_default_and_a_broken_one_allows_nothing() {
        for value in [None, Some(""), Some(" ")] {
            assert_eq!(
                GitServerRules::from_stored(value),
                GitServerRules::default()
            );
        }
        for value in [
            "{",
            "null",
            r#"{"public":"some","local":"none"}"#,
            r#"{"public":"all","local":"all","localList":["a/b"]}"#,
        ] {
            let rules = GitServerRules::from_stored(Some(value));
            assert!(!accepts(&rules, "https://github.com/a", &[PUBLIC_IP]));
            assert!(!accepts(&rules, "http://nas.lan/a", &["10.0.0.1"]));
        }
    }
}
