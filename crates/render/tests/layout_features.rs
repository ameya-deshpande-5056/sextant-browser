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
<body><div class="block">alpha beta gamma delta epsilon zeta <span id="chip" class="chip"></span></div>"#;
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
"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 300.0, 300.0, &mut text);

    let rel = scene
        .rect(find_id(&doc, "rel"))
        .expect("expected test value");
    assert_eq!(
        (rel.x, rel.y, rel.width, rel.height),
        (30.0, 20.0, 100.0, 50.0)
    );

    // Relative offset must not change the 50px flow height consumed by #rel.
    let after = scene
        .rect(find_id(&doc, "after"))
        .expect("expected test value");
    assert_eq!(after.y, 50.0);
    assert_eq!(after.x, 0.0);

    let abs = scene
        .rect(find_id(&doc, "abs"))
        .expect("expected test value");
    assert_eq!(abs.x, 100.0); // 30 + 100 - 10 - 20
    assert_eq!(abs.y, 25.0); // 20 + 5
    assert_eq!((abs.width, abs.height), (20.0, 20.0));

    let fixed = scene
        .rect(find_id(&doc, "fixed"))
        .expect("expected test value");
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
"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 240.0, 300.0, &mut text);

    let float_rect = scene
        .rect(find_id(&doc, "fl"))
        .expect("expected test value");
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

    let cleared = scene
        .rect(find_id(&doc, "cleared"))
        .expect("expected test value");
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
"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 300.0, 300.0, &mut text);

    let table = scene.rect(find_id(&doc, "t")).expect("expected test value");
    assert_eq!(
        (table.x, table.y, table.width, table.height),
        (0.0, 0.0, 200.0, 70.0)
    );

    let r1 = scene
        .rect(find_id(&doc, "r1"))
        .expect("expected test value");
    assert_eq!((r1.y, r1.height), (0.0, 30.0));
    let r2 = scene
        .rect(find_id(&doc, "r2"))
        .expect("expected test value");
    assert_eq!((r2.y, r2.height), (30.0, 40.0));

    let a1 = scene
        .rect(find_id(&doc, "a1"))
        .expect("expected test value");
    let b1 = scene
        .rect(find_id(&doc, "b1"))
        .expect("expected test value");
    assert_eq!((a1.x, a1.y, a1.width, a1.height), (0.0, 0.0, 100.0, 30.0));
    assert_eq!((b1.x, b1.y, b1.width, b1.height), (100.0, 0.0, 100.0, 30.0));

    // Second row: the shorter cell stretches to the 40px row height.
    let a2 = scene
        .rect(find_id(&doc, "a2"))
        .expect("expected test value");
    let b2 = scene
        .rect(find_id(&doc, "b2"))
        .expect("expected test value");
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
<body><div id="a" class="a"></div><div id="b" class="b"></div>"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 200.0, 200.0, &mut text);
    let a = scene.rect(find_id(&doc, "a")).expect("expected test value");
    let b = scene.rect(find_id(&doc, "b")).expect("expected test value");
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
</div>"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 600.0, 200.0, &mut text);
    let outer = scene
        .rect(find_id(&doc, "outer"))
        .expect("expected test value");
    let left = scene
        .rect(find_id(&doc, "left"))
        .expect("expected test value");
    let right = scene
        .rect(find_id(&doc, "right"))
        .expect("expected test value");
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
<body><div id="b"></div>"##;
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
"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 300.0, 200.0, &mut text);
    let table = scene.rect(find_id(&doc, "t")).expect("expected test value");
    assert_eq!((table.width, table.height), (300.0, 50.0));
    let a = scene.rect(find_id(&doc, "a")).expect("expected test value");
    let b = scene.rect(find_id(&doc, "b")).expect("expected test value");
    let c = scene.rect(find_id(&doc, "c")).expect("expected test value");
    let d = scene.rect(find_id(&doc, "d")).expect("expected test value");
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
"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 300.0, 200.0, &mut text);
    let table = scene.rect(find_id(&doc, "t")).expect("expected test value");
    let caption = scene
        .rect(find_id(&doc, "cap"))
        .expect("expected test value");
    let r1 = scene
        .rect(find_id(&doc, "r1"))
        .expect("expected test value");
    let r2 = scene
        .rect(find_id(&doc, "r2"))
        .expect("expected test value");
    assert_eq!((table.width, table.height), (300.0, 70.0));
    assert_eq!(
        (caption.x, caption.y, caption.width, caption.height),
        (0.0, 0.0, 300.0, 20.0)
    );
    assert_eq!((r1.y, r1.height), (20.0, 30.0));
    assert_eq!((r2.y, r2.height), (50.0, 20.0));
}

