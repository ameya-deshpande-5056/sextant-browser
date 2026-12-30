//! Core web security policies: same-origin policy, CORS, CSP, mixed-content blocking, and cookies.
//!
//! Pure safe Rust — zero `unsafe` blocks.

pub mod csp;

/// Tuple origin `(scheme, host, port)` with normalized default ports.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Origin {
    /// Lowercased scheme (`http` or `https`).
    pub scheme: String,
    /// Lowercased hostname.
    pub host: String,
    /// Explicit or default port (`80` for http, `443` for https).
    pub port: u16,
}

impl Origin {
    /// Parses a URL or origin string into a normalized [`Origin`].
    #[must_use]
    pub fn parse(url: &str) -> Option<Self> {
        let (scheme, rest) = url.split_once("://")?;
        let scheme = scheme.to_ascii_lowercase();
        let default_port = match scheme.as_str() {
            "http" => 80,
            "https" => 443,
            _ => return None,
        };
        let authority = rest.split('/').next()?;
        let (host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
            (h.to_ascii_lowercase(), p.parse::<u16>().ok()?)
        } else {
            (authority.to_ascii_lowercase(), default_port)
        };
        if host.is_empty() {
            return None;
        }
        Some(Self { scheme, host, port })
    }

    /// Returns `true` if `self` and `other` share the exact same scheme, host, and port.
    #[must_use]
    pub fn is_same_origin(&self, other: &Self) -> bool {
        self == other
    }
}

/// Returns `true` if loading `subresource_url` from `page_origin` is blocked as mixed content.
#[must_use]
pub fn is_mixed_content_blocked(page_origin: &Origin, subresource_url: &str) -> bool {
    if page_origin.scheme != "https" {
        return false;
    }
    let Some(sub) = Origin::parse(subresource_url) else {
        return false;
    };
    sub.scheme == "http"
}

/// Validates a CORS response's `Access-Control-Allow-Origin` header for `request_origin`.
#[must_use]
pub fn check_cors_response(
    request_origin: &Origin,
    target_origin: &Origin,
    allow_origin_header: Option<&str>,
    include_credentials: bool,
) -> bool {
    if request_origin.is_same_origin(target_origin) {
        return true;
    }
    let Some(header) = allow_origin_header.map(str::trim) else {
        return false;
    };
    if header == "*" {
        return !include_credentials;
    }
    Origin::parse(header).is_some_and(|allowed| allowed.is_same_origin(request_origin))
}

/// Cookie `SameSite` policy attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SameSite {
    /// Sent only on same-site requests.
    Strict,
    /// Sent on same-site requests and top-level safe navigations.
    Lax,
    /// Sent on all requests (requires `Secure`).
    None,
}

/// Minimal cookie metadata for security policy enforcement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CookieRule {
    /// Cookie `Domain` attribute (lowercased, no leading dot).
    pub domain: String,
    /// Cookie `Path` prefix.
    pub path: String,
    /// Whether `Secure` attribute is set.
    pub secure: bool,
    /// `SameSite` attribute.
    pub same_site: SameSite,
}

/// Returns `true` if `cookie` may be sent to `target_url` for a request originating at `site`.
#[must_use]
pub fn cookie_matches_request(
    cookie: &CookieRule,
    target_url: &str,
    request_origin: &Origin,
    is_top_level_safe_nav: bool,
) -> bool {
    let Some(target) = Origin::parse(target_url) else {
        return false;
    };
    if cookie.secure && target.scheme != "https" {
        return false;
    }
    let domain = cookie.domain.trim_start_matches('.').to_ascii_lowercase();
    let domain_ok = target.host == domain
        || (target.host.len() > domain.len()
            && target.host.ends_with(&domain)
            && target.host.as_bytes()[target.host.len() - domain.len() - 1] == b'.');
    if !domain_ok {
        return false;
    }
    let path = target
        .scheme
        .len()
        .checked_add(3)
        .and_then(|start| target_url.get(start..))
        .and_then(|rest| rest.find('/').map(|i| &rest[i..]))
        .unwrap_or("/");
    if !path.starts_with(&cookie.path) {
        return false;
    }
    let is_domain_match = |host: &str| {
        host == domain
            || (host.len() > domain.len()
                && host.ends_with(&domain)
                && host.as_bytes()[host.len() - domain.len() - 1] == b'.')
    };
    let same_site = request_origin.scheme == target.scheme && is_domain_match(&request_origin.host);
    match cookie.same_site {
        SameSite::None => cookie.secure,
        SameSite::Strict => same_site,
        SameSite::Lax => same_site || is_top_level_safe_nav,
    }
}
