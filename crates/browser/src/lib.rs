//! Headless end-to-end browser pipeline integrating networking, MV2 blocking, security,
//! tab management, HTML5 parsing, and layout.
//!
//! Pure safe Rust — zero `unsafe` blocks.

use sextant_core::RuntimeConfig;
use sextant_extensions::{WebRequestAction, WebRequestFilter};
use sextant_layout::{LayoutResult, compute_layout};
use sextant_net::{DnsResolver, NetError, RequestOrigin, fetch_pinned_http};
use sextant_render::{RenderScene, TextEngine, compute_scene_with_base};
use sextant_security::Origin;
use sextant_tabs::{TabId, TabManager};

/// Errors produced during a browser navigation.
#[derive(Debug)]
pub enum BrowserError {
    /// Request was cancelled by an MV2 extension's blocking `webRequest` hook.
    BlockedByExtension(String),
    /// Network or SSRF policy error.
    Network(NetError),
    /// Layout could not run because the tab document was missing.
    NoDocument(TabId),
}

impl From<NetError> for BrowserError {
    fn from(value: NetError) -> Self {
        Self::Network(value)
    }
}

/// Minimal headless browser coordinator tying together Sextant's core crates.
pub struct Browser {
    tabs: TabManager,
    extension_filters: Vec<WebRequestFilter>,
    viewport: (f32, f32),
}

impl Browser {
    /// Creates a new [`Browser`] with default `1280×720` viewport.
    #[must_use]
    pub fn new(default_config: RuntimeConfig) -> Self {
        Self {
            tabs: TabManager::new(default_config),
            extension_filters: Vec::new(),
            viewport: (1280.0, 720.0),
        }
    }

    /// Registers an MV2 extension `webRequest` filter evaluated on every navigation.
    pub fn add_extension_filter(&mut self, filter: WebRequestFilter) {
        self.extension_filters.push(filter);
    }

    /// Opens a new tab at `initial_url`.
    pub fn open_tab(&mut self, initial_url: impl Into<String>) -> TabId {
        self.tabs.open_tab(initial_url)
    }

    /// Shared access to the underlying [`TabManager`].
    #[must_use]
    pub const fn tabs(&self) -> &TabManager {
        &self.tabs
    }

    /// Mutable access to the underlying [`TabManager`].
    pub fn tabs_mut(&mut self) -> &mut TabManager {
        &mut self.tabs
    }

    /// Executes the full navigation pipeline:
    /// MV2 `webRequest` check → pinned-IP fetch → HTML5 parse into arena → Stylo/Parley/Vello scene.
    ///
    /// Passes `base_dir = None` so network-loaded pages can never access local filesystem images.
    pub fn navigate_url_scene(
        &mut self,
        tab: TabId,
        url: &str,
        origin: RequestOrigin,
        resolver: &dyn DnsResolver,
        text_engine: &mut TextEngine,
    ) -> Result<RenderScene, BrowserError> {
        for filter in &self.extension_filters {
            if filter.on_before_request(url) == WebRequestAction::Block {
                return Err(BrowserError::BlockedByExtension(url.to_owned()));
            }
        }
        let resp = fetch_pinned_http(url, "GET", origin, resolver, 5)?;
        let html = String::from_utf8_lossy(&resp.body);
        self.tabs.navigate(tab, url, &html);
        let doc = self
            .tabs
            .tab_document(tab)
            .ok_or(BrowserError::NoDocument(tab))?;
        let _origin = Origin::parse(url);
        Ok(compute_scene_with_base(
            doc,
            self.viewport.0,
            self.viewport.1,
            text_engine,
            None,
        ))
    }

    /// Executes the legacy navigation pipeline using `sextant-layout` (`taffy` inline-style only).
    ///
    /// Prefer [`Self::navigate_url_scene`] for Stylo CSS cascade, Parley shaping, and full layout.
    pub fn navigate_url(
        &mut self,
        tab: TabId,
        url: &str,
        origin: RequestOrigin,
        resolver: &dyn DnsResolver,
    ) -> Result<LayoutResult, BrowserError> {
        for filter in &self.extension_filters {
            if filter.on_before_request(url) == WebRequestAction::Block {
                return Err(BrowserError::BlockedByExtension(url.to_owned()));
            }
        }
        let resp = fetch_pinned_http(url, "GET", origin, resolver, 5)?;
        let html = String::from_utf8_lossy(&resp.body);
        self.tabs.navigate(tab, url, &html);
        let doc = self
            .tabs
            .tab_document(tab)
            .ok_or(BrowserError::NoDocument(tab))?;
        let _origin = Origin::parse(url);
        Ok(compute_layout(doc, self.viewport.0, self.viewport.1))
    }
}
