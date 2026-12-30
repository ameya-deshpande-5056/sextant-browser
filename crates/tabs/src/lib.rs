//! M5 tab lifecycle manager with background tab unloading and transparent restore.
//!
//! Pure safe Rust — zero `unsafe` blocks.

use std::collections::HashMap;

use sextant_core::{JsEngineKind, RuntimeConfig};
use sextant_html::{ParsedDocument, parse_html};

/// Opaque tab identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TabId(pub u64);

/// Whether a tab currently holds a live DOM/engine state in memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabState {
    /// Tab DOM is resident in memory.
    Loaded,
    /// Tab DOM has been evicted to save memory; metadata (URL, history, scroll) is retained.
    Unloaded,
}

#[derive(Debug)]
struct Tab {
    history: Vec<String>,
    history_index: usize,
    scroll: (f32, f32),
    config: RuntimeConfig,
    document: Option<ParsedDocument>,
}

/// Manages open tabs, per-tab [`RuntimeConfig`], and memory-saving background unloading.
#[derive(Debug)]
pub struct TabManager {
    default_config: RuntimeConfig,
    tabs: HashMap<TabId, Tab>,
    active_tab: Option<TabId>,
    next_id: u64,
}

impl TabManager {
    /// Creates a new [`TabManager`] using `default_config` for newly opened tabs.
    #[must_use]
    pub fn new(default_config: RuntimeConfig) -> Self {
        Self {
            default_config,
            tabs: HashMap::new(),
            active_tab: None,
            next_id: 1,
        }
    }

    /// Updates the default runtime configuration applied to **subsequently opened** tabs.
    pub fn set_default_config(&mut self, config: RuntimeConfig) {
        self.default_config = config;
    }

    /// Opens a new tab at `initial_url` and marks it active if no tab is active yet.
    pub fn open_tab(&mut self, initial_url: impl Into<String>) -> TabId {
        let id = TabId(self.next_id);
        self.next_id += 1;
        let tab = Tab {
            history: vec![initial_url.into()],
            history_index: 0,
            scroll: (0.0, 0.0),
            config: self.default_config,
            document: None,
        };
        self.tabs.insert(id, tab);
        if self.active_tab.is_none() {
            self.active_tab = Some(id);
        }
        id
    }

    /// Marks `id` as the active foreground tab.
    pub fn activate_tab(&mut self, id: TabId) {
        if self.tabs.contains_key(&id) {
            self.active_tab = Some(id);
        }
    }

    /// Navigates `id` to a new URL, truncating forward history and parsing `html`.
    pub fn navigate(&mut self, id: TabId, url: impl Into<String>, html: &str) {
        if let Some(tab) = self.tabs.get_mut(&id) {
            tab.history.truncate(tab.history_index + 1);
            tab.history.push(url.into());
            tab.history_index = tab.history.len() - 1;
            tab.scroll = (0.0, 0.0);
            tab.document = Some(parse_html(html));
        }
    }

    /// Steps back in `id`'s navigation history and returns the resulting URL.
    pub fn go_back(&mut self, id: TabId) -> Option<&str> {
        let tab = self.tabs.get_mut(&id)?;
        if tab.history_index == 0 {
            return None;
        }
        tab.history_index -= 1;
        tab.history.get(tab.history_index).map(String::as_str)
    }

    /// Records the current scroll offset `(x, y)` for `id`.
    pub fn set_scroll(&mut self, id: TabId, x: f32, y: f32) {
        if let Some(tab) = self.tabs.get_mut(&id) {
            tab.scroll = (x, y);
        }
    }

    /// Unloads a background tab's live DOM while preserving URL, history, and scroll position.
    ///
    /// Returns `false` if `id` is currently the active tab or does not exist.
    pub fn unload_tab(&mut self, id: TabId) -> bool {
        if self.active_tab == Some(id) {
            return false;
        }
        let Some(tab) = self.tabs.get_mut(&id) else {
            return false;
        };
        tab.document = None;
        true
    }

    /// Restores an unloaded tab's DOM from re-fetched `html`, preserving URL, history, and scroll.
    pub fn restore_tab(&mut self, id: TabId, html: &str) {
        if let Some(tab) = self.tabs.get_mut(&id) {
            tab.document = Some(parse_html(html));
        }
    }

    /// Returns whether `id` is currently loaded or unloaded.
    #[must_use]
    pub fn tab_state(&self, id: TabId) -> Option<TabState> {
        let tab = self.tabs.get(&id)?;
        Some(if tab.document.is_some() {
            TabState::Loaded
        } else {
            TabState::Unloaded
        })
    }

    /// Returns the currently displayed URL for `id`.
    #[must_use]
    pub fn current_url(&self, id: TabId) -> Option<&str> {
        let tab = self.tabs.get(&id)?;
        tab.history.get(tab.history_index).map(String::as_str)
    }

    /// Returns the full history slice for `id`.
    #[must_use]
    pub fn history(&self, id: TabId) -> Option<&[String]> {
        self.tabs.get(&id).map(|t| t.history.as_slice())
    }

    /// Returns the saved scroll position `(x, y)` for `id`.
    #[must_use]
    pub fn scroll_position(&self, id: TabId) -> Option<(f32, f32)> {
        self.tabs.get(&id).map(|t| t.scroll)
    }

    /// Returns the JS engine configured for `id`.
    #[must_use]
    pub fn tab_js_engine(&self, id: TabId) -> Option<JsEngineKind> {
        self.tabs.get(&id).map(|t| t.config.js_engine)
    }

    /// Returns the live parsed DOM for `id`, or `None` if unloaded.
    #[must_use]
    pub fn tab_document(&self, id: TabId) -> Option<&ParsedDocument> {
        self.tabs.get(&id)?.document.as_ref()
    }
}
