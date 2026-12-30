//! **EXPERIMENTAL** minimal `https://` URL preview fetcher for `sextant-view`.
//!
//! Added as a one-time exception to milestone order (recorded in `STATUS.md`).
//! - Accepts **only `https://`** URLs (no `http://` downgrade on redirects).
//! - Validates TLS certificates against the OS native root store via `rustls` +
//!   `rustls-native-certs`.
//! - Resolves DNS, rejects private/local/loopback/mapped IP addresses via `sextant-net-policy`,
//!   and connects **strictly to the checked, pinned `SocketAddr`**.
//! - Enforces redirect hop limits, per-response byte limits (including chunked encoding), and
//!   socket timeouts.
//! - Fetches HTML and linked `<link rel="stylesheet" href="...">` CSS only.
//! - **No JavaScript, no cookies (`Set-Cookie` ignored), no forms.**
//!
//! Pure safe Rust — zero `unsafe` blocks.

use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use sextant_html::NodeData;
use sextant_net_policy::{PolicyError, RedirectHopGuard, check_resolved_addrs};
use url::Url;

/// Limits applied to every experimental `https://` preview fetch.
#[derive(Debug, Clone)]
pub struct PreviewLimits {
    /// Maximum HTML response size in bytes.
    pub max_html_bytes: usize,
    /// Maximum size per linked CSS stylesheet in bytes.
    pub max_css_bytes: usize,
    /// Maximum number of linked stylesheets to fetch.
    pub max_stylesheets: usize,
    /// Maximum number of redirect hops per resource.
    pub max_redirects: usize,
    /// Connect / read / write timeout per socket.
    pub timeout: Duration,
}

impl Default for PreviewLimits {
    fn default() -> Self {
        Self {
            max_html_bytes: 2 * 1024 * 1024,
            max_css_bytes: 1024 * 1024,
            max_stylesheets: 8,
            max_redirects: 5,
            timeout: Duration::from_secs(10),
        }
    }
}

/// Errors produced by the experimental `https://` preview fetcher.
#[derive(Debug)]
pub enum PreviewError {
    /// Only `https://` URLs are accepted.
    UnsupportedScheme(String),
    /// URL could not be parsed or lacked a host.
    InvalidUrl(String),
    /// Private/local address policy or redirect limit rejected the request.
    Policy(PolicyError),
    /// TLS configuration, certificate validation, or handshake error.
    Tls(String),
    /// Socket or DNS I/O error.
    Io(String),
    /// Response body exceeded configured size limit.
    ResponseTooLarge {
        /// Configured limit in bytes.
        limit: usize,
    },
    /// Non-2xx / non-redirect HTTP status code.
    BadHttpStatus(u16),
    /// Malformed HTTP response or header.
    HttpFormat(String),
    /// Too many redirect hops.
    TooManyRedirects,
}

impl std::fmt::Display for PreviewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedScheme(s) => write!(f, "unsupported URL scheme: {s} (only https://)"),
            Self::InvalidUrl(s) => write!(f, "invalid URL: {s}"),
            Self::Policy(e) => write!(f, "network policy rejected request: {e:?}"),
            Self::Tls(s) => write!(f, "TLS error: {s}"),
            Self::Io(s) => write!(f, "I/O error: {s}"),
            Self::ResponseTooLarge { limit } => {
                write!(f, "response exceeded limit of {limit} bytes")
            }
            Self::BadHttpStatus(code) => write!(f, "HTTP error status {code}"),
            Self::HttpFormat(s) => write!(f, "malformed HTTP response: {s}"),
            Self::TooManyRedirects => write!(f, "too many redirects"),
        }
    }
}

impl std::error::Error for PreviewError {}

/// Result of fetching an experimental `https://` preview.
#[derive(Debug, Clone)]
pub struct FetchedPreview {
    /// Final URL after following validated redirects.
    pub final_url: String,
    /// Raw fetched HTML body (UTF-8 lossy).
    pub html: String,
    /// HTML with fetched linked stylesheets injected as `<style>` blocks.
    pub inlined_html: String,
    /// Number of linked stylesheets successfully fetched and inlined.
    pub stylesheet_count: usize,
}

