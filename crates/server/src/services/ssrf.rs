//! Guarded access to addresses that users type in: every outgoing request made on a user's
//! behalf goes through the checks in this module (SSRF protection).
//!
//! - [`resolve_host`] looks up any host and port, checks all answers and returns the addresses to
//!   connect to. Callers must connect to those addresses and not look the name up again.
//! - [`resolve_checked`] does the same with the caller's own rules for the other addresses.
//! - [`ssrf_safe_get`] downloads a URL on top of it, within [`DownloadLimits`].
//!
//! Apart from [`resolve_checked`], only public addresses are allowed, plus the servers in
//! [`AllowedLocalServers`].

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE, LOCATION};
use reqwest::redirect::Policy;
use reqwest::{Response, StatusCode};
use url::{Host, Url};

const MAX_REDIRECTS: usize = 5;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const USER_AGENT: &str = "Koillection/1.9 (+https://github.com/benjaminjonard/koillection)";

/// Why a host was refused or a download failed. The messages are safe to show to users: they do
/// not tell whether an internal name exists.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    #[error("only http and https URLs are supported")]
    UnsupportedScheme,
    #[error("the URL has no host")]
    MissingHost,
    #[error("this URL cannot be reached")]
    HostNotFound,
    #[error("this URL cannot be reached")]
    AddressNotAllowed,
    #[error("this URL cannot be reached")]
    ConnectionFailed,
    #[error("too many redirects")]
    TooManyRedirects,
    #[error("response exceeds maximum allowed size")]
    TooLarge,
    #[error("the server took too long to respond")]
    TimedOut,
}

/// What kind of network an address belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressClass {
    /// Reachable on the internet.
    Public,
    /// Loopback and private networks. Allowed only for servers in [`AllowedLocalServers`].
    Local,
    /// Never a valid destination: cloud metadata, link-local, multicast, unspecified and reserved
    /// addresses, and IPv6 ranges that tunnel to an IPv4 address.
    Forbidden,
}

/// Classifies an address. IPv4-mapped IPv6 addresses count as the IPv4 address they contain.
pub fn classify_address(ip: IpAddr) -> AddressClass {
    match ip {
        IpAddr::V4(v4) => classify_ipv4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => classify_ipv4(v4),
            None => classify_ipv6(v6),
        },
    }
}

fn classify_ipv4(ip: Ipv4Addr) -> AddressClass {
    match ip.octets() {
        // Cloud metadata services outside 169.254.0.0/16 (Alibaba Cloud, Azure)
        [100, 100, 100, 200] | [168, 63, 129, 16] => AddressClass::Forbidden,
        // Loopback
        [127, ..]
        // RFC 1918 private
        | [10, ..]
        | [172, 16..=31, ..]
        | [192, 168, ..]
        // RFC 6598 shared address space (CGNAT)
        | [100, 64..=127, ..] => AddressClass::Local,
        // "This network", including the unspecified address
        [0, ..]
        // Link-local, including cloud metadata
        | [169, 254, ..]
        // IETF protocol assignments
        | [192, 0, 0, _]
        // Documentation (TEST-NET-1 to 3)
        | [192, 0, 2, _]
        | [198, 51, 100, _]
        | [203, 0, 113, _]
        // 6to4 relay anycast
        | [192, 88, 99, _]
        // Benchmarking
        | [198, 18..=19, ..]
        // Multicast, reserved and broadcast
        | [224..=255, ..] => AddressClass::Forbidden,
        _ => AddressClass::Public,
    }
}

fn classify_ipv6(ip: Ipv6Addr) -> AddressClass {
    if ip.is_loopback() {
        return AddressClass::Local;
    }
    match ip.segments() {
        // Cloud metadata services inside fc00::/7 (AWS, Google Cloud)
        [0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254] | [0xfd20, 0x00ce, 0, 0, 0, 0, 0, 0x0254] => {
            AddressClass::Forbidden
        }
        // fc00::/7 unique local
        [0xfc00..=0xfdff, ..] => AddressClass::Local,
        // 2001::/23 IETF protocol assignments, including Teredo (2001::/32)
        [0x2001, 0x0000..=0x01ff, ..]
        // 2001:db8::/32 and 3fff::/20 documentation
        | [0x2001, 0x0db8, ..]
        | [0x3fff, 0x0000..=0x0fff, ..]
        // 2002::/16 6to4
        | [0x2002, ..]
        // ISATAP interface identifiers, which embed an IPv4 address
        | [_, _, _, _, 0x0000 | 0x0200, 0x5efe, _, _] => AddressClass::Forbidden,
        // 2000::/3 is the only space assigned for public use
        [0x2000..=0x3fff, ..] => AddressClass::Public,
        // Everything else, including unspecified, IPv4-compatible (::/96), NAT64 (64:ff9b::/96 and
        // 64:ff9b:1::/48), link-local (fe80::/10), site-local (fec0::/10) and multicast (ff00::/8)
        _ => AddressClass::Forbidden,
    }
}

