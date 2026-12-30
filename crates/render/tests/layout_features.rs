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
</body>"##;
    let doc = sextant_html::parse_html(html);
    let styled = sextant_render::style::style_document_with_viewport(&doc, 320.0, 100.0);
    assert_eq!(
        styled.style(find_id(&doc, "sep")).unwrap().border_collapse,
        sextant_render::style::BorderCollapseMode::Separate
    );
    assert_eq!(
        styled.style(find_id(&doc, "col")).unwrap().border_collapse,
        sextant_render::style::BorderCollapseMode::Collapse
    );

    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 320.0, 100.0, &mut text);
    let sep = scene.rect(find_id(&doc, "sep")).unwrap();
    let col = scene.rect(find_id(&doc, "col")).unwrap();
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
    let s1 = scene.rect(find_id(&doc, "s1")).unwrap();
    let c1 = scene.rect(find_id(&doc, "c1")).unwrap();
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
</body>"##;
    let mut text = TextEngine::new();
    let doc = sextant_html::parse_html(html);
    let scene = compute_scene(&doc, 120.0, 100.0, &mut text);
    let table = scene.rect(find_id(&doc, "t")).unwrap();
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
</body>"##;
    let doc = sextant_html::parse_html(html);
    let styled = sextant_render::style::style_document_with_viewport(&doc, 320.0, 200.0);
    assert_eq!(
        styled.style(find_id(&doc, "top")).unwrap().caption_side,
        sextant_render::style::CaptionSideMode::Top
    );
    assert_eq!(
        styled.style(find_id(&doc, "bottom")).unwrap().caption_side,
        sextant_render::style::CaptionSideMode::Bottom
    );
    assert_eq!(
        styled.style(find_id(&doc, "botcap")).unwrap().caption_side,
        sextant_render::style::CaptionSideMode::Bottom
    );

    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 320.0, 200.0, &mut text);
    let top = scene.rect(find_id(&doc, "top")).unwrap();
    let bottom = scene.rect(find_id(&doc, "bottom")).unwrap();
    let topcap = scene.rect(find_id(&doc, "topcap")).unwrap();
    let botcap = scene.rect(find_id(&doc, "botcap")).unwrap();
    let tdtop = scene.rect(find_id(&doc, "tdtop")).unwrap();
    let tdbot = scene.rect(find_id(&doc, "tdbot")).unwrap();
    let after = scene.rect(find_id(&doc, "after")).unwrap();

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
<body><div id="before"></div><div id="cell"></div><div id="after"></div></body>"##;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 120.0, 100.0, &mut text);
    let cell = scene.rect(find_id(&doc, "cell")).unwrap();
    let after = scene.rect(find_id(&doc, "after")).unwrap();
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
</body>"##;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 200.0, 100.0, &mut text);
    let left = scene.rect(find_id(&doc, "left")).unwrap();
    let right = scene.rect(find_id(&doc, "right")).unwrap();
    let after = scene.rect(find_id(&doc, "after")).unwrap();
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
</body>"##;
    let doc = sextant_html::parse_html(html);
    let mut text = TextEngine::new();
    let scene = compute_scene(&doc, 200.0, 100.0, &mut text);
    let row = scene.rect(find_id(&doc, "row")).unwrap();
    let left = scene.rect(find_id(&doc, "left")).unwrap();
    let right = scene.rect(find_id(&doc, "right")).unwrap();
    let after = scene.rect(find_id(&doc, "after")).unwrap();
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
