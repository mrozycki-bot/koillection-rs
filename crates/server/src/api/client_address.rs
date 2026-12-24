//! Finds the address of the client, also behind reverse proxies.

use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::Once;

use axum::extract::{ConnectInfo, FromRequestParts};
use http::request::Parts;
use http::HeaderMap;

use crate::api::error::ApiError;
use crate::services::ssrf::{classify_address, AddressClass};
use crate::state::AppState;

const FORWARDED_FOR: &str = "x-forwarded-for";
/// Headers that show that a request came through a proxy.
const PROXY_HEADERS: [&str; 6] = [
    FORWARDED_FOR,
    "x-forwarded-proto",
    "x-forwarded-host",
    "x-real-ip",
    "forwarded",
    "via",
];

/// Providers give each IPv6 customer at least a /64 network, and often a /56.
const IPV6_CLIENT_PREFIX: u32 = 56;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "TRUSTED_PROXIES contains `{0}`. Use IP addresses or networks separated by commas, such as \
     `127.0.0.1, 10.0.5.0/24, fd00::5`. Host names and networks with every address (`/0`) are not \
     supported."
)]
pub struct TrustedProxiesError(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Network {
    address: IpAddr,
    prefix: u32,
}

impl Network {
    fn parse(text: &str) -> Option<Self> {
        let (address, prefix) = match text.split_once('/') {
            Some((address, prefix)) => (address, Some(prefix.parse::<u8>().ok()?)),
            None => (text, None),
        };
        let written: IpAddr = address.parse().ok()?;
        let address = written.to_canonical();
        let (bits, written_bits) = (bits(address), bits(written));
        let prefix = match prefix {
            // An IPv4 address written as IPv6 (`::ffff:10.0.0.0/104`)
            Some(prefix) => u32::from(prefix).checked_sub(written_bits - bits)?,
            None => bits,
        };
        (1..=bits)
            .contains(&prefix)
            .then_some(Self { address, prefix })
    }

    fn contains(self, address: IpAddr) -> bool {
        first_address(address, self.prefix) == first_address(self.address, self.prefix)
    }
}

fn bits(address: IpAddr) -> u32 {
    if address.is_ipv4() {
        32
    } else {
        128
    }
}

/// The first address of the network of `address` with `prefix` bits.
fn first_address(address: IpAddr, prefix: u32) -> IpAddr {
    match address {
        IpAddr::V4(v4) => {
            let mask = u32::MAX.checked_shl(32 - prefix.min(32)).unwrap_or(0);
            IpAddr::from((u32::from(v4) & mask).to_be_bytes())
        }
        IpAddr::V6(v6) => {
            let mask = u128::MAX.checked_shl(128 - prefix.min(128)).unwrap_or(0);
            IpAddr::V6(Ipv6Addr::from(u128::from(v6) & mask))
        }
    }
}

/// The client that sent a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientAddress {
    /// The address, or the first one of its network for IPv6.
    pub network: IpAddr,
    /// Whether this is the address of a proxy that other clients use, too.
    pub is_shared: bool,
}

impl ClientAddress {
    fn new(address: IpAddr, is_shared: bool) -> Self {
        let network = match address {
            IpAddr::V4(_) => address,
            IpAddr::V6(_) => first_address(address, IPV6_CLIENT_PREFIX),
        };
        Self { network, is_shared }
    }
}

/// The checked setting `TRUSTED_PROXIES`.
#[derive(Debug)]
pub struct TrustedProxies {
    /// `None` when unset.
    networks: Option<Vec<Network>>,
    /// Clients can cause the warning, so it must not fill the log.
    warning: Once,
}

impl TrustedProxies {
    /// An empty setting counts as unset.
    pub fn new(setting: Option<&str>) -> Result<Self, TrustedProxiesError> {
        let networks = setting
            .filter(|setting| !setting.trim().is_empty())
            .map(|setting| {
                setting
                    .split(',')
                    .map(str::trim)
                    .map(|entry| {
                        Network::parse(entry).ok_or_else(|| TrustedProxiesError(entry.to_string()))
                    })
                    .collect()
            })
            .transpose()?;
        Ok(Self {
            networks,
            warning: Once::new(),
        })
    }