#[test]
fn border_collapse_shares_borders_and_updates_table_box() {
    let html = r##"<!doctype html>
<style>
  body { margin: 0px; width: 320px; }
  table { width: 300px; border: 2px solid #000000; }
  td { height: 20px; border: 4px solid #ff0000; }
  #sep { border-collapse: separate; }
  #col { border-collapse: collapse; }
</style>
<body>
  <table id="sep"><tr><td id="s1"></td><td id="s2"></td></tr></table>
  <table id="col"><tr><td id="c1"></td><td id="c2"></td></tr></table>
"##;
    let doc = sextant_html::parse_html(html);
    let styled = sextant_render::style::style_document_with_viewport(&doc, 320.0, 100.0);
    assert_eq!(
        styled
            .style(find_id(&doc, "sep"))
            .expect("expected test value")
            .border_collapse,
        sextant_render::style::BorderCollapseMode::Separate
    );
    assert_eq!(
        styled
            .style(find_id(&doc, "col"))
            .expect("expected test value")
            .border_collapse,
        sextant_render::style::BorderCollapseMode::Collapse
    );

    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 320.0, 100.0, &mut text);
    let sep = scene
        .rect(find_id(&doc, "sep"))
        .expect("expected test value");
    let col = scene
        .rect(find_id(&doc, "col"))
        .expect("expected test value");
    assert_eq!(
        (sep.x, sep.y, sep.width, sep.height),
        (0.0, 0.0, 300.0, 24.0),
        "separate table includes its own 2px border twice"
    );
    assert_eq!(
        (col.x, col.y, col.width, col.height),
        (0.0, 24.0, 300.0, 28.0),
        "collapsed table uses 4px collapsed outer borders in its used height"
    );
    let s1 = scene
        .rect(find_id(&doc, "s1"))
        .expect("expected test value");
    let c1 = scene
        .rect(find_id(&doc, "c1"))
        .expect("expected test value");
    assert_eq!((s1.x, s1.y, s1.width, s1.height), (2.0, 2.0, 148.0, 20.0));
    assert_eq!((c1.x, c1.y, c1.width, c1.height), (4.0, 28.0, 146.0, 20.0));

    let pm = sextant_render::render_html_to_pixmap(html, 320, 100, &mut text);
    let data = pm.data_as_u8_slice();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 320 + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    let black = [0, 0, 0, 255];
    let red = [255, 0, 0, 255];
    let white = [255, 255, 255, 255];
    // Separate table at y=10: table border is black; adjacent 4px cell borders double to 8px.
    assert_eq!(px(1, 10), black, "separate table outer border");
    assert_eq!(px(3, 10), red, "separate cell left border");
    assert_eq!(
        px(145, 10),
        white,
        "separate cell interior before shared borders"
    );
    assert_eq!(px(147, 10), red, "separate left cell right border");
    assert_eq!(px(151, 10), red, "separate right cell left border");
    assert_eq!(
        px(155, 10),
        white,
        "separate cell interior after shared borders"
    );
    // Collapsed table at y=36: cell border wins the outer tie and is 4px, not 2px black.
    assert_eq!(
        px(1, 36),
        red,
        "collapsed outer border uses wider cell border"
    );
    assert_eq!(px(3, 36), red, "collapsed outer border width");
    assert_eq!(px(147, 36), white, "no doubled shared border on left");
    assert_eq!(px(149, 36), red, "shared collapsed border left half");
    assert_eq!(px(151, 36), red, "shared collapsed border right half");
    assert_eq!(px(153, 36), white, "no doubled shared border on right");
    assert_eq!(px(297, 36), red, "collapsed right outer border");
}

#[test]
fn border_collapse_shares_borders_between_adjacent_rows() {
    let html = r##"<!doctype html>
<style>
  body { margin: 0px; width: 120px; }
  table { width: 100px; border: 2px solid #000000; border-collapse: collapse; }
  td { height: 20px; border: 4px solid #ff0000; }
</style>
<body>
  <table id="t"><tr><td id="r1"></td></tr><tr><td id="r2"></td></tr></table>
"##;
    let mut text = TextEngine::new();
    let doc = sextant_html::parse_html(html);
    let scene = compute_scene(&doc, 120.0, 100.0, &mut text);
    let table = scene.rect(find_id(&doc, "t")).expect("expected test value");
    assert_eq!((table.width, table.height), (100.0, 48.0));
    let pm = sextant_render::render_html_to_pixmap(html, 120, 100, &mut text);
    let data = pm.data_as_u8_slice();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 120 + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    let red = [255, 0, 0, 255];
    let white = [255, 255, 255, 255];
    // Shared row boundary is one 4px strip at y=22..26, not two doubled 4px borders.
    assert_eq!(px(50, 21), white);
    assert_eq!(px(50, 22), red);
    assert_eq!(px(50, 25), red);
    assert_eq!(px(50, 26), white);
}

#[test]
fn caption_side_top_and_bottom_place_captions_outside_table_border() {
    let html = r##"<!doctype html>
<style>
  body { margin: 0px; width: 320px; }
  table { width: 200px; border: 4px solid #000000; }
  caption { height: 20px; background-color: #00ff00; }
  #top { caption-side: top; }
  #bottom { caption-side: bottom; }
  #after { height: 10px; width: 50px; background-color: #0000ff; }
</style>
<body>
  <table id="top"><caption id="topcap"></caption><tr><td id="tdtop" style="height: 30px"></td></tr></table>
  <table id="bottom"><caption id="botcap"></caption><tr><td id="tdbot" style="height: 30px"></td></tr></table>
  <div id="after"></div>
"##;
    let doc = sextant_html::parse_html(html);
    let styled = sextant_render::style::style_document_with_viewport(&doc, 320.0, 200.0);
    assert_eq!(
        styled
            .style(find_id(&doc, "top"))
            .expect("expected test value")
            .caption_side,
        sextant_render::style::CaptionSideMode::Top
    );
    assert_eq!(
        styled
            .style(find_id(&doc, "bottom"))
            .expect("expected test value")
            .caption_side,
        sextant_render::style::CaptionSideMode::Bottom
    );
    assert_eq!(
        styled
            .style(find_id(&doc, "botcap"))
            .expect("expected test value")
            .caption_side,
        sextant_render::style::CaptionSideMode::Bottom
    );

    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 320.0, 200.0, &mut text);
    let top = scene
        .rect(find_id(&doc, "top"))
        .expect("expected test value");
    let bottom = scene
        .rect(find_id(&doc, "bottom"))
        .expect("expected test value");
    let topcap = scene
        .rect(find_id(&doc, "topcap"))
        .expect("expected test value");
    let botcap = scene
        .rect(find_id(&doc, "botcap"))
        .expect("expected test value");
    let tdtop = scene
        .rect(find_id(&doc, "tdtop"))
        .expect("expected test value");
    let tdbot = scene
        .rect(find_id(&doc, "tdbot"))
        .expect("expected test value");
    let after = scene
        .rect(find_id(&doc, "after"))
        .expect("expected test value");

    assert_eq!(
        (top.x, top.y, top.width, top.height),
        (0.0, 0.0, 200.0, 58.0)
    );
    assert_eq!(
        (bottom.x, bottom.y, bottom.width, bottom.height),
        (0.0, 58.0, 200.0, 58.0)
    );
    assert_eq!(
        (topcap.x, topcap.y, topcap.width, topcap.height),
        (0.0, 0.0, 200.0, 20.0),
        "top caption sits above the table border box"
    );
    assert_eq!(
        (botcap.x, botcap.y, botcap.width, botcap.height),
        (0.0, 96.0, 200.0, 20.0),
        "bottom caption sits below the table border box"
    );
    assert_eq!((tdtop.x, tdtop.y), (4.0, 24.0));
    assert_eq!((tdbot.x, tdbot.y), (4.0, 62.0));
    assert_eq!(
        (after.x, after.y, after.width, after.height),
        (0.0, 116.0, 50.0, 10.0),
        "following block is pushed below both captioned tables"
    );

    let pm = sextant_render::render_html_to_pixmap(html, 320, 200, &mut text);
    let data = pm.data_as_u8_slice();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 320 + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    let black = [0, 0, 0, 255];
    let green = [0, 255, 0, 255];
    let white = [255, 255, 255, 255];
    let blue = [0, 0, 255, 255];
    // Top table: green caption y=0..20, then black top border y=20..24.
    assert_eq!(px(10, 19), green, "top caption is visible above border");
    assert_eq!(px(10, 20), black, "top table border starts below caption");
    assert_eq!(px(100, 30), white, "top table cell interior");
    // Bottom table: grid y=58..96 with black top/bottom borders, caption y=96..116.
    assert_eq!(px(100, 58), black, "bottom table top border");
    assert_eq!(px(100, 70), white, "bottom table cell interior");
    assert_eq!(px(100, 95), black, "bottom table border is above caption");
    assert_eq!(
        px(10, 96),
        green,
        "bottom caption starts below bottom border"
    );
    assert_eq!(px(10, 115), green, "bottom caption fully visible");
    // Following block starts after the bottom caption.
    assert_eq!(px(10, 115), green);
    assert_eq!(
        px(10, 116),
        blue,
        "following block offset by caption height"
    );
    assert_eq!(px(10, 125), blue);
}

#[test]
fn bare_table_cell_is_wrapped_in_anonymous_row_and_table() {
    let html = r##"<!doctype html>
<style>
  body { margin: 0px; width: 120px; }
  #before { height: 10px; background-color: #0000ff; }
  #cell {
    display: table-cell;
    border-collapse: collapse;
    height: 20px;
    border: 4px solid #ff0000;
    background-color: #00ff00;
  }
  #after { height: 10px; background-color: #0000ff; }
</style>
<body><div id="before"></div><div id="cell"></div><div id="after"></div>"##;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 120.0, 100.0, &mut text);
    let cell = scene
        .rect(find_id(&doc, "cell"))
        .expect("expected test value");
    let after = scene
        .rect(find_id(&doc, "after"))
        .expect("expected test value");
    assert_eq!(
        (cell.x, cell.y, cell.width, cell.height),
        (4.0, 14.0, 112.0, 20.0),
        "bare table-cell gets collapsed anonymous-table cell geometry"
    );
    assert_eq!(
        (after.x, after.y, after.width, after.height),
        (0.0, 38.0, 120.0, 10.0),
        "following block is pushed below the anonymous table box"
    );

    let pm = sextant_render::render_html_to_pixmap(html, 120, 100, &mut text);
    let data = pm.data_as_u8_slice();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 120 + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    let red = [255, 0, 0, 255];
    let green = [0, 255, 0, 255];
    let blue = [0, 0, 255, 255];
    assert_eq!(
        px(1, 11),
        red,
        "anonymous table paints collapsed outer border"
    );
    assert_eq!(px(50, 20), green, "anonymous cell paints its background");
    assert_eq!(
        px(50, 35),
        red,
        "anonymous table paints collapsed bottom border"
    );
    assert_eq!(
        px(10, 39),
        blue,
        "following block starts after anonymous table"
    );
}

#[test]
fn adjacent_bare_table_cells_share_anonymous_table_row_with_separate_borders() {
    let html = r##"<!doctype html>
<style>
  body { margin: 0px; width: 200px; }
  #before { height: 10px; }
  .cell {
    display: table-cell;
    height: 30px;
    border: 2px solid #ff0000;
    background-color: #00ff00;
  }
  #after { height: 10px; background-color: #0000ff; }
</style>
<body>
  <div id="before"></div>
  <div id="left" class="cell"></div>
  <div id="right" class="cell"></div>
  <div id="after"></div>
"##;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 200.0, 100.0, &mut text);
    let left = scene
        .rect(find_id(&doc, "left"))
        .expect("expected test value");
    let right = scene
        .rect(find_id(&doc, "right"))
        .expect("expected test value");
    let after = scene
        .rect(find_id(&doc, "after"))
        .expect("expected test value");
    assert_eq!(
        (left.x, left.y, left.width, left.height),
        (0.0, 10.0, 100.0, 30.0)
    );
    assert_eq!(
        (right.x, right.y, right.width, right.height),
        (100.0, 10.0, 100.0, 30.0)
    );
    assert_eq!(
        (after.x, after.y, after.width, after.height),
        (0.0, 40.0, 200.0, 10.0),
        "both anonymous cells share one row and push the next block down once"
    );
    let pm = sextant_render::render_html_to_pixmap(html, 200, 100, &mut text);
    let data = pm.data_as_u8_slice();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 200 + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    assert_eq!(px(50, 11), [255, 0, 0, 255], "left cell top border");
    assert_eq!(px(50, 20), [0, 255, 0, 255], "left cell background");
    assert_eq!(px(99, 20), [255, 0, 0, 255], "left cell right border");
    assert_eq!(px(101, 20), [255, 0, 0, 255], "right cell left border");
    assert_eq!(px(150, 20), [0, 255, 0, 255], "right cell background");
    assert_eq!(
        px(10, 41),
        [0, 0, 255, 255],
        "following block after anonymous row"
    );
}

#[test]
fn bare_table_row_with_cells_is_wrapped_in_anonymous_table() {
    let html = r##"<!doctype html>
<style>
  body { margin: 0px; width: 200px; }
  #row { display: table-row; }
  .cell {
    display: table-cell;
    height: 30px;
    border: 2px solid #ff0000;
    background-color: #00ff00;
  }
  #after { height: 10px; background-color: #0000ff; }
</style>
<body>
  <div id="row">
    <div id="left" class="cell"></div>
    <div id="right" class="cell"></div>
  </div>
  <div id="after"></div>
"##;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 200.0, 100.0, &mut text);
    let row = scene
        .rect(find_id(&doc, "row"))
        .expect("expected test value");
    let left = scene
        .rect(find_id(&doc, "left"))
        .expect("expected test value");
    let right = scene
        .rect(find_id(&doc, "right"))
        .expect("expected test value");
    let after = scene
        .rect(find_id(&doc, "after"))
        .expect("expected test value");
    assert_eq!(
        (row.x, row.y, row.width, row.height),
        (0.0, 0.0, 200.0, 30.0)
    );
    assert_eq!(
        (left.x, left.y, left.width, left.height),
        (0.0, 0.0, 100.0, 30.0)
    );
    assert_eq!(
        (right.x, right.y, right.width, right.height),
        (100.0, 0.0, 100.0, 30.0)
    );
    assert_eq!(
        (after.x, after.y, after.width, after.height),
        (0.0, 30.0, 200.0, 10.0),
        "bare row wraps cells in one anonymous table row"
    );
    let pm = sextant_render::render_html_to_pixmap(html, 200, 100, &mut text);
    let data = pm.data_as_u8_slice();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 200 + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    assert_eq!(px(50, 1), [255, 0, 0, 255], "first cell top border");
    assert_eq!(px(150, 15), [0, 255, 0, 255], "second cell background");
    assert_eq!(
        px(10, 31),
        [0, 0, 255, 255],
        "following block after anonymous table"
    );
}

#[test]
fn border_collapse_row_group_and_row_borders_win_over_cell_borders() {
    let html = r##"<!doctype html>
<style>
  body { margin: 0px; width: 220px; }
  table { width: 200px; border: 2px solid #000000; border-collapse: collapse; }
  tbody { border: 6px solid #0000ff; }
  td { height: 20px; border: 4px solid #ff0000; }
  #r2 { border-top: 8px solid #00ff00; }
</style>
<body>
  <table id="t">
    <tbody id="g">
      <tr id="r1"><td id="a"></td><td id="b"></td></tr>
      <tr id="r2"><td id="c"></td><td id="d"></td></tr>
    </tbody>
  </table>
"##;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 220.0, 100.0, &mut text);
    let table = scene.rect(find_id(&doc, "t")).expect("expected test value");
    let group = scene.rect(find_id(&doc, "g")).expect("expected test value");
    let a = scene.rect(find_id(&doc, "a")).expect("expected test value");
    let c = scene.rect(find_id(&doc, "c")).expect("expected test value");
    assert_eq!(
        (table.x, table.y, table.width, table.height),
        (0.0, 0.0, 200.0, 52.0),
        "tbody 6px border wins the outer tie and is included in table height"
    );
    assert_eq!(
        (group.x, group.y, group.width, group.height),
        (6.0, 6.0, 188.0, 40.0)
    );
    assert_eq!(
        (a.x, a.y, a.width, a.height),
        (6.0, 6.0, 94.0, 20.0),
        "cells sit inside the row-group outer border"
    );
    assert_eq!(
        (c.x, c.y, c.width, c.height),
        (6.0, 26.0, 94.0, 20.0),
        "second row follows the first row"
    );

    let pm = sextant_render::render_html_to_pixmap(html, 220, 100, &mut text);
    let data = pm.data_as_u8_slice();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 220 + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    let blue = [0, 0, 255, 255];
    let green = [0, 255, 0, 255];
    let red = [255, 0, 0, 255];
    let white = [255, 255, 255, 255];
    assert_eq!(
        px(1, 1),
        blue,
        "row-group border wins outer top-left corner"
    );
    assert_eq!(px(100, 1), blue, "row-group border wins outer top");
    assert_eq!(px(1, 25), blue, "row-group border wins outer left");
    assert_eq!(px(198, 25), blue, "row-group border wins outer right");
    assert_eq!(px(100, 51), blue, "row-group border wins outer bottom");
    assert_eq!(
        px(50, 23),
        green,
        "row 8px top border wins shared edge and paints above the cell strip"
    );
    assert_eq!(px(50, 29), green, "shared row border is 8px wide");
    assert_eq!(px(50, 30), white, "shared row border paints once");
    assert_eq!(px(50, 21), white, "shared row border starts at y=22");
    assert_eq!(
        px(50, 22),
        green,
        "shared row border covers its first pixel row"
    );
    assert_ne!(
        px(50, 23),
        red,
        "cell 4px border does not win the shared edge"
    );
}

#[test]
fn border_collapse_ignores_row_group_padding() {
    let html = r##"<!doctype html>
<style>
  body { margin: 0px; width: 220px; }
  table { width: 200px; border: 2px solid #000000; border-collapse: collapse; }
  tbody { padding: 10px 12px; border: 6px solid #0000ff; background-color: #ffff00; }
  td { height: 20px; border: 4px solid #ff0000; background-color: #00ff00; }
</style>
<body>
  <table id="t">
    <tbody id="g">
      <tr id="r"><td id="a"></td><td id="b"></td></tr>
    </tbody>
  </table>
"##;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 220.0, 100.0, &mut text);
    let table = scene.rect(find_id(&doc, "t")).expect("expected test value");
    let group = scene.rect(find_id(&doc, "g")).expect("expected test value");
    let row = scene.rect(find_id(&doc, "r")).expect("expected test value");
    let a = scene.rect(find_id(&doc, "a")).expect("expected test value");
    let b = scene.rect(find_id(&doc, "b")).expect("expected test value");
    assert_eq!(
        (table.x, table.y, table.width, table.height),
        (0.0, 0.0, 200.0, 32.0),
        "row-group padding is ignored, so table height is borders plus row height"
    );
    assert_eq!(
        (group.x, group.y, group.width, group.height),
        (6.0, 6.0, 188.0, 20.0),
        "row-group box has no padding area"
    );
    assert_eq!(
        (row.x, row.y, row.width, row.height),
        (6.0, 6.0, 188.0, 20.0),
        "row starts right inside the row-group border"
    );
    assert_eq!(
        (a.x, a.y, a.width, a.height),
        (6.0, 6.0, 94.0, 20.0),
        "first cell is not inset by row-group padding"
    );
    assert_eq!(
        (b.x, b.y, b.width, b.height),
        (100.0, 6.0, 94.0, 20.0),
        "second cell shares the row"
    );

    let pm = sextant_render::render_html_to_pixmap(html, 220, 100, &mut text);
    let data = pm.data_as_u8_slice();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 220 + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    let blue = [0, 0, 255, 255];
    let green = [0, 255, 0, 255];
    assert_eq!(px(1, 1), blue, "outer border from row-group");
    assert_eq!(px(50, 3), blue, "row-group border is 6px wide");
    assert_eq!(
        px(50, 8),
        green,
        "cell content starts right inside the border"
    );
    assert_eq!(px(50, 29), blue, "row-group bottom border at y=26..32");
}

#[test]
fn rtl_table_places_first_column_on_the_right() {
    let html = r##"<!doctype html>
<style>
  body { margin: 0px; width: 220px; }
  table { width: 200px; direction: rtl; border: 2px solid #000000; }
  td { height: 20px; border: 2px solid #ff0000; background-color: #00ff00; }
</style>
<body>
  <table id="t"><tr><td id="first"></td><td id="second"></td></tr></table>
"##;
    let doc = sextant_html::parse_html(html);
    let styled = sextant_render::style::style_document_with_viewport(&doc, 220.0, 100.0);
    assert_eq!(
        styled
            .style(find_id(&doc, "t"))
            .expect("expected test value")
            .direction,
        sextant_render::style::DirectionMode::Rtl
    );
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 220.0, 100.0, &mut text);
    let first = scene.rect(find_id(&doc, "first")).expect("first rect");
    let second = scene.rect(find_id(&doc, "second")).expect("second rect");
    assert_eq!(
        (first.x, first.y, first.width, first.height),
        (100.0, 2.0, 98.0, 20.0),
        "first logical cell is in the rightmost column under direction: rtl"
    );
    assert_eq!(
        (second.x, second.y, second.width, second.height),
        (2.0, 2.0, 98.0, 20.0),
        "second logical cell is in the leftmost column under direction: rtl"
    );
}

#[test]
fn table_border_spacing_applies_in_separate_mode() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0px; width: 200px; }
  table { width: 200px; border-spacing: 10px 5px; }
  td { height: 20px; background-color: #00ff00; }
</style>
<body>
  <table id="t">
    <tr id="r1"><td id="a"></td><td id="b"></td></tr>
    <tr id="r2"><td id="c"></td><td id="d"></td></tr>
  </table>
"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 200.0, 200.0, &mut text);
    let table = scene.rect(find_id(&doc, "t")).expect("table rect");
    assert_eq!((table.width, table.height), (200.0, 45.0));
    let a = scene.rect(find_id(&doc, "a")).expect("a rect");
    let b = scene.rect(find_id(&doc, "b")).expect("b rect");
    let c = scene.rect(find_id(&doc, "c")).expect("c rect");
    assert_eq!((a.x, a.y, a.width), (0.0, 0.0, 95.0));
    assert_eq!((b.x, b.y, b.width), (105.0, 0.0, 95.0));
    assert_eq!((c.x, c.y), (0.0, 25.0));
}

#[test]
fn table_border_spacing_ignored_in_collapsed_mode() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0px; width: 200px; }
  table { width: 200px; border-collapse: collapse; border-spacing: 10px 5px; }
  td { height: 20px; background-color: #00ff00; }
</style>
<body>
  <table id="t">
    <tr id="r1"><td id="a"></td><td id="b"></td></tr>
    <tr id="r2"><td id="c"></td><td id="d"></td></tr>
  </table>
"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 200.0, 200.0, &mut text);
    let table = scene.rect(find_id(&doc, "t")).expect("table rect");
    assert_eq!((table.width, table.height), (200.0, 40.0));
    let b = scene.rect(find_id(&doc, "b")).expect("b rect");
    let c = scene.rect(find_id(&doc, "c")).expect("c rect");
    assert_eq!(b.x, 100.0);
    assert_eq!(c.y, 20.0);
}

#[test]
fn border_collapse_colgroup_border_wins_over_cell_borders() {
    let html = r##"<!doctype html>
<style>
  body { margin: 0px; width: 220px; }
  table { width: 200px; border: 2px solid #000000; border-collapse: collapse; }
  colgroup.first { border-right: 6px solid #0000ff; }
  td { height: 20px; border: 4px solid #ff0000; }
</style>
<body>
  <table id="t">
    <colgroup class="first" span="1"></colgroup>
    <colgroup span="1"></colgroup>
    <tr><td id="a"></td><td id="b"></td></tr>
  </table>
</body>"##;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 220.0, 100.0, &mut text);
    let table = scene.rect(find_id(&doc, "t")).expect("expected test value");
    let a = scene.rect(find_id(&doc, "a")).expect("expected test value");
    let b = scene.rect(find_id(&doc, "b")).expect("expected test value");
    assert_eq!(
        (table.x, table.y, table.width, table.height),
        (0.0, 0.0, 200.0, 28.0),
        "colgroup border participates in collapsed outer sizing"
    );
    assert_eq!((a.x, a.y, a.width, a.height), (4.0, 4.0, 96.0, 20.0));
    assert_eq!((b.x, b.y, b.width, b.height), (100.0, 4.0, 96.0, 20.0));

    let pm = sextant_render::render_html_to_pixmap(html, 220, 100, &mut text);
    let data = pm.data_as_u8_slice();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 220 + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    let blue = [0, 0, 255, 255];
    let red = [255, 0, 0, 255];
    let white = [255, 255, 255, 255];
    // outer left/right use the cell border (4px) over the table border (2px)
    assert_eq!(px(0, 10), red, "outer left uses cell border");
    assert_eq!(px(199, 10), red, "outer right uses cell border");
    // shared edge uses the wider colgroup border, painted once
    assert_eq!(
        px(98, 10),
        blue,
        "colgroup border wins shared edge left half"
    );
    assert_eq!(px(99, 10), blue, "colgroup border wins shared edge");
    assert_eq!(px(100, 10), blue, "colgroup border center");
    assert_eq!(px(101, 10), blue, "colgroup border wins shared edge");
    assert_eq!(
        px(102, 10),
        blue,
        "colgroup border wins shared edge right half"
    );
    assert_eq!(px(96, 10), white, "shared border painted once on the left");
    assert_eq!(
        px(103, 10),
        white,
        "shared border painted once on the right"
    );
    assert_ne!(px(100, 10), red, "cell border does not win the shared edge");
}

#[test]
fn border_collapse_col_border_wins_over_cell_borders() {
    let html = r##"<!doctype html>
<style>
  body { margin: 0px; width: 220px; }
  table { width: 200px; border: 2px solid #000000; border-collapse: collapse; }
  col.first { border-right: 6px solid #0000ff; }
  td { height: 20px; border: 4px solid #ff0000; }
</style>
<body>
  <table id="t">
    <col class="first">
    <col>
    <tr><td id="a"></td><td id="b"></td></tr>
  </table>
</body>"##;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 220.0, 100.0, &mut text);
    let table = scene.rect(find_id(&doc, "t")).expect("expected test value");
    let a = scene.rect(find_id(&doc, "a")).expect("expected test value");
    let b = scene.rect(find_id(&doc, "b")).expect("expected test value");
    assert_eq!(
        (table.x, table.y, table.width, table.height),
        (0.0, 0.0, 200.0, 28.0)
    );
    assert_eq!((a.x, a.y, a.width, a.height), (4.0, 4.0, 96.0, 20.0));
    assert_eq!((b.x, b.y, b.width, b.height), (100.0, 4.0, 96.0, 20.0));

    let pm = sextant_render::render_html_to_pixmap(html, 220, 100, &mut text);
    let data = pm.data_as_u8_slice();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 220 + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    let blue = [0, 0, 255, 255];
    let red = [255, 0, 0, 255];
    let white = [255, 255, 255, 255];
    assert_eq!(px(98, 10), blue);
    assert_eq!(px(99, 10), blue);
    assert_eq!(px(100, 10), blue);
    assert_eq!(px(101, 10), blue);
    assert_eq!(px(102, 10), blue);
    assert_eq!(px(96, 10), white);
    assert_eq!(px(103, 10), white);
    assert_ne!(px(100, 10), red);
}

#[test]
fn background_clip_padding_and_content_box() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0; background: white; }
  .box {
    width: 100px;
    height: 60px;
    padding: 10px;
    border: 10px solid #000000;
    background: #ff0000;
  }
  #pad { background-clip: padding-box; }
  #cnt { background-clip: content-box; }
</style>
<body>
  <div id="pad" class="box"></div>
  <div id="cnt" class="box"></div>
</body>"#;
    let doc = sextant_html::parse_html(html);
    let styled = sextant_render::style_document(&doc);
    assert_eq!(
        styled
            .style(find_id(&doc, "pad"))
            .expect("pad style")
            .background_clip,
        sextant_render::BackgroundClipMode::PaddingBox
    );
    assert_eq!(
        styled
            .style(find_id(&doc, "cnt"))
            .expect("cnt style")
            .background_clip,
        sextant_render::BackgroundClipMode::ContentBox
    );
    let mut text = TextEngine::new();
    let pm = sextant_render::render_html_to_pixmap(html, 160, 140, &mut text);
    let data = pm.data_as_u8_slice();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 160 + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    let red = [255, 0, 0, 255];
    let black = [0, 0, 0, 255];
    let white = [255, 255, 255, 255];

    // #pad (y = 0..60, border 10, padding 10): border black, padding & content red.
    assert_eq!(px(5, 5), black);
    assert_eq!(px(15, 15), red);
    assert_eq!(px(50, 30), red);
    assert_eq!(px(50, 55), black);

    // #cnt (y = 60..120, border 10, padding 10): border black, padding white, content red.
    assert_eq!(px(5, 65), black);
    assert_eq!(px(15, 75), white);
    assert_eq!(px(50, 90), red);
    assert_eq!(px(50, 115), black);
}

#[test]
fn overflow_hidden_clips_child_to_padding_box() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0; background: white; }
  #clip {
    width: 80px;
    height: 60px;
    border: 5px solid #000000;
    overflow: hidden;
    background: #eeeeee;
  }
  #child {
    width: 140px;
    height: 120px;
    background: #ff0000;
  }
</style>
<body>
  <div id="clip"><div id="child"></div></div>
</body>"#;
    let mut text = TextEngine::new();
    let pm = sextant_render::render_html_to_pixmap(html, 180, 150, &mut text);
    let data = pm.data_as_u8_slice();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 180 + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    let red = [255, 0, 0, 255];
    let black = [0, 0, 0, 255];
    let white = [255, 255, 255, 255];

    // Inside padding box: red child is visible.
    assert_eq!(px(20, 20), red);
    // On border: black border stays visible (child clipped to padding box).
    assert_eq!(px(2, 20), black);
    // Outside right & bottom edges: clipped to white backdrop.
    assert_eq!(px(100, 20), white);
    assert_eq!(px(20, 80), white);
}

#[test]
fn css_grid_tracks_px_fr_and_gap() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0; }
  #g {
    display: grid;
    width: 320px;
    grid-template-columns: 100px 1fr 1fr;
    gap: 10px;
  }
  .item { height: 40px; }
</style>
<body>
  <div id="g">
    <div id="a" class="item"></div>
    <div id="b" class="item"></div>
    <div id="c" class="item"></div>
    <div id="d" class="item"></div>
  </div>
</body>"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 400.0, 200.0, &mut text);
    let a = scene.rect(find_id(&doc, "a")).expect("a");
    let b = scene.rect(find_id(&doc, "b")).expect("b");
    let c = scene.rect(find_id(&doc, "c")).expect("c");
    let d = scene.rect(find_id(&doc, "d")).expect("d");
    let g = scene.rect(find_id(&doc, "g")).expect("g");

    // Total width 320 - 2*10 gap - 100px fixed = 200px split across 2fr => 100px each.
    assert_eq!((a.x, a.y, a.width, a.height), (0.0, 0.0, 100.0, 40.0));
    assert_eq!((b.x, b.y, b.width, b.height), (110.0, 0.0, 100.0, 40.0));
    assert_eq!((c.x, c.y, c.width, c.height), (220.0, 0.0, 100.0, 40.0));
    // Second row starts at 40 + 10 = 50.
    assert_eq!((d.x, d.y, d.width, d.height), (0.0, 50.0, 100.0, 40.0));
    assert_eq!(g.height, 90.0);
}

#[test]
fn img_data_uri_png_renders_and_scales() {
    fn b64_encode(input: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in input.chunks(3) {
            let b0 = chunk[0];
            let b1 = *chunk.get(1).unwrap_or(&0);
            let b2 = *chunk.get(2).unwrap_or(&0);
            out.push(TABLE[(b0 >> 2) as usize] as char);
            out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
            if chunk.len() > 1 {
                out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(TABLE[(b2 & 0x3f) as usize] as char);
            } else {
                out.push('=');
            }
        }
        out
    }

    let mut src = sextant_render::Pixmap::new(2, 2);
    let buf = src.data_as_u8_slice_mut();
    // top-left: red, top-right: green, bottom-left: blue, bottom-right: yellow
    buf[0..4].copy_from_slice(&[255, 0, 0, 255]);
    buf[4..8].copy_from_slice(&[0, 255, 0, 255]);
    buf[8..12].copy_from_slice(&[0, 0, 255, 255]);
    buf[12..16].copy_from_slice(&[255, 255, 0, 255]);
    let png = sextant_render::encode_pixmap_png(src).expect("encode test png");
    let data_uri = format!("data:image/png;base64,{}", b64_encode(&png));

    let html = format!(
        r#"<!doctype html>
<style>
  body {{ margin: 0; background: white; }}
  #im {{ width: 40px; height: 20px; }}
</style>
<body><img id="im" src="{data_uri}"></body>"#
    );
    let doc = sextant_html::parse_html(&html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 80.0, 60.0, &mut text);
    let r = scene.rect(find_id(&doc, "im")).expect("img rect");
    assert_eq!((r.x, r.y, r.width, r.height), (0.0, 0.0, 40.0, 20.0));

    let pm = sextant_render::render_html_to_pixmap(&html, 80, 60, &mut text);
    let data = pm.data_as_u8_slice();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 80 + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    assert_eq!(px(10, 5), [255, 0, 0, 255]); // red
    assert_eq!(px(30, 5), [0, 255, 0, 255]); // green
    assert_eq!(px(10, 15), [0, 0, 255, 255]); // blue
    assert_eq!(px(30, 15), [255, 255, 0, 255]); // yellow
    assert_eq!(px(60, 40), [255, 255, 255, 255]); // outside backdrop
}

#[test]
fn overflow_single_axis_clips_only_specified_axis() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0; background: white; }
  #clip {
    width: 60px;
    height: 40px;
    overflow-x: clip;
    overflow-y: visible;
  }
  #child {
    width: 120px;
    height: 80px;
    background: #00aa00;
  }
</style>
<body><div id="clip"><div id="child"></div></div></body>"#;
    let mut text = TextEngine::new();
    let pm = sextant_render::render_html_to_pixmap(html, 150, 110, &mut text);
    let data = pm.data_as_u8_slice();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 150 + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    let green = [0, 0xaa, 0, 255];
    let white = [255, 255, 255, 255];

    assert_eq!(px(30, 20), green); // inside
    assert_eq!(px(80, 20), white); // clipped horizontally (x > 60)
    assert_eq!(px(30, 60), green); // visible vertically (y > 40)
    assert_eq!(px(80, 60), white); // still clipped horizontally below container
}

#[test]
fn border_styles_parsed_with_css21_conflict_ranks() {
    use sextant_render::BorderStyleMode;
    let html = r#"<!doctype html>
<style>
  #a { border-top: 5px hidden red; border-right: 5px double blue; border-bottom: 5px solid green; border-left: 5px dashed black; }
  #b { border-top: 5px dotted red; border-right: 5px ridge blue; border-bottom: 5px outset green; border-left: 5px inset black; }
</style>
<body><div id="a"></div><div id="b"></div></body>"#;
    let doc = sextant_html::parse_html(html);
    let styled = sextant_render::style_document(&doc);
    let a = styled.style(find_id(&doc, "a")).expect("style #a");
    let b = styled.style(find_id(&doc, "b")).expect("style #b");
    assert_eq!(
        a.border_styles,
        [
            BorderStyleMode::Hidden,
            BorderStyleMode::Double,
            BorderStyleMode::Solid,
            BorderStyleMode::Dashed
        ]
    );
    assert_eq!(
        b.border_styles,
        [
            BorderStyleMode::Dotted,
            BorderStyleMode::Ridge,
            BorderStyleMode::Outset,
            BorderStyleMode::Inset
        ]
    );
    assert!(BorderStyleMode::Hidden.conflict_rank() > BorderStyleMode::Double.conflict_rank());
    assert!(BorderStyleMode::Double.conflict_rank() > BorderStyleMode::Solid.conflict_rank());
    assert!(BorderStyleMode::Solid.conflict_rank() > BorderStyleMode::Dashed.conflict_rank());
    assert!(BorderStyleMode::Dashed.conflict_rank() > BorderStyleMode::Dotted.conflict_rank());
    assert!(BorderStyleMode::Dotted.conflict_rank() > BorderStyleMode::Ridge.conflict_rank());
    assert!(BorderStyleMode::Ridge.conflict_rank() > BorderStyleMode::Outset.conflict_rank());
    assert!(BorderStyleMode::Outset.conflict_rank() > BorderStyleMode::Groove.conflict_rank());
    assert!(BorderStyleMode::Groove.conflict_rank() > BorderStyleMode::Inset.conflict_rank());
    assert!(BorderStyleMode::Inset.conflict_rank() > BorderStyleMode::None.conflict_rank());
}

#[test]
fn img_preserves_aspect_ratio_when_single_dimension_set() {
    fn b64_encode(input: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in input.chunks(3) {
            let b0 = chunk[0];
            let b1 = *chunk.get(1).unwrap_or(&0);
            let b2 = *chunk.get(2).unwrap_or(&0);
            out.push(TABLE[(b0 >> 2) as usize] as char);
            out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(b2 & 0x3f) as usize] as char
            } else {
                '='
            });
        }
        out
    }

    let src = sextant_render::Pixmap::new(4, 2); // 2:1 aspect ratio
    let png = sextant_render::encode_pixmap_png(src).expect("encode 4x2 png");
    let data_uri = format!("data:image/png;base64,{}", b64_encode(&png));
    let html = format!(
        r#"<!doctype html>
<style>
  body {{ margin: 0; }}
  #w {{ width: 80px; }}
  #h {{ height: 30px; }}
</style>
<body><img id="w" src="{data_uri}"><img id="h" src="{data_uri}"></body>"#
    );
    let doc = sextant_html::parse_html(&html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 300.0, 200.0, &mut text);
    let rw = scene.rect(find_id(&doc, "w")).expect("w rect");
    let rh = scene.rect(find_id(&doc, "h")).expect("h rect");
    assert_eq!((rw.width, rw.height), (80.0, 40.0));
    assert_eq!((rh.width, rh.height), (60.0, 30.0));
}

