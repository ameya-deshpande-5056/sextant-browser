//! M5-01 acceptance tests for `sextant-tabs` background tab unloading & restore.

use sextant_core::{JsEngineKind, Platform, RuntimeConfig};
use sextant_tabs::{TabManager, TabState};

#[test]
fn background_tab_unload_releases_dom_and_restores_url_history_scroll() {
    let cfg = RuntimeConfig::default_for(Platform::Linux, true);
    let mut mgr = TabManager::new(cfg);

    let t1 = mgr.open_tab("https://one.example/");
    mgr.navigate(t1, "https://one.example/page2", "<p>Page 2</p>");
    mgr.set_scroll(t1, 12.5, 480.0);

    let t2 = mgr.open_tab("https://two.example/");
    mgr.activate_tab(t2);

    // Unload background tab t1 — its DOM must be dropped cleanly.
    assert!(mgr.unload_tab(t1));
    assert_eq!(mgr.tab_state(t1), Some(TabState::Unloaded));
    assert!(mgr.tab_document(t1).is_none());

    // Activating the foreground tab cannot unload it (active tab stays resident).
    assert!(!mgr.unload_tab(t2));

    // Restoring t1 brings back exact URL, history, scroll position, and reloads DOM.
    mgr.activate_tab(t1);
    mgr.restore_tab(t1, "<p>Restored Page 2</p>");
    assert_eq!(mgr.tab_state(t1), Some(TabState::Loaded));
    assert_eq!(mgr.current_url(t1), Some("https://one.example/page2"));
    assert_eq!(
        mgr.history(t1),
        Some(
            &[
                "https://one.example/".to_owned(),
                "https://one.example/page2".to_owned()
            ][..]
        )
    );
    assert_eq!(mgr.scroll_position(t1), Some((12.5, 480.0)));
    assert!(mgr.tab_document(t1).is_some());

    // Back navigation still works after restore.
    assert_eq!(mgr.go_back(t1), Some("https://one.example/"));
}

#[test]
fn js_engine_setting_applies_only_to_new_tabs() {
    let sm = RuntimeConfig::default_for(Platform::Linux, false);
    let mut mgr = TabManager::new(sm);
    let t1 = mgr.open_tab("https://a.example/");
    assert_eq!(mgr.tab_js_engine(t1), Some(JsEngineKind::SpiderMonkey));

    mgr.set_default_config(sm.with_js_engine(JsEngineKind::QuickJs));
    let t2 = mgr.open_tab("https://b.example/");
    assert_eq!(mgr.tab_js_engine(t1), Some(JsEngineKind::SpiderMonkey));
    assert_eq!(mgr.tab_js_engine(t2), Some(JsEngineKind::QuickJs));
}
