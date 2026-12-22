use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, LOCATION};
use reqwest::redirect::Policy;
use reqwest::StatusCode;
use url::Url;

pub const UNREACHABLE_MESSAGE: &str = "Scraping error: this URL cannot be reached";
pub const UNSUPPORTED_SCHEME_MESSAGE: &str =
    "Scraping error: only http and https URLs can be scraped";
pub const MISSING_HOST_MESSAGE: &str = "Scraping error: the URL has no host to scrape";

const MAX_REDIRECTS: usize = 5;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RESPONSE_BYTES: usize = 10 * 1024 * 1024; // 10 MiB

/// Validates that the URL string parses and uses `http` or `https`.
pub fn parse_and_validate_scheme(raw_url: &str) -> Result<Url, String> {
    let trimmed = raw_url.trim();
    let parsed = Url::parse(trimmed).map_err(|_| UNSUPPORTED_SCHEME_MESSAGE.to_string())?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(UNSUPPORTED_SCHEME_MESSAGE.to_string());
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return Err(MISSING_HOST_MESSAGE.to_string());
    }
    Ok(parsed)
}

/// Returns `true` if `ip` belongs to ANY private, loopback, link-local, CGNAT, multicast,
/// unspecified, documentation, benchmarking, or reserved IPv4/IPv6 range.
pub fn is_private_or_reserved_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_or_reserved_ipv4(v4),
        IpAddr::V6(v6) => is_private_or_reserved_ipv6(v6),
    }
}

fn is_private_or_reserved_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    // 0.0.0.0/8 ("this network" / unspecified)
    if octets[0] == 0 {
        return true;
    }
    // 10.0.0.0/8 (RFC 1918 private)
    if octets[0] == 10 {
        return true;
    }
    // 100.64.0.0/10 (RFC 6598 Shared Address Space / CGNAT)
    if octets[0] == 100 && (octets[1] & 0b1100_0000) == 64 {
        return true;
    }
    // 127.0.0.0/8 (loopback)
    if octets[0] == 127 {
        return true;
    }
    // 169.254.0.0/16 (link-local / cloud metadata)
    if octets[0] == 169 && octets[1] == 254 {
        return true;
    }
    // 172.16.0.0/12 (RFC 1918 private)
    if octets[0] == 172 && (16..=31).contains(&octets[1]) {
        return true;
    }
    // 192.0.0.0/24 (IETF protocol assignments)
    if octets[0] == 192 && octets[1] == 0 && octets[2] == 0 {
        return true;
    }
    // 192.0.2.0/24 (TEST-NET-1)
    if octets[0] == 192 && octets[1] == 0 && octets[2] == 2 {
        return true;
    }
    // 192.168.0.0/16 (RFC 1918 private)
    if octets[0] == 192 && octets[1] == 168 {
        return true;
    }
    // 198.18.0.0/15 (benchmarking)
    if octets[0] == 198 && (octets[1] == 18 || octets[1] == 19) {
        return true;
    }
    // 198.51.100.0/24 (TEST-NET-2)
    if octets[0] == 198 && octets[1] == 51 && octets[2] == 100 {
        return true;
    }
    // 203.0.113.0/24 (TEST-NET-3)
    if octets[0] == 203 && octets[1] == 0 && octets[2] == 113 {
        return true;
    }
    // 224.0.0.0/4 (multicast) and 240.0.0.0/4 (reserved + broadcast)
    if octets[0] >= 224 {
        return true;
    }
    false
}

fn is_private_or_reserved_ipv6(ip: Ipv6Addr) -> bool {
    if ip.is_unspecified() || ip.is_loopback() || ip.is_multicast() {
        return true;
    }
    // IPv4-mapped IPv6 addresses (::ffff:0:0/96)
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_private_or_reserved_ipv4(v4);
    }
    // Deprecated IPv4-compatible IPv6 addresses (::/96, excluding :: and ::1 already caught above)
    if let Some(v4) = ip.to_ipv4() {
        return is_private_or_reserved_ipv4(v4);
    }
    let segments = ip.segments();
    // fc00::/7 (Unique Local Addresses)
    if (segments[0] & 0xfe00) == 0xfc00 {
        return true;
    }
    // fe80::/10 (Link-Local)
    if (segments[0] & 0xffc0) == 0xfe80 {
        return true;
    }
    // 2001:db8::/32 (Documentation)
    if segments[0] == 0x2001 && segments[1] == 0x0db8 {
        return true;
    }
    // 100::/64 (Discard-Only)
    if segments[0] == 0x0100 && segments[1] == 0 && segments[2] == 0 && segments[3] == 0 {
        return true;
    }
    false
}