#[test]
fn border_collapse_hidden_suppresses_and_style_rank_breaks_ties() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0; background: white; }
  table { border-collapse: collapse; width: 200px; }
  td { height: 24px; padding: 0; }
  #a { border-right: 6px dashed #ff0000; border-bottom: 6px hidden #000000; }
  #b { border-left: 6px solid #0000ff; border-bottom: 6px solid #00aa00; }
  #c { border-top: 6px solid #00aa00; }
</style>
<body>
  <table>
    <tr><td id="a"></td><td id="b"></td></tr>
    <tr><td id="c"></td><td></td></tr>
  </table>
</body>"#;
    let mut text = TextEngine::new();
    let pm = sextant_render::render_html_to_pixmap(html, 220, 80, &mut text);
    let data = pm.data_as_u8_slice();
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 220 + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    };
    let blue = [0, 0, 255, 255];
    let white = [255, 255, 255, 255];

    // Between #a and #b (x = 100): solid blue (rank 7) beats dashed red (rank 6) on equal 6px width.
    assert_eq!(px(100, 12), blue);
    // Between #a and #c (y = 24): hidden border on #a suppresses #c's 6px solid green border.
    assert_eq!(px(50, 24), white);
}

#[test]
fn anonymous_table_fixup_with_mixed_block_siblings() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0; }
  .blk { height: 20px; }
  .cell { display: table-cell; width: 60px; height: 30px; }