/// Validates that `url` uses `https://` and has a host.
pub fn validate_https_url(url_str: &str) -> Result<Url, PreviewError> {
    let url = Url::parse(url_str.trim()).map_err(|e| PreviewError::InvalidUrl(e.to_string()))?;
    if url.scheme() != "https" {
        return Err(PreviewError::UnsupportedScheme(url.scheme().to_owned()));
    }
    if url.host_str().is_none() {
        return Err(PreviewError::InvalidUrl("missing host".to_owned()));
    }
    Ok(url)
}

#[allow(deprecated)]
fn build_tls_config() -> Result<Arc<ClientConfig>, PreviewError> {
    let mut roots = RootCertStore::empty();
    let native = rustls_native_certs::load_native_certs();
    for cert in native.certs {
        let _ = roots.add(cert);
    }
    if roots.is_empty() {
        return Err(PreviewError::Tls(
            "no native TLS root certificates found on system".to_owned(),
        ));
    }
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|e| PreviewError::Tls(e.to_string()))?
            .with_root_certificates(roots)
            .with_no_client_auth();
    Ok(Arc::new(config))
}

fn resolve_and_check_ip(host: &str, port: u16) -> Result<SocketAddr, PreviewError> {
    let bare = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    let addrs: Vec<SocketAddr> = if let Ok(ip) = bare.parse::<IpAddr>() {
        vec![SocketAddr::new(ip, port)]
    } else {
        (bare, port)
            .to_socket_addrs()
            .map_err(|e| PreviewError::Io(e.to_string()))?
            .collect()
    };
    let ips: Vec<IpAddr> = addrs.iter().map(SocketAddr::ip).collect();
    check_resolved_addrs("https", &ips).map_err(PreviewError::Policy)?;
    addrs
        .into_iter()
        .next()
        .ok_or_else(|| PreviewError::Io("DNS returned no addresses".to_owned()))
}

fn read_bounded(stream: &mut impl Read, max_bytes: usize) -> Result<Vec<u8>, PreviewError> {
    let mut out = Vec::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if out.len().saturating_add(n) > max_bytes {
                    return Err(PreviewError::ResponseTooLarge { limit: max_bytes });
                }
                out.extend_from_slice(&buf[..n]);
            }
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(PreviewError::Io(e.to_string())),
        }
    }
    Ok(out)
}

fn decode_chunked_bounded(raw: &[u8], max_bytes: usize) -> Result<Vec<u8>, PreviewError> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() {
        let Some(rel_end) = raw[pos..].windows(2).position(|w| w == b"\r\n") else {
            return Err(PreviewError::HttpFormat(
                "unterminated chunk size line".to_owned(),
            ));
        };
        let line = std::str::from_utf8(&raw[pos..pos + rel_end])
            .map_err(|_| PreviewError::HttpFormat("non-UTF8 chunk size".to_owned()))?;
        let hex_size = line.split(';').next().unwrap_or("").trim();
        let chunk_len = usize::from_str_radix(hex_size, 16)
            .map_err(|_| PreviewError::HttpFormat("invalid chunk size".to_owned()))?;
        pos += rel_end + 2;
        if chunk_len == 0 {
            break;
        }
        if pos.saturating_add(chunk_len) > raw.len() {
            return Err(PreviewError::HttpFormat("truncated chunk body".to_owned()));
        }
        if out.len().saturating_add(chunk_len) > max_bytes {
            return Err(PreviewError::ResponseTooLarge { limit: max_bytes });
        }
        out.extend_from_slice(&raw[pos..pos + chunk_len]);
        pos += chunk_len;
        if raw.get(pos..pos + 2) == Some(b"\r\n") {
            pos += 2;
        }
    }
    Ok(out)
}

