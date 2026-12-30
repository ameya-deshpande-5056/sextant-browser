//! Selected Web Platform Tests (WPT-style CSS/HTML/Layout subset) for M2.
//!
//! Tracks deterministic pass/fail across selectors, specificity, cascade order, `!important`,
//! inheritance, box model, flexbox, colors, and HTML5 parsing with Stylo + Taffy + Parley.

use sextant_render::{DisplayMode, TextEngine, compute_scene, style_document};

fn find_id(doc: &sextant_html::ParsedDocument, target: &str) -> sextant_dom_arena::NodeId {
    doc.all_nodes()
        .find_map(|(id, _)| (doc.attr(id, "id") == Some(target)).then_some(id))
        .unwrap_or_else(|| panic!("element #{target} not found"))
}

#[test]
fn wpt_selected_suite() {
    let cases: &[(&str, fn())] = &[
        ("css-selectors/tag-class-id-matching", || {
            let doc = sextant_html::parse_html(
                r#"<style>div { color: #111111; } .a { color: #222222; } #b { color: #333333; }</style>
                <div id="only-tag"></div>
                <div id="with-class" class="a"></div>
                <div id="b" class="a"></div>"#,
            );
            let styled = style_document(&doc);
            assert_eq!(
                styled
                    .style(find_id(&doc, "only-tag"))
                    .expect("expected test value")
                    .color,
                [0x11, 0x11, 0x11, 0xff]
            );
            assert_eq!(
                styled
                    .style(find_id(&doc, "with-class"))
                    .expect("expected test value")
                    .color,
                [0x22, 0x22, 0x22, 0xff]
            );
            assert_eq!(
                styled
                    .style(find_id(&doc, "b"))
                    .expect("expected test value")
                    .color,
                [0x33, 0x33, 0x33, 0xff]
            );
        }),
        ("css-selectors/descendant-and-child-combinators", || {
            let doc = sextant_html::parse_html(
                r#"<style>
                  .outer span { color: #0000ff; }
                  .outer > span { color: #ff0000; }
                </style>
                <div class="outer">
                  <span id="direct">direct</span>
                  <div><span id="nested">nested</span></div>
                </div>"#,
            );
            let styled = style_document(&doc);
            assert_eq!(
                styled
                    .style(find_id(&doc, "direct"))
                    .expect("expected test value")
                    .color,
                [0xff, 0x00, 0x00, 0xff]
            );
            assert_eq!(
                styled
                    .style(find_id(&doc, "nested"))
                    .expect("expected test value")
                    .color,
                [0x00, 0x00, 0xff, 0xff]
            );
        }),
        ("css-selectors/comma-list", || {
            let doc = sextant_html::parse_html(
                r#"<style>.x, .y { background-color: #123456; }</style>
                <div id="a" class="x"></div>
                <div id="b" class="y"></div>"#,
            );
            let styled = style_document(&doc);
            assert_eq!(
                styled
                    .style(find_id(&doc, "a"))
                    .expect("expected test value")
                    .background,
                Some([0x12, 0x34, 0x56, 0xff])
            );
            assert_eq!(
                styled
                    .style(find_id(&doc, "b"))
                    .expect("expected test value")
                    .background,
                Some([0x12, 0x34, 0x56, 0xff])
            );
        }),
        ("css-cascade/specificity-and-source-order", || {
            let doc = sextant_html::parse_html(
                r#"<style>
                  #t { color: #aa0000; }
                  .c1.c2 { color: #00aa00; }
                  .c1 { color: #0000aa; }
                  .c1 { color: #00aaaa; }
                </style>
                <div id="t" class="c1 c2"></div>
                <div id="u" class="c1"></div>"#,
            );
            let styled = style_document(&doc);
            assert_eq!(
                styled
                    .style(find_id(&doc, "t"))
                    .expect("expected test value")
                    .color,
                [0xaa, 0x00, 0x00, 0xff]
            );
            assert_eq!(
                styled
                    .style(find_id(&doc, "u"))
                    .expect("expected test value")
                    .color,
                [0x00, 0xaa, 0xaa, 0xff]
            );
        }),
        ("css-cascade/inline-style-and-important", || {
            let doc = sextant_html::parse_html(
                r#"<style>
                  #x { color: #ff0000 !important; background-color: #00ff00; }
                </style>
                <div id="x" style="color: #0000ff; background-color: #112233;"></div>"#,
            );
            let styled = style_document(&doc);
            let s = styled
                .style(find_id(&doc, "x"))
                .expect("expected test value");
            assert_eq!(s.color, [0xff, 0x00, 0x00, 0xff]); // !important wins over inline
            assert_eq!(s.background, Some([0x11, 0x22, 0x33, 0xff])); // inline wins over author
        }),
        ("css-color/formats-and-inheritance", || {
            let doc = sextant_html::parse_html(
                r#"<style>
                  .parent { color: #0a0; font-size: 20px; }
                  .rgb { background-color: rgb(10, 20, 30); }
                  .rgba { background-color: rgba(10, 20, 30, 0.5); }
                </style>
                <div class="parent"><p id="child">inherited</p></div>
                <div id="r" class="rgb"></div>
                <div id="ra" class="rgba"></div>"#,
            );
            let styled = style_document(&doc);
            let child = styled
                .style(find_id(&doc, "child"))
                .expect("expected test value");
            assert_eq!(child.color, [0x00, 0xaa, 0x00, 0xff]);
            assert_eq!(child.font_size, 20.0);
            assert_eq!(
                styled
                    .style(find_id(&doc, "r"))
                    .expect("expected test value")
                    .background,
                Some([10, 20, 30, 255])
            );
            assert_eq!(
                styled
                    .style(find_id(&doc, "ra"))
                    .expect("expected test value")
                    .background,
                Some([10, 20, 30, 128])
            );
        }),
        ("css-display/none-and-metadata-elements", || {
            let doc = sextant_html::parse_html(
                r#"<html><head><title>Hidden</title><style>.h { display: none; }</style></head>
                <body><div id="h" class="h"><p id="inside">x</p></div><div id="v">ok</div></body></html>"#,
            );
            let styled = style_document(&doc);
            assert_eq!(
                styled
                    .style(find_id(&doc, "h"))
                    .expect("expected test value")
                    .display,
                DisplayMode::None
            );
            let mut text = TextEngine::new();
            let scene = compute_scene(&doc, 300.0, 200.0, &mut text);
            assert!(scene.rect(find_id(&doc, "h")).is_none());
            assert!(scene.rect(find_id(&doc, "v")).is_some());
        }),
        ("css-box/margin-padding-border-shorthand", || {
            let doc = sextant_html::parse_html(
                r#"<style>
                  body { margin: 0px; }
                  #b { margin: 10px 20px; padding: 5px; width: 100px; height: 50px; border: 2px solid #000; }
                </style>
                <div id="b"></div>"#,
            );
            let styled = style_document(&doc);
            let s = styled
                .style(find_id(&doc, "b"))
                .expect("expected test value");
            let mut text = TextEngine::new();
            let scene = compute_scene(&doc, 400.0, 300.0, &mut text);
            let r = scene.rect(find_id(&doc, "b")).expect("expected test value");
            assert_eq!(r.x, 20.0);
            assert_eq!(r.y, 10.0);
            assert_eq!(r.width, 100.0, "computed style was {s:?}");
            assert_eq!(r.height, 50.0, "computed style was {s:?}");
        }),
        ("css-flexbox/row-and-column-gap", || {
            let doc = sextant_html::parse_html(
                r#"<style>
                  body { margin: 0px; }
                  .row { display: flex; flex-direction: row; gap: 10px; }
                  .col { display: flex; flex-direction: column; gap: 8px; }
                  .item { width: 40px; height: 20px; }
                </style>
                <div class="row">
                  <div id="r1" class="item"></div>
                  <div id="r2" class="item"></div>
                </div>
                <div class="col">
                  <div id="c1" class="item"></div>
                  <div id="c2" class="item"></div>
                </div>"#,
            );
            let mut text = TextEngine::new();
            let scene = compute_scene(&doc, 300.0, 200.0, &mut text);
            let r1 = scene
                .rect(find_id(&doc, "r1"))
                .expect("expected test value");
            let r2 = scene
                .rect(find_id(&doc, "r2"))
                .expect("expected test value");
            assert_eq!(r2.x - (r1.x + r1.width), 10.0);
            let c1 = scene
                .rect(find_id(&doc, "c1"))
                .expect("expected test value");
            let c2 = scene
                .rect(find_id(&doc, "c2"))
                .expect("expected test value");
            assert_eq!(c2.y - (c1.y + c1.height), 8.0);
        }),
        ("html-parsing/stylo-author-rule-count", || {
            let doc = sextant_html::parse_html(
                r#"<style>.one { color: red; } .two { color: blue; }</style><p class="one">hi</p>"#,
            );
            let styled = style_document(&doc);
            assert!(
                styled.stylo_rule_count >= 10,
                "expected UA + author rules parsed by Stylo, got {}",
                styled.stylo_rule_count
            );
        }),
        ("html-parsing/template-stays-hidden", || {
            let doc = sextant_html::parse_html(
                r#"<body><template><div id="tpl">secret</div></template><div id="live">ok</div></body>"#,
            );
            let mut text = TextEngine::new();
            let scene = compute_scene(&doc, 300.0, 200.0, &mut text);
            assert!(scene.rect(find_id(&doc, "live")).is_some());
            assert!(scene.rect(find_id(&doc, "tpl")).is_none());
        }),
        (
            "security/non-ascii-hex-and-nan-alpha-and-border-reset",
            || {
                let doc = sextant_html::parse_html(
                    r#"<style>.b { border: 3px solid #112233; }</style>
                <div id="bad" class="b" style="color: #aé; background-color: rgba(1,2,3,NaN); border: none;"></div>
                <div id="imp" style="color: #00aa00 ! IMPORTANT;"></div>"#,
                );
                let styled = style_document(&doc);
                let bad = styled
                    .style(find_id(&doc, "bad"))
                    .expect("expected test value");
                assert_eq!(bad.background, None);
                assert_eq!(bad.border_width, [0.0; 4]);
                let imp = styled
                    .style(find_id(&doc, "imp"))
                    .expect("expected test value");
                assert_eq!(imp.color, [0x00, 0xaa, 0x00, 0xff]);
            },
        ),
    ];

    for (name, f) in cases {
        f();
        println!("wpt PASS: {name}");
    }
    println!("wpt_selected: {}/{} passed", cases.len(), cases.len());
}