</style>
<body>
  <div id="b1" class="blk"></div>
  <div id="c1" class="cell"></div>
  <div id="c2" class="cell"></div>
  <div id="b2" class="blk"></div>
  <div id="c3" class="cell"></div>
</body>"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 240.0, 200.0, &mut text);
    let b1 = scene.rect(find_id(&doc, "b1")).expect("b1");
    let c1 = scene.rect(find_id(&doc, "c1")).expect("c1");
    let c2 = scene.rect(find_id(&doc, "c2")).expect("c2");
    let b2 = scene.rect(find_id(&doc, "b2")).expect("b2");
    let c3 = scene.rect(find_id(&doc, "c3")).expect("c3");

    assert_eq!((b1.y, b1.height), (0.0, 20.0));
    // c1 and c2 share the first anonymous row directly below b1.
    assert_eq!((c1.y, c2.y), (20.0, 20.0));
    assert!(c2.x >= c1.x + c1.width);
    // b2 follows the first anonymous table cleanly.
    assert_eq!(b2.y, 50.0);
    // c3 forms a separate anonymous table below b2.
    assert_eq!(c3.y, 70.0);
}

#[test]
fn upstream_background_clip_001_has_no_red_pixels() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/wpt_upstream/css/css-tables/background-clip-001.html");
    let html = std::fs::read_to_string(&path).expect("read upstream background-clip-001.html");
    let doc = sextant_html::parse_html(&html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 400.0, 300.0, &mut text);
    let t_rect = doc.find_by_tag("table").and_then(|id| scene.rect(id));
    let td_rect = doc.find_by_tag("td").and_then(|id| scene.rect(id));
    let pm = sextant_render::render_html_to_pixmap(&html, 400, 300, &mut text);
    let data = pm.data_as_u8_slice();

    let mut green_pixels = 0usize;
    let mut red_pixels = 0usize;
    let mut first_red = None;
    for (idx, px) in data.chunks_exact(4).enumerate() {
        if px[1] > 100 && px[0] < 40 && px[2] < 40 {
            green_pixels += 1;
        }
        if px[0] > 180 && px[1] < 40 && px[2] < 40 {
            red_pixels += 1;
            if first_red.is_none() {
                first_red = Some((idx % 400, idx / 400, [px[0], px[1], px[2], px[3]]));
            }
        }
    }
    assert_eq!(
        red_pixels, 0,
        "background-clip-001 must show NO red pixels (first_red={first_red:?}, table={t_rect:?}, td={td_rect:?})"
    );
    assert!(
        green_pixels >= 9000,
        "expected ~100x100 green square, got {green_pixels} green pixels"
    );
}

