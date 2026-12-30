//! Pinned-IP HTTP networking core enforcing origin-separated SSRF policy and redirect re-checks.
//!
//! Security invariants:
//! - Every hostname is resolved **once** via [`DnsResolver`].
//! - For [`RequestOrigin::PublicPage`], **every** returned IP address is checked via
//!   [`sextant_net_policy::check_resolved_addrs`] before any socket is opened (fail closed).
//! - The TCP connection is established directly to the **checked, pinned [`IpAddr`]**
//!   (never re-resolving by hostname in the HTTP client), preventing DNS rebinding / TOCTOU.
//! - Every redirect hop re-validates scheme, hop limit, and re-pins the new target's IP.
//! - Only replay-safe methods (`GET`/`HEAD`) are accepted by [`fetch_pinned_http`].

use std::collections::HashMap;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};

use sextant_net_policy::{
    PolicyError, check_replay_safe, check_resolved_addrs, is_allowed_download_scheme,
};

/// Maximum response body size (16 MiB) read by the synchronous M3 foundation client.
pub const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

/// Distinguishes user-typed navigation (may access local dev servers) from public-page requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestOrigin {
    /// Explicitly typed by the user in the address bar; private/local addresses allowed.
    UserTyped,
    /// Initiated by a public web page, subresource, redirect, or web download; private/local
    /// addresses are strictly blocked.
    PublicPage,
}

/// Abstract DNS resolver returning candidate IP addresses for a hostname.
pub trait DnsResolver {
    /// Resolves `host` to one or more IP addresses.
    fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, NetError>;
}

/// Deterministic in-memory resolver for testing DNS pinning and rebinding scenarios.
#[derive(Debug, Default)]
pub struct StaticResolver {
    records: HashMap<String, Vec<IpAddr>>,
}

impl StaticResolver {
    /// Creates an empty [`StaticResolver`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts a DNS record for `host`.
    pub fn insert(&mut self, host: impl Into<String>, addrs: Vec<IpAddr>) {
        self.records.insert(host.into().to_ascii_lowercase(), addrs);
    }
}

impl DnsResolver for StaticResolver {
    fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, NetError> {
        let key = host.to_ascii_lowercase();
        self.records
            .get(&key)
            .cloned()
            .ok_or_else(|| NetError::DnsFailure(format!("no record for {host}")))
    }
}

/// Response returned by [`fetch_pinned_http`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// HTTP status code (e.g. `200`).
    pub status: u16,
    /// Response body bytes.
    pub body: Vec<u8>,
    /// The exact pinned IP address that the TCP socket connected to.
    pub connected_ip: IpAddr,
}

/// Errors produced by [`validate_and_pin`] and [`fetch_pinned_http`].
#[derive(Debug)]
pub enum NetError {
    /// URL could not be parsed.
    InvalidUrl(String),
    /// Request blocked by [`sextant_net_policy`].
    Policy(PolicyError),
    /// DNS lookup failed.
    DnsFailure(String),
    /// Redirect hop lacked a `Location` header or exceeded `max_hops`.
    RedirectError(String),
    /// Response exceeded [`MAX_RESPONSE_BYTES`] or was malformed.
    InvalidResponse(String),
    /// Underlying socket I/O error.
    Io(io::Error),
    /// TLS transport is not yet wired in the synchronous M3 foundation layer.
    TlsNotYetImplemented,
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUrl(m) => write!(f, "invalid URL: {m}"),
            Self::Policy(e) => write!(f, "network policy rejected request: {e:?}"),
            Self::DnsFailure(m) => write!(f, "DNS lookup failed: {m}"),
            Self::RedirectError(m) => write!(f, "redirect error: {m}"),
            Self::InvalidResponse(m) => write!(f, "invalid HTTP response: {m}"),
            Self::Io(e) => write!(f, "network I/O error: {e}"),
            Self::TlsNotYetImplemented => {
                f.write_str("HTTPS/TLS transport will be wired with rustls in the next M3 step")
            }
        }
    }
}

impl std::error::Error for NetError {}

impl From<PolicyError> for NetError {
    fn from(value: PolicyError) -> Self {
        Self::Policy(value)
    }
}

impl From<io::Error> for NetError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedUrl {
    scheme: String,
    host: String,
    port: u16,
    path_and_query: String,
}

