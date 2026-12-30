//! Layout feature tests: inline formatting, positioning, floats/clear, and tables.

use sextant_render::{SceneItem, TextEngine, compute_scene};

fn find_id(doc: &sextant_html::ParsedDocument, target: &str) -> sextant_dom_arena::NodeId {
    doc.all_nodes()
        .find_map(|(id, _)| (doc.attr(id, "id") == Some(target)).then_some(id))
        .unwrap_or_else(|| panic!("element #{target} not found"))
}

fn glyph_origins(scene: &sextant_render::RenderScene) -> Vec<[f32; 2]> {
    scene
        .items
        .iter()
        .filter_map(|item| match item {
            SceneItem::DrawGlyphRun { origin, .. } => Some(*origin),
            _ => None,
        })
        .collect()
}

#[test]
fn inline_text_wraps_and_inline_block_is_positioned() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0px; width: 120px; font-size: 16px; }
  .block { width: 120px; }
  .chip { display: inline-block; width: 30px; height: 20px; background-color: #ff0000; }
</style>
<body><div class="block">alpha beta gamma delta epsilon zeta <span id="chip" class="chip"></span></div></body>"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 200.0, 200.0, &mut text);

    let origins = glyph_origins(&scene);
    assert!(origins.len() >= 2, "expected glyph runs for text");
    let mut ys: Vec<i32> = origins.iter().map(|o| o[1].round() as i32).collect();
    ys.sort_unstable();
    ys.dedup();
    assert!(
        ys.len() >= 2,
        "expected text to wrap onto at least 2 lines, got {ys:?}"
    );

    let chip = scene.rect(find_id(&doc, "chip")).expect("chip rect");
    assert_eq!(chip.width, 30.0);
    assert_eq!(chip.height, 20.0);
    assert!(chip.x >= 0.0 && chip.x <= 120.0);
    assert!(chip.y >= 0.0);
}

#[test]
fn relative_absolute_and_fixed_positioning() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0px; width: 300px; height: 300px; }
  #rel { position: relative; top: 20px; left: 30px; width: 100px; height: 50px; }
  #abs { position: absolute; top: 5px; right: 10px; width: 20px; height: 20px; }
  #after { width: 50px; height: 10px; }
  #fixed { position: fixed; top: 7px; left: 8px; width: 20px; height: 10px; }
</style>
<body>
  <div id="rel"><div id="abs"></div></div>
  <div id="after"></div>
  <div id="fixed"></div>
</body>"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 300.0, 300.0, &mut text);

    let rel = scene.rect(find_id(&doc, "rel")).unwrap();
    assert_eq!(
        (rel.x, rel.y, rel.width, rel.height),
        (30.0, 20.0, 100.0, 50.0)
    );

    // Relative offset must not change the 50px flow height consumed by #rel.
    let after = scene.rect(find_id(&doc, "after")).unwrap();
    assert_eq!(after.y, 50.0);
    assert_eq!(after.x, 0.0);

    let abs = scene.rect(find_id(&doc, "abs")).unwrap();
    assert_eq!(abs.x, 100.0); // 30 + 100 - 10 - 20
    assert_eq!(abs.y, 25.0); // 20 + 5
    assert_eq!((abs.width, abs.height), (20.0, 20.0));

    let fixed = scene.rect(find_id(&doc, "fixed")).unwrap();
    assert_eq!((fixed.x, fixed.y), (8.0, 7.0));
}

#[test]
fn float_wraps_inline_text_and_clear_moves_block_down() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0px; width: 240px; }
  #container { width: 240px; }
  #fl { float: left; width: 60px; height: 60px; }
  #cleared { clear: left; width: 40px; height: 10px; }
  #txt { margin: 0px; }
</style>
<body>
  <div id="container">
    <div id="fl"></div>
    <p id="txt">alpha beta gamma delta epsilon zeta eta theta iota kappa</p>
    <div id="cleared"></div>
  </div>
</body>"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 240.0, 300.0, &mut text);

    let float_rect = scene.rect(find_id(&doc, "fl")).unwrap();
    assert_eq!(
        (
            float_rect.x,
            float_rect.y,
            float_rect.width,
            float_rect.height
        ),
        (0.0, 0.0, 60.0, 60.0)
    );

    let origins = glyph_origins(&scene);
    assert!(!origins.is_empty(), "expected paragraph glyphs");
    assert!(
        origins.iter().any(|o| o[0] >= 60.0),
        "first line should start to the right of the left float: {origins:?}"
    );

    let cleared = scene.rect(find_id(&doc, "cleared")).unwrap();
    assert!(
        cleared.y >= 60.0,
        "clear: left must move the block below the float, got y={}",
        cleared.y
    );
}

#[test]
fn table_rows_cells_and_stretching() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0px; width: 300px; }
  table { width: 200px; }
  td { background-color: #e2e8f0; }
</style>
<body>
  <table id="t">
    <tr id="r1"><td id="a1" style="height: 30px">A1</td><td id="b1" style="height: 30px">B1</td></tr>
    <tr id="r2"><td id="a2" style="height: 20px">A2</td><td id="b2" style="height: 40px">B2</td></tr>
  </table>
</body>"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 300.0, 300.0, &mut text);

    let table = scene.rect(find_id(&doc, "t")).unwrap();
    assert_eq!(
        (table.x, table.y, table.width, table.height),
        (0.0, 0.0, 200.0, 70.0)
    );

    let r1 = scene.rect(find_id(&doc, "r1")).unwrap();
    assert_eq!((r1.y, r1.height), (0.0, 30.0));
    let r2 = scene.rect(find_id(&doc, "r2")).unwrap();
    assert_eq!((r2.y, r2.height), (30.0, 40.0));

    let a1 = scene.rect(find_id(&doc, "a1")).unwrap();
    let b1 = scene.rect(find_id(&doc, "b1")).unwrap();
    assert_eq!((a1.x, a1.y, a1.width, a1.height), (0.0, 0.0, 100.0, 30.0));
    assert_eq!((b1.x, b1.y, b1.width, b1.height), (100.0, 0.0, 100.0, 30.0));

    // Second row: the shorter cell stretches to the 40px row height.
    let a2 = scene.rect(find_id(&doc, "a2")).unwrap();
    let b2 = scene.rect(find_id(&doc, "b2")).unwrap();
    assert_eq!((a2.x, a2.y, a2.width, a2.height), (0.0, 30.0, 100.0, 40.0));
    assert_eq!(
        (b2.x, b2.y, b2.width, b2.height),
        (100.0, 30.0, 100.0, 40.0)
    );
}
