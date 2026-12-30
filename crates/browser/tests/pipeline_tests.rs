//! End-to-end headless browser pipeline tests integrating networking, MV2 blocking,
//! tabs, HTML5 parsing, and layout.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::thread;

use sextant_browser::{Browser, BrowserError};
use sextant_core::{Platform, RuntimeConfig};
use sextant_extensions::{ExtensionManifest, WebRequestFilter};
use sextant_net::{RequestOrigin, StaticResolver};

fn spawn_http_server(html: &str) -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
        html.len()
    );
    thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf);
            let _ = s.write_all(resp.as_bytes());
        }
    });
    port
}

#[test]
fn end_to_end_load_layout_mv2_block_and_unload() {
    let html = r#"<html><body><div style="width: 300px; height: 80px; background-color: #224466"><p>Hello Sextant</p></div></body></html>"#;
    let port = spawn_http_server(html);
    let mut resolver = StaticResolver::new();
    resolver.insert("localhost", vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]);
    resolver.insert("ads.example", vec!["93.184.216.34".parse().expect("ip")]);

    let manifest = ExtensionManifest {
        name: "uBlock Origin".to_owned(),
        manifest_version: 2,
        permissions: vec![
            "webRequest".to_owned(),
            "webRequestBlocking".to_owned(),
            "<all_urls>".to_owned(),
        ],
    };
    let mut filter = WebRequestFilter::new(manifest).expect("manifest");
    filter.add_block_pattern("*://*.ads.example/*");

    let mut browser = Browser::new(RuntimeConfig::default_for(Platform::Linux, true));
    browser.add_extension_filter(filter);

    // Extension blocks ad URL before any socket is opened.
    let blocked_url = "https://tracker.ads.example/pixel.js";
    let tab0 = browser.open_tab("about:blank");
    let err = browser
        .navigate_url(tab0, blocked_url, RequestOrigin::PublicPage, &resolver)
        .expect_err("MV2 filter must block tracker");
    assert!(matches!(err, BrowserError::BlockedByExtension(_)));

    // User-typed localhost navigation succeeds end-to-end: net -> html -> arena -> layout.
    let tab = browser.open_tab("about:blank");
    let url = format!("http://localhost:{port}/");
    let layout = browser
        .navigate_url(tab, &url, RequestOrigin::UserTyped, &resolver)
        .expect("load local page");
    assert!(
        !layout.display_list.is_empty(),
        "layout must emit display commands"
    );

    // Public-page request to loopback is blocked before connecting.
    let tab2 = browser.open_tab("about:blank");
    let ssrf_err = browser
        .navigate_url(tab2, &url, RequestOrigin::PublicPage, &resolver)
        .expect_err("public page must not hit loopback");
    assert!(matches!(ssrf_err, BrowserError::Network(_)));

    // Background tab unload frees DOM cleanly while preserving history.
    browser.tabs_mut().activate_tab(tab2);
    assert!(browser.tabs_mut().unload_tab(tab));
    assert_eq!(browser.tabs().current_url(tab), Some(url.as_str()));
}

#[test]
fn navigate_url_scene_uses_stylo_parley_and_blocks_local_images() {
    let dir =
        std::env::temp_dir().join(format!("sextant_browser_img_block_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let img_path = dir.join("local.png");
    let mut pm = sextant_render::Pixmap::new(2, 2);
    pm.data_as_u8_slice_mut().fill(255);
    let png = sextant_render::encode_pixmap_png(pm).expect("encode png");
    std::fs::write(&img_path, png).expect("write local png");

    let html = format!(
        r#"<!doctype html><html><head><style>
        .box {{ width: 200px; height: 80px; background-color: #1d4ed8; color: #ffffff; }}
    </style></head><body><div class="box">Unified Render</div><img src="{}"></body></html>"#,
        img_path.display()
    );
    let port = spawn_http_server(&html);
    let mut resolver = StaticResolver::new();
    resolver.insert("localhost", vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]);

    let mut browser = Browser::new(RuntimeConfig::default_for(Platform::Linux, true));
    let mut text_engine = sextant_render::TextEngine::new();
    let tab = browser.open_tab("about:blank");
    let url = format!("http://localhost:{port}/");

    let scene = browser
        .navigate_url_scene(
            tab,
            &url,
            RequestOrigin::UserTyped,
            &resolver,
            &mut text_engine,
        )
        .expect("load local page into RenderScene");

    let _ = std::fs::remove_dir_all(&dir);

    assert!(
        scene.stylo_rule_count >= 1,
        "expected Stylo to parse author stylesheet rules"
    );
    assert!(
        scene
            .items
            .iter()
            .any(|it| matches!(it, sextant_render::SceneItem::FillRect { color, .. } if *color == [29, 78, 216, 255])),
        "expected Stylo-computed background fill"
    );
    assert!(
        scene
            .items
            .iter()
            .any(|it| matches!(it, sextant_render::SceneItem::DrawGlyphRun { .. })),
        "expected Parley-shaped glyph run"
    );
    assert!(
        !scene
            .items
            .iter()
            .any(|it| matches!(it, sextant_render::SceneItem::DrawImage { .. })),
        "network-loaded page must not load local filesystem images"
    );
}
