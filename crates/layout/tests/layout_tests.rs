//! M2-02 acceptance tests for `sextant-layout` (`sextant-html` -> `taffy` -> `DisplayList`).

use sextant_html::parse_html;
use sextant_layout::{DisplayCommand, compute_layout};

#[test]
fn computes_block_stacking_and_explicit_dimensions() {
    let html = r#"
    <html>
      <body>
        <div id="a" style="width: 200px; height: 50px; background-color: #112233"></div>
        <div id="b" style="width: 120px; height: 40px; padding: 10px"></div>
      </body>
    </html>"#;
    let doc = parse_html(html);
    let result = compute_layout(&doc, 800.0, 600.0);

    let a_id = doc.find_by_tag("div").expect("first div");
    let b_id = doc.find_all_by_tag("div")[1];
    let a = result.rect(a_id).expect("rect a");
    let b = result.rect(b_id).expect("rect b");

    assert!((a.width - 200.0).abs() < 0.01);
    assert!((a.height - 50.0).abs() < 0.01);
    assert!(
        (b.y - (a.y + a.height)).abs() < 0.01,
        "b must stack below a"
    );

    let has_fill = result
        .display_list
        .iter()
        .any(|cmd| matches!(cmd, DisplayCommand::FillRect { color, .. } if *color == [0x11, 0x22, 0x33, 0xFF]));
    assert!(
        has_fill,
        "display list must emit FillRect for background-color"
    );
}

#[test]
fn computes_flex_row_layout_with_gap() {
    let html = r#"
    <html>
      <body>
        <section style="display: flex; flex-direction: row; gap: 16px; width: 400px">
          <div style="width: 100px; height: 30px"></div>
          <div style="width: 80px; height: 30px"></div>
        </section>
      </body>
    </html>"#;
    let doc = parse_html(html);
    let result = compute_layout(&doc, 800.0, 600.0);
    let divs = doc.find_all_by_tag("div");
    let d1 = result.rect(divs[0]).expect("d1");
    let d2 = result.rect(divs[1]).expect("d2");
    assert!((d2.x - (d1.x + 100.0 + 16.0)).abs() < 0.01);
    assert!((d2.y - d1.y).abs() < 0.01);
}

#[test]
fn hides_display_none_and_non_visual_elements() {
    let html = r#"
    <html>
      <head><title>Hidden</title><style>body{}</style></head>
      <body>
        <div style="display: none; width: 500px; height: 500px">Invisible</div>
        <p style="width: 100px; height: 20px">Visible</p>
      </body>
    </html>"#;
    let doc = parse_html(html);
    let result = compute_layout(&doc, 800.0, 600.0);
    let div = doc.find_by_tag("div").expect("div");
    assert!(
        result.rect(div).is_none(),
        "display: none must not produce a layout box"
    );
    let has_visible_text = result
        .display_list
        .iter()
        .any(|cmd| matches!(cmd, DisplayCommand::DrawText { text, .. } if text == "Visible"));
    assert!(has_visible_text);
}
