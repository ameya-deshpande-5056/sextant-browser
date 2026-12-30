//! Headless screenshot reference tests for `sextant-render` (Stylo → Parley → Taffy → Vello CPU).

use std::env;
use std::fs;
use std::path::Path;

use sextant_render::{TextEngine, compute_scene, encode_pixmap_png, render_html_to_pixmap};

fn pixel_at(data: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
    let idx = (y * width + x) * 4;
    [data[idx], data[idx + 1], data[idx + 2], data[idx + 3]]
}

fn check_or_update_golden(name: &str, actual_png: &[u8]) {
    let golden_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join(format!("{name}.png"));
    if env::var("SEXTANT_UPDATE_GOLDEN").as_deref() == Ok("1") {
        if let Some(parent) = golden_path.parent() {
            fs::create_dir_all(parent).expect("create golden dir");
        }
        fs::write(&golden_path, actual_png).expect("write golden png");
        return;
    }
    let expected = fs::read(&golden_path).unwrap_or_else(|e| {
        panic!(
            "missing golden screenshot {} ({e}); run with SEXTANT_UPDATE_GOLDEN=1",
            golden_path.display()
        )
    });
    assert_eq!(
        actual_png,
        expected.as_slice(),
        "screenshot mismatch against golden {}",
        golden_path.display()
    );
}

#[test]
fn screenshot_flex_color_grid_matches_golden() {
    let html = r#"<!doctype html>
<html>
<head>
  <style>
    body { margin: 0px; padding: 16px; background-color: #f1f5f9; width: 240px; height: 140px; }
    .row { display: flex; flex-direction: row; gap: 12px; }
    .box { width: 60px; height: 60px; border: 2px solid #0f172a; }
    .r { background-color: #ef4444; }
    .g { background-color: #10b981; }
    .b { background-color: #3b82f6; }
  </style>
</head>
<body>
  <div class="row">
    <div class="box r"></div>
    <div class="box g"></div>
    <div class="box b"></div>
  </div>
</body>
</html>"#;

    let mut text = TextEngine::new();
    let pixmap = render_html_to_pixmap(html, 240, 140, &mut text);
    let bytes = pixmap.data_as_u8_slice();

    // Spot-check painted boxes & backdrop before golden PNG diff.
    assert_eq!(pixel_at(bytes, 240, 4, 4), [0xf1, 0xf5, 0xf9, 0xff]); // slate backdrop
    assert_eq!(pixel_at(bytes, 240, 46, 46), [0xef, 0x44, 0x44, 0xff]); // red box
    assert_eq!(pixel_at(bytes, 240, 118, 46), [0x10, 0xb9, 0x81, 0xff]); // green box
    assert_eq!(pixel_at(bytes, 240, 190, 46), [0x3b, 0x82, 0xf6, 0xff]); // blue box

    let png = encode_pixmap_png(pixmap).expect("encode png");
    check_or_update_golden("flex_color_grid", &png);
}

#[test]
fn screenshot_box_model_cascade_matches_golden() {
    let html = r#"<!doctype html>
<html>
<head>
  <style>
    body { margin: 0px; background-color: #ffffff; width: 200px; height: 120px; }
    .panel { margin: 12px; padding: 10px; background-color: #e2e8f0; border: 2px solid #334155; }
    #target { height: 40px; background-color: #dc2626; }
    .target { background-color: #2563eb; }
    .hidden { display: none; height: 40px; background-color: #000000; }
  </style>
</head>
<body>
  <div class="panel">
    <div id="target" class="target"></div>
    <div class="hidden"></div>
  </div>
</body>
</html>"#;

    let mut text = TextEngine::new();
    let pixmap = render_html_to_pixmap(html, 200, 120, &mut text);
    let bytes = pixmap.data_as_u8_slice();

    // `#target` beats `.target` (specificity (1,0,0) > (0,1,0)) → red fill inside panel.
    assert_eq!(pixel_at(bytes, 200, 100, 40), [0xdc, 0x26, 0x26, 0xff]);
    // Outer margin stays pure white.
    assert_eq!(pixel_at(bytes, 200, 2, 2), [0xff, 0xff, 0xff, 0xff]);

    let png = encode_pixmap_png(pixmap).expect("encode png");
    check_or_update_golden("box_model_cascade", &png);
}

#[test]
fn parley_text_renders_dark_glyph_pixels_inside_text_box() {
    let html = r#"<!doctype html>
<html>
<head>
  <style>
    body { margin: 0px; padding: 12px; background-color: #ffffff; color: #111827; }
    h1 { margin: 0px; font-size: 28px; color: #0f172a; }
  </style>
</head>
<body>
  <h1>Sextant M2</h1>
</body>
</html>"#;

    let mut text = TextEngine::new();
    let doc = sextant_html::parse_html(html);
    let scene = compute_scene(&doc, 320.0, 96.0, &mut text);
    assert!(
        scene
            .items
            .iter()
            .any(|item| matches!(item, sextant_render::SceneItem::DrawGlyphRun { .. })),
        "Parley must emit at least one DrawGlyphRun"
    );

    let pixmap = render_html_to_pixmap(html, 320, 96, &mut text);
    let bytes = pixmap.data_as_u8_slice();
    let mut non_white_pixels = 0usize;
    for chunk in bytes.chunks_exact(4) {
        if chunk[0] < 200 && chunk[1] < 200 && chunk[2] < 200 {
            non_white_pixels += 1;
        }
    }
    assert!(
        non_white_pixels > 50,
        "expected Vello CPU to rasterize visible dark glyph pixels, got {non_white_pixels}"
    );
}
