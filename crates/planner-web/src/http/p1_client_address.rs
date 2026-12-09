//! P1 client IP and scheme from trusted proxies (SE6; security.md, Reverse proxy and client
//! address).
//!
//! The TCP peer is trusted when it lies in one of the CIDR ranges of
//! `PLANNER_TRUSTED_PROXIES`, which `planner-server` loads and passes as [`TrustedProxies`].
//!
//! * Client IP: for a trusted peer, `X-Forwarded-For` is walked from right to left, skipping
//!   trusted addresses; the first untrusted address is the client; if there is none, the peer.
//!   For an untrusted peer both forwarded headers are ignored and the client is the peer.
//! * Scheme: the last `X-Forwarded-Proto` value from a trusted peer; `http` otherwise.
//! * Direct loopback: the peer is a loopback address and the request has no `X-Forwarded-For`
//!   header, which a proxy always appends (security.md, CLI tokens; the P3 exception).
//!
//! [`client_info`] is the middleware that resolves a request once and stores the [`ClientInfo`]
//! in its extensions; the [`ClientInfo`] extractor reads it there, and P2, P3 and P7 use it.

use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::str::FromStr;
use std::sync::Arc;

use axum::extract::{ConnectInfo, FromRequestParts, Request, State};
use axum::http::header::HeaderName;
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

/// `X-Forwarded-For` (de facto header, security.md).
pub static X_FORWARDED_FOR: HeaderName = HeaderName::from_static("x-forwarded-for");
/// `X-Forwarded-Proto` (de facto header, security.md).
pub static X_FORWARDED_PROTO: HeaderName = HeaderName::from_static("x-forwarded-proto");

/// One CIDR range: an address and a prefix length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cidr {
    network: IpAddr,
    prefix: u8,
}

/// A CIDR range that does not parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CidrParseError(String);

impl fmt::Display for CidrParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid CIDR range `{}`", self.0)
    }
}

impl std::error::Error for CidrParseError {}

impl Cidr {
    /// True when `ip` lies in the range. An IPv4-mapped IPv6 address is compared as IPv4.
    #[must_use]
    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self.network, ip.to_canonical()) {
            (IpAddr::V4(network), IpAddr::V4(ip)) => {
                let mask = u32::MAX
                    .checked_shl(32 - u32::from(self.prefix))
                    .unwrap_or(0);
                u32::from(network) & mask == u32::from(ip) & mask
            }
            (IpAddr::V6(network), IpAddr::V6(ip)) => {
                let mask = u128::MAX
                    .checked_shl(128 - u32::from(self.prefix))
                    .unwrap_or(0);
                u128::from(network) & mask == u128::from(ip) & mask
            }
            _ => false,
        }
    }
}

impl FromStr for Cidr {
    type Err = CidrParseError;

    /// `<address>/<prefix>`, or a bare address as a single-host range.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let error = || CidrParseError(s.to_owned());
        let s = s.trim();
        let (address, prefix) = match s.split_once('/') {
            Some((address, prefix)) => (address, Some(prefix)),
            None => (s, None),
        };
        let network = address
            .parse::<IpAddr>()
            .map_err(|_| error())?
            .to_canonical();
        let max = if network.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            Some(prefix) if !prefix.is_empty() && prefix.bytes().all(|b| b.is_ascii_digit()) => {
                prefix.parse::<u8>().map_err(|_| error())?
            }
            Some(_) => return Err(error()),
            None => max,
        };
        if prefix > max {
            return Err(error());
        }
        Ok(Self { network, prefix })
    }
}

/// The trusted proxies of `PLANNER_TRUSTED_PROXIES` (operations.md, Configuration; O7).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustedProxies {
    ranges: Vec<Cidr>,
}

impl TrustedProxies {
    /// The given ranges.
    #[must_use]
    pub fn new(ranges: impl IntoIterator<Item = Cidr>) -> Self {
        Self {
            ranges: ranges.into_iter().collect(),
        }
    }

    /// True when `ip` lies in one of the ranges.
    #[must_use]
    pub fn contains(&self, ip: IpAddr) -> bool {
        self.ranges.iter().any(|range| range.contains(ip))
    }
}

impl FromStr for TrustedProxies {
    type Err = CidrParseError;

    /// A comma-separated list of CIDR ranges, the form of `PLANNER_TRUSTED_PROXIES`; empty
    /// entries are ignored.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.split(',')
            .filter(|entry| !entry.trim().is_empty())
            .map(Cidr::from_str)
            .collect::<Result<Vec<_>, _>>()
            .map(Self::new)
    }
}