/// Local servers that the operator allows Koillection to connect to, as exact host and port pairs.
///
/// A listed server may resolve to [`AddressClass::Local`] addresses. All other checks still apply
/// to it, and [`AddressClass::Forbidden`] addresses stay blocked. The match is on the host as
/// written in the URL, so listing `127.0.0.1:3000` does not allow other names that point there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AllowedLocalServers(HashSet<(Host, u16)>);

impl AllowedLocalServers {
    /// Parses a comma-separated list such as `nas.lan:8080, 192.168.1.5:80, [fd00::5]:443`.
    /// Entries that are not a host and a port are skipped with a warning.
    pub fn parse(raw: &str) -> Self {
        let mut servers = HashSet::new();
        for entry in raw.split(',').map(str::trim).filter(|e| !e.is_empty()) {
            let server = entry
                .rsplit_once(':')
                .and_then(|(host, port)| Some((parse_host(host)?, port.parse().ok()?)));
            match server {
                Some(server) => {
                    servers.insert(server);
                }
                None => tracing::warn!(entry, "Ignoring allowed local server: expected host:port"),
            }
        }
        Self(servers)
    }

    fn contains(&self, host: &Host, port: u16) -> bool {
        self.0.contains(&(host.clone(), port))
    }
}

/// Parses a host the way URLs do, so that forms like `0x7f.1` or `LOCALHOST.` cannot be used to
/// spell an address differently. Brackets around IPv6 addresses are optional.
pub fn parse_host(raw: &str) -> Option<Host> {
    if let Ok(ip) = raw.parse::<Ipv6Addr>() {
        return Some(Host::Ipv6(ip));
    }
    match Host::parse(raw).ok()? {
        Host::Domain(name) => {
            let name = name.strip_suffix('.').unwrap_or(&name);
            (!name.is_empty()).then(|| Host::Domain(name.to_string()))
        }
        ip => Some(ip),
    }
}

/// Looks up `host` and checks every address it resolves to; one bad address refuses the host.
///
/// Connect to the returned addresses without another DNS lookup, otherwise the name can point
/// somewhere else by then (DNS rebinding). There is no time limit here, so callers need their own.
pub async fn resolve_host(
    host: &str,
    port: u16,
    allowed_local: &AllowedLocalServers,
) -> Result<Vec<SocketAddr>, FetchError> {
    let host = parse_host(host).ok_or(FetchError::HostNotFound)?;
    let addresses = look_up(&host, port).await?;
    check_addresses(&addresses, allowed_local.contains(&host, port))?;
    Ok(addresses)
}

/// Like [`resolve_host`], but `allows` decides about each address. It is not asked about
/// [`AddressClass::Forbidden`] addresses, which are always refused.
pub async fn resolve_checked(
    host: &Host,
    port: u16,
    allows: impl Fn(IpAddr) -> bool,
) -> Result<Vec<SocketAddr>, FetchError> {
    let addresses = look_up(host, port).await?;
    check_each_address(&addresses, allows)?;
    Ok(addresses)
}

async fn look_up(host: &Host, port: u16) -> Result<Vec<SocketAddr>, FetchError> {
    Ok(match host {
        Host::Ipv4(ip) => vec![SocketAddr::from((*ip, port))],
        Host::Ipv6(ip) => vec![SocketAddr::from((*ip, port))],
        Host::Domain(name) => tokio::net::lookup_host((name.as_str(), port))
            .await
            .map_err(|_| FetchError::HostNotFound)?
            .collect(),
    })
}

fn check_addresses(addresses: &[SocketAddr], local_allowed: bool) -> Result<(), FetchError> {
    check_each_address(addresses, |ip| {
        local_allowed || classify_address(ip) == AddressClass::Public
    })
}