fn parse_url(url: &str) -> Result<ParsedUrl, NetError> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| NetError::InvalidUrl("missing scheme".to_owned()))?;
    let scheme_lower = scheme.to_ascii_lowercase();
    if !is_allowed_download_scheme(&scheme_lower) {
        return Err(NetError::Policy(PolicyError::DisallowedScheme(
            scheme_lower,
        )));
    }
    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') {
        return Err(NetError::InvalidUrl("invalid authority".to_owned()));
    }
    let default_port = if scheme_lower == "https" { 443 } else { 80 };
    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let (h, after) = bracketed
            .split_once(']')
            .ok_or_else(|| NetError::InvalidUrl("unclosed IPv6 literal".to_owned()))?;
        let p = if let Some(port_str) = after.strip_prefix(':') {
            port_str
                .parse::<u16>()
                .map_err(|_| NetError::InvalidUrl("invalid port".to_owned()))?
        } else {
            default_port
        };
        (h.to_owned(), p)
    } else if let Some((h, port_str)) = authority.rsplit_once(':') {
        let p = port_str
            .parse::<u16>()
            .map_err(|_| NetError::InvalidUrl("invalid port".to_owned()))?;
        (h.to_owned(), p)
    } else {
        (authority.to_owned(), default_port)
    };
    if host.is_empty() {
        return Err(NetError::InvalidUrl("empty host".to_owned()));
    }
    Ok(ParsedUrl {
        scheme: scheme_lower,
        host,
        port,
        path_and_query: path_and_query.to_owned(),
    })
}

/// Resolves `host`, applies origin-separated SSRF policy, and returns the single pinned [`IpAddr`]
/// that the socket **must** connect to.
pub fn validate_and_pin(
    scheme: &str,
    host: &str,
    origin: RequestOrigin,
    resolver: &dyn DnsResolver,
) -> Result<IpAddr, NetError> {
    if !is_allowed_download_scheme(scheme) {
        return Err(NetError::Policy(PolicyError::DisallowedScheme(
            scheme.to_owned(),
        )));
    }
    let addrs = if let Ok(ip) = host.parse::<IpAddr>() {
        vec![ip]
    } else {
        resolver.resolve(host)?
    };
    if addrs.is_empty() {
        return Err(NetError::Policy(PolicyError::EmptyDnsResolution));
    }
    match origin {
        RequestOrigin::PublicPage => {
            check_resolved_addrs(scheme, &addrs)?;
        }
        RequestOrigin::UserTyped => {
            // User-typed omnibox navigations are explicitly permitted to reach local addresses.
        }
    }
    Ok(addrs[0])
}

/// Performs an HTTP `GET`/`HEAD` request connecting **only** to the pre-checked, pinned IP,
/// re-validating and re-pinning every redirect hop up to `max_redirects`.
pub fn fetch_pinned_http(
    url: &str,
    method: &str,
    origin: RequestOrigin,
    resolver: &dyn DnsResolver,
    max_redirects: usize,
) -> Result<HttpResponse, NetError> {
    check_replay_safe(method)?;
    let mut current_url = url.to_owned();
    let mut hops = 0usize;

    loop {
        let parsed = parse_url(&current_url)?;
        let pinned_ip = validate_and_pin(&parsed.scheme, &parsed.host, origin, resolver)?;
        if parsed.scheme == "https" {
            return Err(NetError::TlsNotYetImplemented);
        }

        // Connect strictly to the checked `SocketAddr` — never by hostname!
        let sock_addr = SocketAddr::new(pinned_ip, parsed.port);
        let mut stream = TcpStream::connect(sock_addr)?;
        let req = format!(
            "{} {} HTTP/1.1\r\nHost: {}:{}\r\nConnection: close\r\n\r\n",
            method.to_ascii_uppercase(),
            parsed.path_and_query,
            parsed.host,
            parsed.port
        );
        stream.write_all(req.as_bytes())?;
        stream.flush()?;

        let mut raw = Vec::new();
        stream
            .take((MAX_RESPONSE_BYTES + 1) as u64)
            .read_to_end(&mut raw)?;
        if raw.len() > MAX_RESPONSE_BYTES {
            return Err(NetError::InvalidResponse(
                "response exceeded MAX_RESPONSE_BYTES".to_owned(),
            ));
        }

        let Some(split) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
            return Err(NetError::InvalidResponse(
                "missing header terminator".to_owned(),
            ));
        };
        let header_text = String::from_utf8_lossy(&raw[..split]);
        let body = raw[split + 4..].to_vec();

        let mut lines = header_text.lines();
        let status_line = lines
            .next()
            .ok_or_else(|| NetError::InvalidResponse("missing status line".to_owned()))?;
        let status: u16 = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| NetError::InvalidResponse("invalid status code".to_owned()))?;

        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hops >= max_redirects {
                return Err(NetError::RedirectError("too many redirects".to_owned()));
            }
            let location = lines
                .find_map(|line| {
                    let (k, v) = line.split_once(':')?;
                    k.trim().eq_ignore_ascii_case("location").then(|| v.trim())
                })
                .ok_or_else(|| {
                    NetError::RedirectError("redirect response missing Location header".to_owned())
                })?;
            hops += 1;
            current_url = location.to_owned();
            continue;
        }

        return Ok(HttpResponse {
            status,
            body,
            connected_ip: pinned_ip,
        });
    }
}