/// Parses raw HTTP/1.x response bytes into `(status, location, body)`.
pub fn parse_http_response(
    raw: &[u8],
    max_body_bytes: usize,
) -> Result<(u16, Option<String>, Vec<u8>), PreviewError> {
    let Some(header_end) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return Err(PreviewError::HttpFormat(
            "missing HTTP header terminator".to_owned(),
        ));
    };
    let head = std::str::from_utf8(&raw[..header_end])
        .map_err(|_| PreviewError::HttpFormat("non-UTF8 HTTP headers".to_owned()))?;
    let mut lines = head.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| PreviewError::HttpFormat("empty status line".to_owned()))?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| PreviewError::HttpFormat("invalid HTTP status code".to_owned()))?;

    let mut location = None;
    let mut is_chunked = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let key = name.trim().to_ascii_lowercase();
        let val = value.trim();
        if key == "location" {
            location = Some(val.to_owned());
        } else if key == "transfer-encoding" && val.to_ascii_lowercase().contains("chunked") {
            is_chunked = true;
        }
        // Explicitly ignore `Set-Cookie` — no cookies in experimental preview.
    }

    let body_slice = &raw[header_end + 4..];
    let body = if is_chunked {
        decode_chunked_bounded(body_slice, max_body_bytes)?
    } else {
        if body_slice.len() > max_body_bytes {
            return Err(PreviewError::ResponseTooLarge {
                limit: max_body_bytes,
            });
        }
        body_slice.to_vec()
    };
    Ok((status, location, body))
}