/// The check of [`resolve_checked`]: one bad address refuses them all.
pub fn check_each_address(
    addresses: &[SocketAddr],
    allows: impl Fn(IpAddr) -> bool,
) -> Result<(), FetchError> {
    if addresses.is_empty() {
        return Err(FetchError::HostNotFound);
    }
    let all_allowed = addresses.iter().all(|address| {
        classify_address(address.ip()) != AddressClass::Forbidden && allows(address.ip())
    });
    if all_allowed {
        Ok(())
    } else {
        Err(FetchError::AddressNotAllowed)
    }
}

/// Validates that the URL string parses and uses `http` or `https`.
pub fn parse_and_validate_scheme(raw_url: &str) -> Result<Url, FetchError> {
    let url = Url::parse(raw_url.trim()).map_err(|_| FetchError::UnsupportedScheme)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(FetchError::UnsupportedScheme);
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err(FetchError::MissingHost);
    }
    Ok(url)
}

#[derive(Debug, Clone, Copy)]
pub struct DownloadLimits {
    /// Largest accepted body, counted after decompression.
    pub max_bytes: usize,
    /// Time for the whole download: DNS, all redirects and reading the body.
    pub timeout: Duration,
}

#[derive(Debug, Clone)]
pub struct FetchedResource {
    pub final_url: String,
    pub status: u16,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

/// Downloads an `http` or `https` URL. The URL and each redirect (up to 5) are checked with
/// [`resolve_host`], and the connection goes to the checked addresses. Proxy settings from the
/// environment are ignored, because a proxy would do its own unchecked lookup.
pub async fn ssrf_safe_get(
    raw_url: &str,
    custom_headers: &[(String, String)],
    limits: DownloadLimits,
    allowed_local: &AllowedLocalServers,
) -> Result<FetchedResource, FetchError> {
    let download = download(raw_url, custom_headers, limits.max_bytes, allowed_local);
    tokio::time::timeout(limits.timeout, download)
        .await
        .map_err(|_| FetchError::TimedOut)?
}

async fn download(
    raw_url: &str,
    custom_headers: &[(String, String)],
    max_bytes: usize,
    allowed_local: &AllowedLocalServers,
) -> Result<FetchedResource, FetchError> {
    let mut url = parse_and_validate_scheme(raw_url)?;
    let first_url = url.clone();
    let custom_headers = build_header_map(custom_headers);

    for _ in 0..=MAX_REDIRECTS {
        let headers = if may_get_custom_headers(&first_url, &url) {
            custom_headers.clone()
        } else {
            HeaderMap::new()
        };
        let response = send_checked(&url, headers, allowed_local).await?;

        if !is_redirect(response.status()) {
            return Ok(FetchedResource {
                final_url: url.to_string(),
                status: response.status().as_u16(),
                content_type: response
                    .headers()
                    .get(CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .map(ToString::to_string),
                body: read_body(response, max_bytes).await?,
            });
        }

        let next_url = response
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|location| url.join(location).ok())
            .ok_or(FetchError::ConnectionFailed)?;
        url = parse_and_validate_scheme(next_url.as_str())?;
    }

    Err(FetchError::TooManyRedirects)
}

/// Custom headers can hold credentials, so after a redirect only the server of the first address gets
/// them: the same scheme, host and port. It may also move from `http` to `https` on the default ports.
fn may_get_custom_headers(first: &Url, url: &Url) -> bool {
    // `Url` leaves out the port when it is the default one
    let is_upgrade = first.scheme() == "http"
        && url.scheme() == "https"
        && first.port().is_none()
        && url.port().is_none();
    first.host() == url.host()
        && (is_upgrade
            || (first.scheme() == url.scheme()
                && first.port_or_known_default() == url.port_or_known_default()))
}

/// Skips invalid headers. When a name is repeated, the last value wins.
fn build_header_map(headers: &[(String, String)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in headers {
        if let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(name.trim().as_bytes()),
            HeaderValue::from_str(value.trim()),
        ) {
            map.insert(name, value);
        }
    }
    map
}

fn is_redirect(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT
    )
}