    /// `peer` is the other end of the connection. Clients can send any header, so only those of
    /// trusted proxies count.
    fn client(&self, peer: IpAddr, headers: &HeaderMap) -> ClientAddress {
        let peer = peer.to_canonical();
        let has_proxy_header = PROXY_HEADERS.iter().any(|name| headers.contains_key(*name));

        let Some(networks) = &self.networks else {
            if has_proxy_header {
                self.warn(
                    peer,
                    "TRUSTED_PROXIES is not set, but requests come through a reverse proxy. Failed \
                     logins cannot be limited for each client. Set it to the address of the proxy",
                );
            }
            // A proxy is nearly always on the same computer or network. From elsewhere, the header
            // is more likely an attempt to get around the limit.
            return ClientAddress::new(peer, has_proxy_header && is_local(peer));
        };

        let is_trusted = |address: IpAddr| networks.iter().any(|network| network.contains(address));
        if !is_trusted(peer) {
            if has_proxy_header {
                self.warn(
                    peer,
                    "A request with the headers of a reverse proxy came from an address that is \
                     not in TRUSTED_PROXIES. If it is your proxy, add it",
                );
            }
            return ClientAddress::new(peer, false);
        }

        // Each proxy adds the address it was reached from at the end, so everything before the
        // last address that is not a trusted proxy may be forged
        let mut nearest = peer;
        for value in headers.get_all(FORWARDED_FOR).iter().rev() {
            for entry in value.to_str().unwrap_or_default().rsplit(',') {
                let Some(address) = parse_forwarded(entry) else {
                    return self.unknown_client(nearest);
                };
                if !is_trusted(address) {
                    return ClientAddress::new(address, false);
                }
                nearest = address;
            }
        }
        self.unknown_client(nearest)
    }

    /// A trusted proxy did not tell which client it forwards.
    fn unknown_client(&self, proxy: IpAddr) -> ClientAddress {
        self.warn(
            proxy,
            "A proxy in TRUSTED_PROXIES does not send the address of the client in \
             X-Forwarded-For. Failed logins cannot be limited for each client",
        );
        ClientAddress::new(proxy, true)
    }

    fn warn(&self, proxy: IpAddr, message: &str) {
        self.warning
            .call_once(|| tracing::warn!(address = %proxy, "{message}"));
    }
}

fn is_local(address: IpAddr) -> bool {
    let is_link_local = match address {
        IpAddr::V4(v4) => v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_unicast_link_local(),
    };
    is_link_local || classify_address(address) == AddressClass::Local
}

/// Reads an entry of `X-Forwarded-For`. Some proxies add the port.
fn parse_forwarded(entry: &str) -> Option<IpAddr> {
    let entry = entry.trim();
    entry
        .parse::<IpAddr>()
        .or_else(|_| entry.parse::<SocketAddr>().map(|address| address.ip()))
        .ok()
        .map(|address| address.to_canonical())
}

impl FromRequestParts<AppState> for ClientAddress {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let ConnectInfo(peer) = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .ok_or_else(|| ApiError::internal("The address of the client is missing"))?;
        Ok(state.trusted_proxies.client(peer.ip(), &parts.headers))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::{HeaderName, HeaderValue};

    fn client(
        setting: Option<&str>,
        peer: &str,
        headers: &[(&'static str, &'static str)],
    ) -> (String, bool) {
        let mut map = HeaderMap::new();
        for (name, value) in headers {
            map.append(
                HeaderName::from_static(name),
                HeaderValue::from_static(value),
            );
        }
        let client = TrustedProxies::new(setting)
            .expect("valid setting")
            .client(peer.parse().expect("address"), &map);
        (client.network.to_string(), client.is_shared)
    }

    fn known(address: &str) -> (String, bool) {
        (address.to_string(), false)
    }

    fn shared(address: &str) -> (String, bool) {
        (address.to_string(), true)
    }

    #[test]
    fn wrong_settings_are_errors() {
        for wrong in [
            "nginx",
            "true",
            "*",
            "10.0.0",
            "10.0.0.0/33",
            "10.0.0.0/-1",
            "10.0.0.0/",
            "0.0.0.0/0",
            "::/0",
            "fd00::/129",
            "::ffff:10.0.0.0/8",
            "127.0.0.1:80",
            "10.0.0.1 10.0.0.2",
        ] {
            assert_eq!(
                TrustedProxies::new(Some(&format!("127.0.0.1,{wrong}"))).err(),
                Some(TrustedProxiesError(wrong.to_string()))
            );
        }
        assert!(TrustedProxies::new(Some("127.0.0.1,")).is_err());
    }