fn fetch_single_https(
    url: &Url,
    tls_config: &Arc<ClientConfig>,
    max_body_bytes: usize,
    timeout: Duration,
) -> Result<(u16, Option<String>, Vec<u8>), PreviewError> {
    let host = url
        .host_str()
        .ok_or_else(|| PreviewError::InvalidUrl("missing host".to_owned()))?;
    let port = url.port().unwrap_or(443);
    let checked_addr = resolve_and_check_ip(host, port)?;

    let tcp = TcpStream::connect_timeout(&checked_addr, timeout)
        .map_err(|e| PreviewError::Io(e.to_string()))?;
    let _ = tcp.set_read_timeout(Some(timeout));
    let _ = tcp.set_write_timeout(Some(timeout));

    let server_name =
        ServerName::try_from(host.to_owned()).map_err(|e| PreviewError::Tls(e.to_string()))?;
    let conn = ClientConnection::new(tls_config.clone(), server_name)
        .map_err(|e| PreviewError::Tls(e.to_string()))?;
    let mut tls = StreamOwned::new(conn, tcp);

    let mut path = url.path().to_owned();
    if path.is_empty() {
        path.push('/');
    }
    if let Some(q) = url.query() {
        path.push('?');
        path.push_str(q);
    }
    let host_header = match url.port() {
        Some(p) if p != 443 => format!("{host}:{p}"),
        _ => host.to_owned(),
    };
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host_header}\r\nUser-Agent: Sextant-Preview/0.1\r\nAccept: text/html,text/css;q=0.9,*/*;q=0.1\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n"
    );
    tls.write_all(req.as_bytes())
        .map_err(|e| PreviewError::Io(e.to_string()))?;
    tls.flush().map_err(|e| PreviewError::Io(e.to_string()))?;

    // Allow modest header overhead (64 KiB) above body limit.
    let raw = read_bounded(&mut tls, max_body_bytes.saturating_add(64 * 1024))?;
    parse_http_response(&raw, max_body_bytes)
}

fn fetch_with_redirects(
    initial_url: Url,
    tls_config: &Arc<ClientConfig>,
    max_body_bytes: usize,
    max_redirects: usize,
    timeout: Duration,
) -> Result<(Url, Vec<u8>), PreviewError> {
    let mut guard = RedirectHopGuard::new(max_redirects);
    let mut current = initial_url;
    loop {
        let (status, location, body) =
            fetch_single_https(&current, tls_config, max_body_bytes, timeout)?;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let loc = location
                .ok_or_else(|| PreviewError::HttpFormat("redirect without Location".to_owned()))?;
            let next = current
                .join(&loc)
                .map_err(|e| PreviewError::InvalidUrl(e.to_string()))?;
            if next.scheme() != "https" {
                return Err(PreviewError::UnsupportedScheme(next.scheme().to_owned()));
            }
            let host = next
                .host_str()
                .ok_or_else(|| PreviewError::InvalidUrl("redirect missing host".to_owned()))?;
            let port = next.port().unwrap_or(443);
            let addrs: Vec<SocketAddr> = (host, port)
                .to_socket_addrs()
                .map_err(|e| PreviewError::Io(e.to_string()))?
                .collect();
            let ips: Vec<IpAddr> = addrs.iter().map(SocketAddr::ip).collect();
            guard.check_redirect("https", &ips).map_err(|e| match e {
                PolicyError::TooManyRedirects { .. } => PreviewError::TooManyRedirects,
                other => PreviewError::Policy(other),
            })?;
            current = next;
            continue;
        }
        if !(200..300).contains(&status) {
            return Err(PreviewError::BadHttpStatus(status));
        }
        return Ok((current, body));
    }
}

/// Extracts up to `max_count` unique `https://` `<link rel="stylesheet" href="...">` URLs
/// in deterministic HTML document order.
#[must_use]
pub fn extract_stylesheet_urls(base_url: &Url, html: &str, max_count: usize) -> Vec<Url> {
    let doc = sextant_html::parse_html(html);
    let mut out = Vec::new();
    let mut stack = vec![doc.root()];
    while let Some(id) = stack.pop() {
        if out.len() >= max_count {
            break;
        }
        if matches!(doc.node_data(id), Some(NodeData::Element { tag, .. }) if tag.eq_ignore_ascii_case("link"))
        {
            let rel = doc.attr(id, "rel").unwrap_or("").to_ascii_lowercase();
            if rel.split_whitespace().any(|r| r == "stylesheet")
                && let Some(href) = doc.attr(id, "href")
                && let Ok(resolved) = base_url.join(href.trim())
                && resolved.scheme() == "https"
                && !out.contains(&resolved)
            {
                out.push(resolved);
            }
        }
        if let Some(node) = doc.arena().get(id) {
            for &cid in node.children.iter().rev() {
                stack.push(cid);
            }
        }
    }
    out
}

/// Injects fetched CSS stylesheets into `html` as `<style>` blocks (no JS/forms/cookies).
#[must_use]
pub fn inline_stylesheets(html: &str, css_blocks: &[String]) -> String {
    if css_blocks.is_empty() {
        return html.to_owned();
    }
    let mut injected = String::new();
    for css in css_blocks {
        injected.push_str("<style>\n");
        // Avoid accidental premature `</style>` breakout.
        injected.push_str(&css.replace("</style", "<\\/style"));
        injected.push_str("\n</style>\n");
    }
    if let Some(pos) = html.to_ascii_lowercase().find("</head>") {
        let mut out = String::with_capacity(html.len() + injected.len());
        out.push_str(&html[..pos]);
        out.push_str(&injected);
        out.push_str(&html[pos..]);
        out
    } else {
        format!("{injected}{html}")
    }
}

/// Fetches an `https://` page and its linked CSS stylesheets with strict TLS, redirect, size,
/// and private-IP protections. **Experimental** — no JavaScript, cookies, or forms.
pub fn fetch_https_preview(
    url_str: &str,
    limits: &PreviewLimits,
) -> Result<FetchedPreview, PreviewError> {
    let initial = validate_https_url(url_str)?;
    let tls_config = build_tls_config()?;
    let (final_url, html_bytes) = fetch_with_redirects(
        initial,
        &tls_config,
        limits.max_html_bytes,
        limits.max_redirects,
        limits.timeout,
    )?;
    let html = String::from_utf8_lossy(&html_bytes).into_owned();
    let css_urls = extract_stylesheet_urls(&final_url, &html, limits.max_stylesheets);
    let mut css_blocks = Vec::new();
    for css_url in css_urls {
        if let Ok((_, css_bytes)) = fetch_with_redirects(
            css_url,
            &tls_config,
            limits.max_css_bytes,
            limits.max_redirects,
            limits.timeout,
        ) {
            css_blocks.push(String::from_utf8_lossy(&css_bytes).into_owned());
        }
    }
    let stylesheet_count = css_blocks.len();
    let inlined_html = inline_stylesheets(&html, &css_blocks);
    Ok(FetchedPreview {
        final_url: final_url.to_string(),
        html,
        inlined_html,
        stylesheet_count,
    })
}
