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

#[test]
fn adjacent_block_margins_collapse() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0px; width: 200px; }
  .a { margin-top: 10px; margin-bottom: 20px; height: 20px; }
  .b { margin-top: 10px; height: 20px; }
</style>
<body><div id="a" class="a"></div><div id="b" class="b"></div></body>"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 200.0, 200.0, &mut text);
    let a = scene.rect(find_id(&doc, "a")).unwrap();
    let b = scene.rect(find_id(&doc, "b")).unwrap();
    assert_eq!(a.y, 10.0);
    assert_eq!(
        b.y, 50.0,
        "adjacent margins collapse to max(20, 10), not sum 30"
    );
}

#[test]
fn table_with_inline_children_builds_anonymous_cell() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0px; width: 600px; }
  .outer { display: table; width: 500px; border: 1px solid #008000; }
  .half { display: inline-block; width: 50%; height: 30px; }
</style>
<body><div id="outer" class="outer">
  <div id="left" class="half"></div>
  <div id="right" class="half"></div>
</div></body>"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 600.0, 200.0, &mut text);
    let outer = scene.rect(find_id(&doc, "outer")).unwrap();
    let left = scene.rect(find_id(&doc, "left")).unwrap();
    let right = scene.rect(find_id(&doc, "right")).unwrap();
    assert_eq!((outer.width, outer.height), (500.0, 62.0));
    assert_eq!((left.x, left.y), (1.0, 1.0));
    assert_eq!((right.x, right.y), (1.0, 31.0));
}

#[test]
fn per_side_border_widths_and_colors_paint_independently() {
    let html = r##"<!doctype html>
<style>
  body { margin: 0px; }
  #b {
    width: 100px; height: 50px;
    border-top: 4px solid #ff0000;
    border-right: 6px solid #00ff00;
    border-bottom: 2px solid #0000ff;
    border-left: 8px solid #ffff00;
  }
</style>
<body><div id="b"></div></body>"##;
    let mut text = TextEngine::new();
    let pm = sextant_render::render_html_to_pixmap(html, 120, 70, &mut text);
    let data = pm.data_as_u8_slice();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 120 + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    assert_eq!(px(50, 1), [255, 0, 0, 255], "top border red");
    assert_eq!(px(97, 25), [0, 255, 0, 255], "right border green");
    assert_eq!(px(50, 48), [0, 0, 255, 255], "bottom border blue");
    assert_eq!(px(3, 25), [255, 255, 0, 255], "left border yellow");
    assert_eq!(px(50, 25), [255, 255, 255, 255], "center white");
}

#[test]
fn table_colspan_and_rowspan_place_cells_in_grid_slots() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0px; width: 300px; }
  table { width: 300px; }
</style>
<body>
  <table id="t">
    <tr id="r1">
      <td id="a" colspan="2" style="height: 30px">A</td>
      <td id="b" rowspan="2">B</td>
    </tr>
    <tr id="r2">
      <td id="c" style="height: 20px">C</td>
      <td id="d" style="height: 20px">D</td>
    </tr>
  </table>
</body>"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 300.0, 200.0, &mut text);
    let table = scene.rect(find_id(&doc, "t")).unwrap();
    assert_eq!((table.width, table.height), (300.0, 50.0));
    let a = scene.rect(find_id(&doc, "a")).unwrap();
    let b = scene.rect(find_id(&doc, "b")).unwrap();
    let c = scene.rect(find_id(&doc, "c")).unwrap();
    let d = scene.rect(find_id(&doc, "d")).unwrap();
    assert_eq!((a.x, a.y, a.width, a.height), (0.0, 0.0, 200.0, 30.0));
    assert_eq!((b.x, b.y, b.width, b.height), (200.0, 0.0, 100.0, 50.0));
    assert_eq!((c.x, c.y, c.width, c.height), (0.0, 30.0, 100.0, 20.0));
    assert_eq!((d.x, d.y, d.width, d.height), (100.0, 30.0, 100.0, 20.0));
}

#[test]
fn table_caption_renders_above_rows_and_adds_height() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0px; width: 300px; }
  table { width: 300px; }
  caption { height: 20px; }
</style>
<body>
  <table id="t">
    <caption id="cap">Title</caption>
    <tr id="r1"><td id="a" style="height: 30px">A</td><td id="b" style="height: 30px">B</td></tr>
    <tr id="r2"><td id="c" style="height: 20px">C</td><td id="d" style="height: 20px">D</td></tr>
  </table>
</body>"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 300.0, 200.0, &mut text);
    let table = scene.rect(find_id(&doc, "t")).unwrap();
    let caption = scene.rect(find_id(&doc, "cap")).unwrap();
    let r1 = scene.rect(find_id(&doc, "r1")).unwrap();
    let r2 = scene.rect(find_id(&doc, "r2")).unwrap();
    assert_eq!((table.width, table.height), (300.0, 70.0));
    assert_eq!(
        (caption.x, caption.y, caption.width, caption.height),
        (0.0, 0.0, 300.0, 20.0)
    );
    assert_eq!((r1.y, r1.height), (20.0, 30.0));
    assert_eq!((r2.y, r2.height), (50.0, 20.0));
}