#[test]
fn upstream_border_conflict_resolution_has_no_red_pixels() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/wpt_upstream/css/css-tables/border-conflict-resolution.html");
    let html =
        std::fs::read_to_string(&path).expect("read upstream border-conflict-resolution.html");
    let mut text = TextEngine::new();
    let pm = sextant_render::render_html_to_pixmap(&html, 640, 320, &mut text);
    let data = pm.data_as_u8_slice();

    let mut red_pixels = 0usize;
    let mut first_red = None;
    for (idx, px) in data.chunks_exact(4).enumerate() {
        if px[0] > 180 && px[1] < 40 && px[2] < 40 {
            red_pixels += 1;
            if first_red.is_none() {
                first_red = Some((idx % 640, idx / 640, [px[0], px[1], px[2], px[3]]));
            }
        }
    }
    assert_eq!(
        red_pixels, 0,
        "border-conflict-resolution must show NO red borders (first_red={first_red:?})"
    );
}

#[test]
fn table_cell_width_zero_keeps_intrinsic_content_width() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0; }
  table { border-collapse: collapse; width: 120px; }
  td { padding: 0; }
  #z { width: 0; }
</style>
<body>
  <table><tr><td id="z">1</td><td id="n">2</td></tr></table>
</body>"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 200.0, 100.0, &mut text);
    let z = scene.rect(find_id(&doc, "z")).expect("cell #z");
    assert!(
        z.width > 0.0,
        "cell with width: 0 must keep intrinsic content width, got {z:?}"
    );
}