/// The scheme the client used (security.md, Reverse proxy and client address).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scheme {
    /// `http`, also the scheme of any request without a trusted `X-Forwarded-Proto: https`.
    Http,
    /// `https`, from the last `X-Forwarded-Proto` of a trusted peer.
    Https,
}

/// The resolved client of a request (P1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientInfo {
    /// The client IP, for rate limiting (P2) and logs (P7).
    pub ip: IpAddr,
    /// The scheme, for the HTTPS check on tokens (P3).
    pub scheme: Scheme,
    /// The peer is a loopback address and the request has no `X-Forwarded-For` (P3 exception).
    pub direct_loopback: bool,
}

impl ClientInfo {
    /// Resolves the client of a request from its TCP `peer` and its `headers`.
    #[must_use]
    pub fn resolve(peer: SocketAddr, headers: &HeaderMap, trusted: &TrustedProxies) -> Self {
        let peer = peer.ip().to_canonical();
        let has_forwarded_for = headers.contains_key(&X_FORWARDED_FOR);
        let direct_loopback = peer.is_loopback() && !has_forwarded_for;
        if !trusted.contains(peer) {
            return Self {
                ip: peer,
                scheme: Scheme::Http,
                direct_loopback,
            };
        }
        Self {
            ip: forwarded_client(headers, trusted).unwrap_or(peer),
            scheme: forwarded_scheme(headers),
            direct_loopback,
        }
    }
}

/// The first untrusted address of `X-Forwarded-For`, walked from right to left across every
/// field line in order. An entry that is not an IP address ends the walk with no client, so
/// the caller falls back to the peer: no entry left of a malformed one is believed.
fn forwarded_client(headers: &HeaderMap, trusted: &TrustedProxies) -> Option<IpAddr> {
    let entries: Vec<&str> = headers
        .get_all(&X_FORWARDED_FOR)
        .iter()
        .map(|value| value.to_str().ok())
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .flat_map(|value| value.split(','))
        .collect();
    for entry in entries.into_iter().rev() {
        let ip = parse_forwarded_ip(entry.trim())?;
        if !trusted.contains(ip) {
            return Some(ip);
        }
    }
    None
}

/// An `X-Forwarded-For` entry: an IPv4 or IPv6 address, the latter optionally in brackets.
fn parse_forwarded_ip(entry: &str) -> Option<IpAddr> {
    let entry = entry
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(entry);
    entry.parse::<IpAddr>().ok().map(|ip| ip.to_canonical())
}

/// The last `X-Forwarded-Proto` value: the last element of the last field line.
fn forwarded_scheme(headers: &HeaderMap) -> Scheme {
    let last = headers
        .get_all(&X_FORWARDED_PROTO)
        .iter()
        .next_back()
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.rsplit(',').next())
        .map(str::trim);
    match last {
        Some(value) if value.eq_ignore_ascii_case("https") => Scheme::Https,
        _ => Scheme::Http,
    }
}

