//! M6 MV2 extension manifest validation, match-pattern matching, permissions, and blocking
//! `webRequest` filter engine (uBlock Origin compatibility target).
//!
//! Pure safe Rust — zero `unsafe` blocks.

/// Errors returned when validating an extension manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtensionError {
    /// Extension name is empty or whitespace-only.
    EmptyName,
    /// Only Manifest V2 is supported.
    UnsupportedManifestVersion(u8),
}

/// Minimal Manifest V2 descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionManifest {
    /// Human-readable extension name.
    pub name: String,
    /// Must be `2`.
    pub manifest_version: u8,
    /// Declared API and host permissions.
    pub permissions: Vec<String>,
}

impl ExtensionManifest {
    /// Validates basic Manifest V2 invariants.
    pub fn validate(&self) -> Result<(), ExtensionError> {
        if self.name.trim().is_empty() {
            return Err(ExtensionError::EmptyName);
        }
        if self.manifest_version != 2 {
            return Err(ExtensionError::UnsupportedManifestVersion(
                self.manifest_version,
            ));
        }
        Ok(())
    }

    /// Returns `true` if this extension declares `permission`.
    #[must_use]
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|p| p == permission)
    }

    /// Returns `true` if this extension holds `webRequest`, `webRequestBlocking`, and a host
    /// permission matching `url`.
    #[must_use]
    pub fn can_block_url(&self, url: &str) -> bool {
        self.has_permission("webRequest")
            && self.has_permission("webRequestBlocking")
            && self
                .permissions
                .iter()
                .filter(|p| p.contains("://") || p.as_str() == "<all_urls>")
                .any(|pat| matches_pattern(pat, url))
    }
}

/// Checks whether `url` matches an MV2 match pattern (`<all_urls>` or `scheme://host/path`).
///
/// Prevents naive domain-suffix spoofing (e.g. `evil-example.com` does NOT match `*.example.com`).
#[must_use]
pub fn matches_pattern(pattern: &str, url: &str) -> bool {
    let Some((url_scheme, url_rest)) = url.split_once("://") else {
        return false;
    };
    let url_scheme = url_scheme.to_ascii_lowercase();
    if !matches!(url_scheme.as_str(), "http" | "https") {
        return false;
    }
    let (url_authority, url_path) = match url_rest.find('/') {
        Some(idx) => (&url_rest[..idx], &url_rest[idx..]),
        None => (url_rest, "/"),
    };
    let url_host = url_authority
        .split_once(':')
        .map_or(url_authority, |(h, _)| h)
        .to_ascii_lowercase();

    if pattern == "<all_urls>" {
        return true;
    }
    let Some((pat_scheme, pat_rest)) = pattern.split_once("://") else {
        return false;
    };
    let pat_scheme = pat_scheme.to_ascii_lowercase();
    if pat_scheme != "*" && pat_scheme != url_scheme {
        return false;
    }
    let Some((pat_host, pat_path)) = pat_rest.split_once('/') else {
        return false;
    };
    let pat_host = pat_host.to_ascii_lowercase();
    let host_ok = if pat_host == "*" {
        true
    } else if let Some(suffix) = pat_host.strip_prefix("*.") {
        url_host == suffix
            || (url_host.len() > suffix.len()
                && url_host.ends_with(suffix)
                && url_host.as_bytes()[url_host.len() - suffix.len() - 1] == b'.')
    } else {
        url_host == pat_host
    };
    if !host_ok {
        return false;
    }

    let full_pat_path = format!("/{pat_path}");
    if let Some(prefix) = full_pat_path.strip_suffix('*') {
        url_path.starts_with(prefix)
    } else {
        url_path == full_pat_path
    }
}

/// Decision returned by a blocking `webRequest.onBeforeRequest` hook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebRequestAction {
    /// Permit the network request.
    Allow,
    /// Cancel/block the network request.
    Block,
}

/// Permission-gated blocking `webRequest` filter for a single MV2 extension.
#[derive(Debug, Clone)]
pub struct WebRequestFilter {
    manifest: ExtensionManifest,
    block_patterns: Vec<String>,
}

impl WebRequestFilter {
    /// Constructs a validated filter bound to `manifest`.
    pub fn new(manifest: ExtensionManifest) -> Result<Self, ExtensionError> {
        manifest.validate()?;
        Ok(Self {
            manifest,
            block_patterns: Vec::new(),
        })
    }

    /// Adds a URL match pattern to block on `onBeforeRequest`.
    pub fn add_block_pattern(&mut self, pattern: impl Into<String>) {
        self.block_patterns.push(pattern.into());
    }

    /// Evaluates `onBeforeRequest` for `url`, strictly enforcing extension host permissions.
    #[must_use]
    pub fn on_before_request(&self, url: &str) -> WebRequestAction {
        if !self.manifest.can_block_url(url) {
            return WebRequestAction::Allow;
        }
        if self.block_patterns.iter().any(|p| matches_pattern(p, url)) {
            WebRequestAction::Block
        } else {
            WebRequestAction::Allow
        }
    }
}