#[test]
fn table_mixes_direct_cell_and_explicit_row_without_overlap() {
    let html = r#"<!doctype html>
<style>
  body { margin: 0; }
  .tbl { display: table; }
  .row { display: table-row; }
  .cell { display: table-cell; width: 60px; height: 25px; }
</style>
<body>
  <div class="tbl">
    <div id="c1" class="cell"></div>
    <div class="row">
      <div id="c2" class="cell"></div>
      <div id="c3" class="cell"></div>
    </div>
  </div>
  <div id="after" style="height: 10px;"></div>
</body>"#;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 300.0, 200.0, &mut text);
    let c1 = scene.rect(find_id(&doc, "c1")).expect("c1");
    let c2 = scene.rect(find_id(&doc, "c2")).expect("c2");
    let c3 = scene.rect(find_id(&doc, "c3")).expect("c3");
    let after = scene.rect(find_id(&doc, "after")).expect("after");

    // c1 is wrapped in an anonymous row above the explicit row holding c2 and c3.
    assert_eq!(c1.y, 0.0);
    assert!(
        c2.y >= c1.y + c1.height,
        "explicit row must start below anonymous row: c1={c1:?}, c2={c2:?}"
    );
    assert_eq!(c2.y, c3.y);
    assert!(c3.x >= c2.x + c2.width);
    assert!(
        after.y >= c2.y + c2.height,
        "following block must clear both rows: c2={c2:?}, after={after:?}"
    );
}