/// Middleware: resolves the [`ClientInfo`] of the request from its `ConnectInfo<SocketAddr>`
/// and stores it in the request extensions. Installed outermost, before P2 and P7.
///
/// The listener must be served with `into_make_service_with_connect_info::<SocketAddr>()`; a
/// request without the peer address is a wiring defect, answered 500 and logged at ERROR.
pub async fn client_info(
    State(trusted): State<Arc<TrustedProxies>>,
    mut request: Request,
    next: Next,
) -> Response {
    let Some(ConnectInfo(peer)) = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .copied()
    else {
        tracing::error!("request without ConnectInfo<SocketAddr>: P1 cannot resolve the client");
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let info = ClientInfo::resolve(peer, request.headers(), &trusted);
    request.extensions_mut().insert(info);
    next.run(request).await
}

impl<S: Send + Sync> FromRequestParts<S> for ClientInfo {
    type Rejection = Response;

    /// The [`ClientInfo`] stored by [`client_info`]; its absence is a wiring defect (500).
    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(parts.extensions.get::<Self>().copied().ok_or_else(|| {
            tracing::error!("ClientInfo extractor used without the P1 middleware");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn trusted() -> TrustedProxies {
        "127.0.0.1/32,::1/128,10.0.0.0/8".parse().unwrap()
    }

    fn headers(pairs: &[(&HeaderName, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append((*name).clone(), HeaderValue::from_str(value).unwrap());
        }
        map
    }

    fn peer(ip: &str) -> SocketAddr {
        SocketAddr::new(ip.parse().unwrap(), 50_000)
    }

    #[test]
    fn cidr_parsing_and_matching() {
        let range: Cidr = "192.168.1.0/24".parse().unwrap();
        assert!(range.contains("192.168.1.77".parse().unwrap()));
        assert!(!range.contains("192.168.2.1".parse().unwrap()));
        assert!(range.contains("::ffff:192.168.1.5".parse().unwrap()));
        let all: Cidr = "0.0.0.0/0".parse().unwrap();
        assert!(all.contains("8.8.8.8".parse().unwrap()));
        assert!(!all.contains("::2".parse().unwrap()));
        let host: Cidr = "fd00::1".parse().unwrap();
        assert!(host.contains("fd00::1".parse().unwrap()));
        assert!(!host.contains("fd00::2".parse().unwrap()));
        for bad in [
            "",
            "10.0.0.0/33",
            "::/129",
            "10.0.0.0/",
            "10.0.0.0/+8",
            "x/8",
        ] {
            assert!(bad.parse::<Cidr>().is_err(), "{bad}");
        }
    }

    #[test]
    fn untrusted_peer_ignores_forwarded_headers() {
        let h = headers(&[(&X_FORWARDED_FOR, "1.2.3.4"), (&X_FORWARDED_PROTO, "https")]);
        let info = ClientInfo::resolve(peer("203.0.113.9"), &h, &trusted());
        assert_eq!(info.ip, "203.0.113.9".parse::<IpAddr>().unwrap());
        assert_eq!(info.scheme, Scheme::Http);
        assert!(!info.direct_loopback);
    }

    #[test]
    fn trusted_peer_walks_right_to_left_skipping_trusted() {
        let h = headers(&[
            (&X_FORWARDED_FOR, "6.6.6.6, 198.51.100.1"),
            (&X_FORWARDED_FOR, "10.1.1.1"),
            (&X_FORWARDED_PROTO, "http, https"),
        ]);
        let info = ClientInfo::resolve(peer("10.0.0.2"), &h, &trusted());
        assert_eq!(info.ip, "198.51.100.1".parse::<IpAddr>().unwrap());
        assert_eq!(info.scheme, Scheme::Https);
        assert!(!info.direct_loopback);
    }

    #[test]
    fn trusted_peer_without_untrusted_entry_is_the_client() {
        let h = headers(&[(&X_FORWARDED_FOR, "10.2.2.2")]);
        let info = ClientInfo::resolve(peer("10.0.0.2"), &h, &trusted());
        assert_eq!(info.ip, "10.0.0.2".parse::<IpAddr>().unwrap());
        assert_eq!(info.scheme, Scheme::Http);
    }

    #[test]
    fn malformed_entry_falls_back_to_the_peer() {
        let h = headers(&[(&X_FORWARDED_FOR, "1.2.3.4, garbage")]);
        let info = ClientInfo::resolve(peer("10.0.0.2"), &h, &trusted());
        assert_eq!(info.ip, "10.0.0.2".parse::<IpAddr>().unwrap());
        let h = headers(&[(&X_FORWARDED_FOR, "[2001:db8::1]")]);
        let info = ClientInfo::resolve(peer("10.0.0.2"), &h, &trusted());
        assert_eq!(info.ip, "2001:db8::1".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn direct_loopback_needs_a_loopback_peer_and_no_forwarded_for() {
        let none = HeaderMap::new();
        assert!(ClientInfo::resolve(peer("127.0.0.1"), &none, &trusted()).direct_loopback);
        assert!(ClientInfo::resolve(peer("::1"), &none, &trusted()).direct_loopback);
        assert!(
            ClientInfo::resolve(peer("::ffff:127.0.0.1"), &none, &TrustedProxies::default())
                .direct_loopback
        );
        let proxied = headers(&[(&X_FORWARDED_FOR, "198.51.100.1")]);
        assert!(!ClientInfo::resolve(peer("127.0.0.1"), &proxied, &trusted()).direct_loopback);
        assert!(!ClientInfo::resolve(peer("10.0.0.2"), &none, &trusted()).direct_loopback);
    }

    #[test]
    fn scheme_is_case_insensitive_and_last_wins() {
        let h = headers(&[(&X_FORWARDED_PROTO, "https"), (&X_FORWARDED_PROTO, "HTTP")]);
        assert_eq!(
            ClientInfo::resolve(peer("127.0.0.1"), &h, &trusted()).scheme,
            Scheme::Http
        );
        let h = headers(&[(&X_FORWARDED_PROTO, "HTTPS")]);
        assert_eq!(
            ClientInfo::resolve(peer("127.0.0.1"), &h, &trusted()).scheme,
            Scheme::Https
        );
    }
}