/// Checks the host of `url` and sends one request to it, without following redirects.
async fn send_checked(
    url: &Url,
    headers: HeaderMap,
    allowed_local: &AllowedLocalServers,
) -> Result<Response, FetchError> {
    let host = url.host_str().ok_or(FetchError::MissingHost)?;
    let port = url
        .port_or_known_default()
        .ok_or(FetchError::UnsupportedScheme)?;
    let addresses = resolve_host(host, port, allowed_local).await?;

    pinned_client(addresses)?
        .get(url.clone())
        .headers(headers)
        .send()
        .await
        .map_err(|_| FetchError::ConnectionFailed)
}

/// Builds a client for a single request that can only connect to `addresses`.
fn pinned_client(addresses: Vec<SocketAddr>) -> Result<reqwest::Client, FetchError> {
    reqwest::Client::builder()
        .redirect(Policy::none())
        .no_proxy()
        .dns_resolver(Arc::new(PinnedAddresses(addresses)))
        .connect_timeout(CONNECT_TIMEOUT)
        .user_agent(USER_AGENT)
        .build()
        .map_err(|error| {
            tracing::error!(%error, "Could not create the HTTP client");
            FetchError::ConnectionFailed
        })
}

/// Answers every lookup with the addresses that were already checked.
struct PinnedAddresses(Vec<SocketAddr>);

impl Resolve for PinnedAddresses {
    fn resolve(&self, _name: Name) -> Resolving {
        let addresses: Addrs = Box::new(self.0.clone().into_iter());
        Box::pin(std::future::ready(Ok(addresses)))
    }
}