/// Resolves DNS for `url` and asserts that EVERY resolved IP address is public.
/// Returns the validated `SocketAddr`s so the HTTP client can pin them (preventing DNS rebinding).
pub async fn resolve_public_addresses(url: &Url) -> Result<Vec<SocketAddr>, String> {
    let host = url
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| MISSING_HOST_MESSAGE.to_string())?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| UNSUPPORTED_SCHEME_MESSAGE.to_string())?;

    let trimmed_host = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = trimmed_host.parse::<IpAddr>() {
        if is_private_or_reserved_ip(ip) {
            return Err(UNREACHABLE_MESSAGE.to_string());
        }
        return Ok(vec![SocketAddr::new(ip, port)]);
    }

    let resolved: Vec<SocketAddr> = tokio::net::lookup_host((trimmed_host, port))
        .await
        .map_err(|_| UNREACHABLE_MESSAGE.to_string())?
        .collect();

    if resolved.is_empty() {
        return Err(UNREACHABLE_MESSAGE.to_string());
    }

    for addr in &resolved {
        if is_private_or_reserved_ip(addr.ip()) {
            return Err(UNREACHABLE_MESSAGE.to_string());
        }
    }

    Ok(resolved)
}

#[derive(Debug, Clone)]
pub struct FetchedResource {
    pub final_url: String,
    pub status: u16,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

/// Performs an SSRF-safe HTTP GET request:
/// - validates `http`/`https` scheme,
/// - resolves DNS and rejects all private/reserved IPv4 & IPv6 addresses,
/// - pins resolved addresses in `reqwest` to prevent DNS rebinding,
/// - validates every redirect hop manually (up to 5 hops).
pub async fn ssrf_safe_get(
    raw_url: &str,
    custom_headers: &[(String, String)],
) -> Result<FetchedResource, String> {
    let mut current_url = parse_and_validate_scheme(raw_url)?;
    let initial_host = current_url
        .host_str()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    for hop in 0..=MAX_REDIRECTS {
        let addrs = resolve_public_addresses(&current_url).await?;
        let host = current_url
            .host_str()
            .ok_or_else(|| MISSING_HOST_MESSAGE.to_string())?
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_string();

        let client = reqwest::Client::builder()
            .redirect(Policy::none())
            .timeout(REQUEST_TIMEOUT)
            .connect_timeout(Duration::from_secs(5))
            .user_agent("Koillection/1.9 (+https://github.com/benjaminjonard/koillection)")
            .resolve_to_addrs(&host, &addrs)
            .build()
            .map_err(|err| format!("Scraping error: HTTP client error: {err}"))?;

        let mut header_map = HeaderMap::new();
        let same_host = current_url
            .host_str()
            .is_some_and(|h| h.eq_ignore_ascii_case(&initial_host));
        if same_host {
            for (k, v) in custom_headers {
                if let (Ok(name), Ok(val)) = (
                    HeaderName::from_bytes(k.trim().as_bytes()),
                    HeaderValue::from_str(v.trim()),
                ) {
                    header_map.insert(name, val);
                }
            }
        }

        let resp = client
            .get(current_url.clone())
            .headers(header_map)
            .send()
            .await
            .map_err(|_| UNREACHABLE_MESSAGE.to_string())?;

        let status = resp.status();
        if matches!(
            status,
            StatusCode::MOVED_PERMANENTLY
                | StatusCode::FOUND
                | StatusCode::SEE_OTHER
                | StatusCode::TEMPORARY_REDIRECT
                | StatusCode::PERMANENT_REDIRECT
        ) {
            if hop == MAX_REDIRECTS {
                return Err("Scraping error: too many redirects".to_string());
            }
            let location = resp
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| UNREACHABLE_MESSAGE.to_string())?;
            let next_url = current_url
                .join(location)
                .map_err(|_| UNREACHABLE_MESSAGE.to_string())?;
            current_url = parse_and_validate_scheme(next_url.as_str())?;
            continue;
        }

        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string);

        if let Some(len) = resp.content_length() {
            if len as usize > MAX_RESPONSE_BYTES {
                return Err("Scraping error: response exceeds maximum allowed size".to_string());
            }
        }

        let bytes = resp
            .bytes()
            .await
            .map_err(|_| UNREACHABLE_MESSAGE.to_string())?;
        if bytes.len() > MAX_RESPONSE_BYTES {
            return Err("Scraping error: response exceeds maximum allowed size".to_string());
        }

        return Ok(FetchedResource {
            final_url: current_url.to_string(),
            status: status.as_u16(),
            content_type,
            body: bytes.to_vec(),
        });
    }

    Err("Scraping error: too many redirects".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