    #[test]
    fn matches_addresses_and_networks() {
        let setting = "127.0.0.1, 10.1.2.3/8 ,::1,fd00:1::/32,::ffff:192.168.7.0/120";
        let proxies = TrustedProxies::new(Some(setting)).expect("valid setting");
        let is_trusted = |address: &str| {
            let address: IpAddr = address.parse().expect("address");
            let networks = proxies.networks.as_ref().expect("networks");
            networks.iter().any(|network| network.contains(address))
        };
        for trusted in [
            "127.0.0.1",
            "10.255.0.1",
            "::1",
            "fd00:1:ffff::9",
            "192.168.7.200",
        ] {
            assert!(is_trusted(trusted), "{trusted}");
        }
        for other in ["127.0.0.2", "11.0.0.1", "::2", "fd00:2::1", "192.168.8.1"] {
            assert!(!is_trusted(other), "{other}");
        }
    }

    #[test]
    fn without_the_setting_headers_only_show_that_there_is_a_proxy() {
        let forwarded = [(FORWARDED_FOR, "198.51.100.1")];
        for unset in [None, Some(""), Some(" ")] {
            assert_eq!(client(unset, "8.8.8.8", &[]), known("8.8.8.8"));
            assert_eq!(client(unset, "172.18.0.1", &[]), known("172.18.0.1"));
            for proxy in ["127.0.0.1", "172.18.0.5", "::ffff:10.0.0.1"] {
                let address = proxy.trim_start_matches("::ffff:");
                assert_eq!(client(unset, proxy, &forwarded), shared(address));
            }
            assert_eq!(client(unset, "::1", &[("via", "1.1 proxy")]), shared("::"));
            assert_eq!(client(unset, "fe80::1", &forwarded), shared("fe80::"));
            // Forged by a client on the internet
            assert_eq!(client(unset, "8.8.8.8", &forwarded), known("8.8.8.8"));
        }
    }

    #[test]
    fn headers_of_others_are_ignored() {
        let forged = [(FORWARDED_FOR, "198.51.100.1"), ("x-real-ip", "1.1.1.1")];
        for peer in ["8.8.8.8", "192.168.1.9"] {
            assert_eq!(client(Some("127.0.0.1"), peer, &forged), known(peer));
        }
    }

    #[test]
    fn a_trusted_proxy_tells_the_client() {
        let from = |forwarded| {
            client(
                Some("127.0.0.1,10.0.0.0/8"),
                "::ffff:127.0.0.1",
                &[(FORWARDED_FOR, forwarded)],
            )
        };
        for (forwarded, address) in [
            ("198.51.100.1", "198.51.100.1"),
            // The client forged everything before its own address
            ("1.1.1.1, 198.51.100.1", "198.51.100.1"),
            ("127.0.0.1,198.51.100.1", "198.51.100.1"),
            ("garbage, 198.51.100.1", "198.51.100.1"),
            // Several proxies in a row
            ("1.1.1.1, 198.51.100.1, 10.0.0.2, 10.0.0.3", "198.51.100.1"),
            // Notations
            ("198.51.100.1:5000", "198.51.100.1"),
            ("::ffff:198.51.100.1", "198.51.100.1"),
            ("2001:db8:1:2ff:3::4", "2001:db8:1:200::"),
            ("[2001:db8:1:2ff:3::4]:5000", "2001:db8:1:200::"),
        ] {
            assert_eq!(from(forwarded), known(address), "{forwarded}");
        }
    }

    #[test]
    fn repeated_headers_count_as_one_list() {
        let headers = [
            (FORWARDED_FOR, "1.1.1.1"),
            (FORWARDED_FOR, "198.51.100.1, 10.0.0.2"),
            (FORWARDED_FOR, "10.0.0.3"),
        ];
        assert_eq!(
            client(Some("10.0.0.0/8"), "10.0.0.4", &headers),
            known("198.51.100.1")
        );
    }

    #[test]
    fn a_trusted_proxy_that_names_no_client_is_shared() {
        let setting = Some("127.0.0.1,10.0.0.0/8");
        assert_eq!(client(setting, "127.0.0.1", &[]), shared("127.0.0.1"));
        for (forwarded, nearest) in [
            ("", "127.0.0.1"),
            ("unknown", "127.0.0.1"),
            ("198.51.100.1, unknown, 10.0.0.2", "10.0.0.2"),
            ("10.0.0.2", "10.0.0.2"),
        ] {
            let headers = [(FORWARDED_FOR, forwarded)];
            assert_eq!(client(setting, "127.0.0.1", &headers), shared(nearest));
        }
    }
}