/// Reads the body in pieces and stops as soon as it is larger than `max_bytes`.
async fn read_body(mut response: Response, max_bytes: usize) -> Result<Vec<u8>, FetchError> {
    if response
        .content_length()
        .is_some_and(|length| length > max_bytes as u64)
    {
        return Err(FetchError::TooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| FetchError::ConnectionFailed)?
    {
        if chunk.len() > max_bytes - body.len() {
            return Err(FetchError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use axum::body::Body;
    use axum::extract::{Path, Query};
    use axum::response::{IntoResponse, Redirect};
    use axum::{routing, Router};
    use base64::Engine as _;
    use reqwest::header::{CONTENT_ENCODING, HOST};

    use super::*;

    fn is_private_or_reserved_ip(ip: IpAddr) -> bool {
        classify_address(ip) != AddressClass::Public
    }

    async fn resolve_public_addresses(url: &Url) -> Result<Vec<SocketAddr>, FetchError> {
        let port = url.port_or_known_default().unwrap();
        resolve_host(
            url.host_str().unwrap(),
            port,
            &AllowedLocalServers::default(),
        )
        .await
    }

    #[test]
    fn rejects_non_http_schemes() {
        assert!(parse_and_validate_scheme("file:///etc/passwd").is_err());
        assert!(parse_and_validate_scheme("ftp://example.com/file").is_err());
        assert!(parse_and_validate_scheme("gopher://127.0.0.1:70/").is_err());
        assert!(parse_and_validate_scheme("javascript:alert(1)").is_err());
        assert!(parse_and_validate_scheme("not-a-url").is_err());
        assert!(parse_and_validate_scheme("http://example.com/page").is_ok());
        assert!(parse_and_validate_scheme("https://example.com/page").is_ok());
    }

    #[test]
    fn blocks_all_private_and_reserved_ipv4_ranges() {
        let blocked = [
            "0.0.0.0",
            "0.1.2.3",
            "10.0.0.1",
            "10.255.255.255",
            "100.64.0.1",
            "100.127.255.254",
            "127.0.0.1",
            "127.255.255.254",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.1",
            "192.0.2.1",
            "192.168.0.1",
            "192.168.1.100",
            "198.18.0.1",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
        ];
        for ip_str in blocked {
            let ip: IpAddr = ip_str.parse().unwrap();
            assert!(
                is_private_or_reserved_ip(ip),
                "expected {ip_str} to be blocked"
            );
        }
    }

    #[test]
    fn blocks_all_private_and_reserved_ipv6_ranges() {
        let blocked = [
            "::",
            "::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:169.254.169.254",
            "::ffff:192.168.1.1",
            "::ffff:172.16.0.1",
            "fc00::1",
            "fd12:3456:789a::1",
            "fe80::1",
            "ff02::1",
            "2001:db8::1",
            "100::1",
        ];
        for ip_str in blocked {
            let ip: IpAddr = ip_str.parse().unwrap();
            assert!(
                is_private_or_reserved_ip(ip),
                "expected {ip_str} to be blocked"
            );
        }
    }

    #[test]
    fn blocks_special_purpose_and_ipv4_embedding_ranges() {
        let blocked = [
            // Azure's metadata service sits on an otherwise public address
            "168.63.129.16",
            // 6to4 relay anycast
            "192.88.99.1",
            // NAT64, well-known and local-use prefixes
            "64:ff9b::7f00:1",
            "64:ff9b::8.8.8.8",
            "64:ff9b:1::a00:1",
            // 6to4 wrapping 127.0.0.1 and 8.8.8.8
            "2002:7f00:1::1",
            "2002:808:808::1",
            // Teredo and the other IETF protocol assignments
            "2001:0:4136:e378:8000:63bf:3fff:fdd2",
            "2001:2::1",
            "2001:1ff:ffff::1",
            // ISATAP, with and without the "globally unique" bit
            "2606:2800:220:1:0:5efe:10.0.0.1",
            "2606:2800:220:1:200:5efe:8.8.8.8",
            // IPv4-compatible and IPv4-translated
            "::127.0.0.1",
            "::8.8.8.8",
            "::ffff:0:127.0.0.1",
            // Site-local
            "fec0::1",
            "feff::1",
            // Documentation, SRv6 and space that is not assigned
            "3fff::1",
            "5f00::1",
            "4000::1",
            "fe00::1",
            // Cloud metadata inside the private ranges
            "100.100.100.200",
            "fd00:ec2::254",
            "fd20:ce::254",
        ];
        for ip_str in blocked {
            let ip: IpAddr = ip_str.parse().unwrap();
            assert!(
                is_private_or_reserved_ip(ip),
                "expected {ip_str} to be blocked"
            );
        }
    }

    #[test]
    fn allows_public_ipv4_and_ipv6_addresses() {
        let allowed = [
            "1.1.1.1",
            "8.8.8.8",
            "93.184.216.34",
            "172.15.255.255",
            "172.32.0.1",
            "100.63.255.255",
            "100.128.0.1",
            "2606:2800:220:1:248:1893:25c8:1946",
            "::ffff:8.8.8.8",
        ];
        for ip_str in allowed {
            let ip: IpAddr = ip_str.parse().unwrap();
            assert!(
                !is_private_or_reserved_ip(ip),
                "expected {ip_str} to be allowed"
            );
        }
    }

    #[tokio::test]
    async fn resolve_public_addresses_rejects_loopback_literal() {
        let u1 = parse_and_validate_scheme("http://127.0.0.1:8080/test").unwrap();
        assert!(resolve_public_addresses(&u1).await.is_err());

        let u2 = parse_and_validate_scheme("http://[::1]:8080/test").unwrap();
        assert!(resolve_public_addresses(&u2).await.is_err());

        let u3 = parse_and_validate_scheme("http://169.254.169.254/latest/meta-data/").unwrap();
        assert!(resolve_public_addresses(&u3).await.is_err());
    }

    #[test]
    fn classifies_local_addresses_apart_from_forbidden_ones() {
        let local = [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "100.64.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "fd12::1",
        ];
        for ip in local {
            assert_eq!(
                classify_address(ip.parse().unwrap()),
                AddressClass::Local,
                "{ip}"
            );
        }
        let forbidden = [
            "0.0.0.0",
            "169.254.169.254",
            "100.100.100.200",
            "168.63.129.16",
            "224.0.0.1",
            "::",
            "::ffff:169.254.169.254",
            "fd00:ec2::254",
            "fe80::1",
            "ff02::1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::1",
        ];
        for ip in forbidden {
            assert_eq!(
                classify_address(ip.parse().unwrap()),
                AddressClass::Forbidden,
                "{ip}"
            );
        }
    }

    #[test]
    fn checks_every_dns_answer() {
        let addresses = |ips: &[&str]| -> Vec<SocketAddr> {
            ips.iter()
                .map(|ip| SocketAddr::new(ip.parse().unwrap(), 443))
                .collect()
        };
        let public = addresses(&["1.1.1.1", "2606:4700:4700::1111"]);
        let mixed = addresses(&["1.1.1.1", "10.0.0.1"]);
        let mixed_v6 = addresses(&["1.1.1.1", "::1"]);
        let metadata = addresses(&["10.0.0.1", "169.254.169.254"]);

        assert_eq!(check_addresses(&public, false), Ok(()));
        let blocked = Err(FetchError::AddressNotAllowed);
        assert_eq!(check_addresses(&mixed, false), blocked);
        assert_eq!(check_addresses(&mixed_v6, false), blocked);
        assert_eq!(check_addresses(&mixed, true), Ok(()));
        assert_eq!(check_addresses(&metadata, true), blocked);
        assert_eq!(check_addresses(&[], true), Err(FetchError::HostNotFound));
    }

    #[tokio::test]
    async fn resolve_host_blocks_unusual_spellings_of_local_addresses() {
        let none = AllowedLocalServers::default();
        for host in [
            "127.1",
            "0x7f.0.0.1",
            "0177.0.0.1",
            "2130706433",
            "0",
            "127.0.0.1.",
            "::1",
            "[::1]",
            "[::ffff:7f00:1]",
            "①②⑦.0.0.1",
            "localhost",
            "LOCALHOST",
        ] {
            assert_eq!(
                resolve_host(host, 80, &none).await,
                Err(FetchError::AddressNotAllowed),
                "{host}"
            );
        }
        for host in ["", ".", "[::1", "fe80::1%lo0", "a b"] {
            assert_eq!(
                resolve_host(host, 80, &none).await,
                Err(FetchError::HostNotFound),
                "{host}"
            );
        }
    }

    #[tokio::test]
    async fn resolve_host_returns_public_addresses_with_the_port() {
        let none = AllowedLocalServers::default();
        assert_eq!(
            resolve_host("1.1.1.1", 22, &none).await,
            Ok(vec!["1.1.1.1:22".parse().unwrap()])
        );
        assert_eq!(
            resolve_host("[2606:4700:4700::1111]", 443, &none).await,
            Ok(vec!["[2606:4700:4700::1111]:443".parse().unwrap()])
        );
    }

    #[tokio::test]
    async fn allowed_local_servers_match_exact_host_and_port() {
        let allowed = AllowedLocalServers::parse(
            "127.0.0.1:3000, [::1]:3000,169.254.169.254:80,0.0.0.0:80,no-port,10.0.0.1:x,:80",
        );
        assert_eq!(allowed.0.len(), 4);
        for host in ["127.0.0.1", "0x7f.1", "::1", "[::1]"] {
            assert!(resolve_host(host, 3000, &allowed).await.is_ok(), "{host}");
        }
        for (host, port) in [
            ("127.0.0.1", 3001),
            ("127.0.0.2", 3000),
            ("localhost", 3000),
            // Never allowed, even when listed
            ("169.254.169.254", 80),
            ("0.0.0.0", 80),
        ] {
            assert_eq!(
                resolve_host(host, port, &allowed).await,
                Err(FetchError::AddressNotAllowed),
                "{host}:{port}"
            );
        }

        let by_name = AllowedLocalServers::parse("LocalHost.:3000");
        assert!(resolve_host("localhost", 3000, &by_name).await.is_ok());
        assert!(resolve_host("127.0.0.1", 3000, &by_name).await.is_err());
    }

    const LIMITS: DownloadLimits = DownloadLimits {
        max_bytes: 1000,
        timeout: Duration::from_secs(10),
    };

    /// Starts a server on a free loopback port and returns its `host:port`.
    async fn serve(router: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        server
    }

    async fn get(server: &str, path: &str, limits: DownloadLimits) -> Result<Vec<u8>, FetchError> {
        let allowed = AllowedLocalServers::parse(server);
        ssrf_safe_get(&format!("http://{server}{path}"), &[], limits, &allowed)
            .await
            .map(|resource| resource.body)
    }

    /// A body that sends `chunk` forever, pausing before each one.
    fn endless_body(chunk: &'static [u8], pause: Duration) -> Body {
        Body::from_stream(futures_util::stream::unfold((), move |()| async move {
            tokio::time::sleep(pause).await;
            Some((Ok::<_, std::io::Error>(chunk), ()))
        }))
    }

    #[tokio::test]
    async fn local_test_server_needs_the_setting() {
        let server = serve(Router::new().route("/", routing::get(|| async { "hello" }))).await;
        let url = format!("http://{server}/");

        let refused = ssrf_safe_get(&url, &[], LIMITS, &AllowedLocalServers::default()).await;
        assert_eq!(refused.unwrap_err(), FetchError::AddressNotAllowed);

        let allowed = AllowedLocalServers::parse(&server);
        let resource = ssrf_safe_get(&url, &[], LIMITS, &allowed).await.unwrap();
        assert_eq!(resource.body, b"hello");
        assert_eq!(resource.status, 200);
        assert_eq!(resource.final_url, url);
        assert_eq!(
            resource.content_type.as_deref(),
            Some("text/plain; charset=utf-8")
        );
    }

    #[tokio::test]
    async fn stops_reading_at_the_size_limit() {
        // 100,000 zero bytes, compressed with gzip
        const GZIP_BOMB: &str = "H4sIAAAAAAAA/+3BMQEAAADCoPVPbQ0PoAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAIBXA32VEdSghgEA";
        let bomb = base64::engine::general_purpose::STANDARD
            .decode(GZIP_BOMB)
            .unwrap();
        assert!(bomb.len() < LIMITS.max_bytes);

        let router = Router::new()
            .route("/exact", routing::get(|| async { vec![b'a'; 1000] }))
            .route("/declared", routing::get(|| async { vec![b'a'; 1001] }))
            .route(
                "/endless",
                routing::get(|| async { endless_body(&[b'a'; 300], Duration::ZERO) }),
            )
            .route(
                "/gzip",
                routing::get(|| async { ([(CONTENT_ENCODING, "gzip")], bomb) }),
            );
        let server = serve(router).await;

        assert_eq!(get(&server, "/exact", LIMITS).await.unwrap().len(), 1000);
        for path in ["/declared", "/endless", "/gzip"] {
            assert_eq!(
                get(&server, path, LIMITS).await,
                Err(FetchError::TooLarge),
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn one_time_limit_covers_redirects_and_body() {
        const STEP: Duration = Duration::from_millis(200);
        let router = Router::new()
            .route(
                "/silent",
                routing::get(|| async { std::future::pending::<()>().await }),
            )
            .route(
                "/dripping",
                routing::get(|| async { endless_body(b"a", Duration::from_millis(20)) }),
            )
            // Each response is well within the limit, all of them together are not
            .route(
                "/redirects/{left}",
                routing::get(|Path(left): Path<u32>| async move {
                    tokio::time::sleep(STEP).await;
                    if left == 0 {
                        "done".into_response()
                    } else {
                        Redirect::temporary(&format!("/redirects/{}", left - 1)).into_response()
                    }
                }),
            );
        let server = serve(router).await;
        let short = DownloadLimits {
            timeout: STEP * 3,
            ..LIMITS
        };

        for path in ["/silent", "/dripping", "/redirects/4"] {
            assert_eq!(
                get(&server, path, short).await,
                Err(FetchError::TimedOut),
                "{path}"
            );
        }
        assert_eq!(get(&server, "/redirects/4", LIMITS).await.unwrap(), b"done");
    }

    #[tokio::test]
    async fn checks_every_redirect() {
        let other = serve(Router::new().route("/", routing::get(|| async { "secret" }))).await;
        let router = Router::new()
            .route(
                "/to",
                routing::get(|Query(target): Query<HashMap<String, String>>| async move {
                    Redirect::temporary(&target["url"])
                }),
            )
            .route("/loop", routing::get(|| async { Redirect::to("/loop") }));
        let server = serve(router).await;

        for (target, error) in [
            (format!("http://{other}/"), FetchError::AddressNotAllowed),
            (
                "http://169.254.169.254/latest/meta-data/".to_string(),
                FetchError::AddressNotAllowed,
            ),
            (
                "http://[::ffff:10.0.0.1]/".to_string(),
                FetchError::AddressNotAllowed,
            ),
            (
                "file:///etc/passwd".to_string(),
                FetchError::UnsupportedScheme,
            ),
            // The second hop is allowed, the third is not
            (
                format!("http://{server}/to?url=http://{other}/"),
                FetchError::AddressNotAllowed,
            ),
        ] {
            assert_eq!(
                get(&server, &format!("/to?url={target}"), LIMITS).await,
                Err(error),
                "{target}"
            );
        }
        assert_eq!(
            get(&server, "/loop", LIMITS).await,
            Err(FetchError::TooManyRedirects)
        );
    }

    #[test]
    fn custom_headers_need_the_same_scheme_host_and_port() {
        for (first, next, expected) in [
            ("http://a.b/x", "http://a.b/y?z", true),
            ("http://a.b", "http://A.B:80", true),
            ("https://a.b:443", "https://a.b", true),
            ("http://a.b:81", "http://a.b:81", true),
            ("http://a.b", "https://a.b", true),
            ("http://a.b:80", "https://a.b:443", true),
            ("https://a.b", "http://a.b", false),
            ("https://a.b:81", "http://a.b:81", false),
            ("http://a.b:81", "https://a.b:81", false),
            ("http://a.b:81", "https://a.b", false),
            ("http://a.b", "https://a.b:81", false),
            ("http://a.b", "http://a.b:81", false),
            ("https://a.b:81", "https://a.b", false),
            ("http://a.b", "http://c.a.b", false),
            ("http://a.b", "https://c.d", false),
        ] {
            let [first_url, next_url] = [first, next].map(|url| Url::parse(url).unwrap());
            assert_eq!(
                may_get_custom_headers(&first_url, &next_url),
                expected,
                "{first} to {next}"
            );
        }
    }

    #[tokio::test]
    async fn custom_headers_stay_on_the_first_host() {
        let echo = |headers: HeaderMap| async move {
            headers
                .get("x-token")
                .map(|v| v.to_str().unwrap().to_string())
                .unwrap_or_default()
        };
        // Another port of the same host. /back returns to the address in the query.
        let other_port = serve(Router::new().route("/echo", routing::get(echo)).route(
            "/back",
            routing::get(|Query(query): Query<HashMap<String, String>>| async move {
                Redirect::to(&query["url"])
            }),
        ))
        .await;
        let server = serve(
            Router::new()
                .route("/echo", routing::get(echo))
                .route("/same", routing::get(|| async { Redirect::to("/echo") }))
                .route(
                    "/to",
                    routing::get(|Query(query): Query<HashMap<String, String>>| async move {
                        Redirect::to(&query["url"])
                    }),
                )
                .route(
                    "/other",
                    routing::get(|headers: HeaderMap| async move {
                        let host = headers[HOST].to_str().unwrap();
                        let port = host.rsplit_once(':').unwrap().1;
                        Redirect::to(&format!("http://localhost:{port}/echo"))
                    }),
                ),
        )
        .await;
        let port = server.rsplit_once(':').unwrap().1;
        let allowed =
            AllowedLocalServers::parse(&format!("{server},localhost:{port},{other_port}"));
        let to_other_port = format!("/to?url=http://{other_port}/echo");
        // Back on the first server, the headers are sent again
        let there_and_back = format!("/to?url=http://{other_port}/back?url=http://{server}/echo");
        let headers = [("X-Token", "replaced"), ("x-token", "abc")]
            .map(|(name, value)| (name.to_string(), value.to_string()));

        for (path, expected) in [
            ("/echo", "abc"),
            ("/same", "abc"),
            ("/other", ""),
            (&to_other_port, ""),
            (&there_and_back, "abc"),
        ] {
            let url = format!("http://{server}{path}");
            let resource = ssrf_safe_get(&url, &headers, LIMITS, &allowed)
                .await
                .unwrap();
            assert_eq!(resource.body, expected.as_bytes(), "{path}");
        }
    }

    #[tokio::test]
    async fn connects_to_the_checked_address_without_another_lookup() {
        let server = serve(Router::new().route("/", routing::get(|| async { "pinned" }))).await;
        let address: SocketAddr = server.parse().unwrap();
        // `.invalid` never resolves, so this works only if the client does no lookup
        let response = pinned_client(vec![address])
            .unwrap()
            .get(format!("http://rebinding.invalid:{}/", address.port()))
            .send()
            .await
            .unwrap();
        assert_eq!(response.text().await.unwrap(), "pinned");
    }

    /// Runs another test of this module again in a process that has proxy variables set.
    #[test]
    fn ignores_proxy_variables() {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command.args([
            "--exact",
            "services::ssrf::tests::local_test_server_needs_the_setting",
        ]);
        for name in ["http_proxy", "HTTP_PROXY", "all_proxy", "ALL_PROXY"] {
            command.env(name, "http://127.0.0.1:1");
        }
        for name in ["no_proxy", "NO_PROXY", "REQUEST_METHOD"] {
            command.env_remove(name);
        }
        let output = command.output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{stdout}");
        assert!(stdout.contains("1 passed"), "{stdout}");
    }
}
