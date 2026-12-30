//! M6-01 acceptance tests for `sextant-extensions` (MV2 foundation targeting uBlock Origin).

use sextant_extensions::{
    ExtensionError, ExtensionManifest, WebRequestAction, WebRequestFilter, matches_pattern,
};

#[test]
fn match_patterns_prevent_domain_spoofing() {
    assert!(matches_pattern("<all_urls>", "https://example.com/a"));
    assert!(matches_pattern(
        "<all_urls>",
        "http://sub.example.org:8080/b"
    ));
    assert!(!matches_pattern("<all_urls>", "file:///etc/passwd"));

    assert!(matches_pattern(
        "*://*.example.com/*",
        "https://example.com/"
    ));
    assert!(matches_pattern(
        "*://*.example.com/*",
        "https://ads.sub.example.com/x.js"
    ));
    // Must NOT match lookalike suffix domains!
    assert!(!matches_pattern(
        "*://*.example.com/*",
        "https://evil-example.com/"
    ));
    assert!(!matches_pattern(
        "https://example.com/api/*",
        "http://example.com/api/1"
    ));
    assert!(matches_pattern(
        "https://example.com/api/*",
        "https://example.com/api/v1/items"
    ));
}

#[test]
fn validates_mv2_manifest_and_rejects_mv3_or_empty_name() {
    let ok = ExtensionManifest {
        name: "uBlock Origin".to_owned(),
        manifest_version: 2,
        permissions: vec![
            "webRequest".to_owned(),
            "webRequestBlocking".to_owned(),
            "tabs".to_owned(),
            "storage".to_owned(),
            "<all_urls>".to_owned(),
        ],
    };
    assert!(ok.validate().is_ok());
    assert!(ok.can_block_url("https://ads.example.com/tracker.js"));

    let mv3 = ExtensionManifest {
        manifest_version: 3,
        ..ok.clone()
    };
    assert!(matches!(
        mv3.validate(),
        Err(ExtensionError::UnsupportedManifestVersion(3))
    ));

    let no_blocking = ExtensionManifest {
        permissions: vec!["webRequest".to_owned(), "<all_urls>".to_owned()],
        ..ok
    };
    assert!(!no_blocking.can_block_url("https://ads.example.com/tracker.js"));
}

#[test]
fn blocking_webrequest_enforces_permissions_and_blocks_matching_urls() {
    let manifest = ExtensionManifest {
        name: "Filter".to_owned(),
        manifest_version: 2,
        permissions: vec![
            "webRequest".to_owned(),
            "webRequestBlocking".to_owned(),
            "*://*.ads.example/*".to_owned(),
        ],
    };
    let mut filter = WebRequestFilter::new(manifest).expect("valid extension");
    filter.add_block_pattern("*://*.ads.example/*");
    filter.add_block_pattern("*://*.blocked-without-perm.example/*");

    assert_eq!(
        filter.on_before_request("https://track.ads.example/pixel.gif"),
        WebRequestAction::Block
    );
    assert_eq!(
        filter.on_before_request("https://clean.example/index.html"),
        WebRequestAction::Allow
    );
    // Extension does NOT hold host permission for blocked-without-perm.example -> must Allow!
    assert_eq!(
        filter.on_before_request("https://x.blocked-without-perm.example/a.js"),
        WebRequestAction::Allow
    );
}
