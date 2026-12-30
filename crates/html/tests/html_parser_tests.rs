//! M2-01 acceptance tests for `sextant-html` (`html5ever` -> `sextant-dom-arena`).

use sextant_html::{NodeData, StreamingHtmlParser, parse_html, parse_html_chunks};

#[test]
fn parses_nested_document_attributes_and_text() {
    let html = r#"<!doctype html>
    <html>
      <head><title>Sextant</title></head>
      <body>
        <main id="app" class="container">
          <h1>Hello</h1>
          <p data-role="intro">World</p>
        </main>
      </body>
    </html>"#;

    let doc = parse_html(html);
    let main_id = doc.find_by_tag("main").expect("main element found");
    assert_eq!(doc.attr(main_id, "id"), Some("app"));
    assert_eq!(doc.attr(main_id, "class"), Some("container"));

    let h1_id = doc.find_by_tag("h1").expect("h1 element found");
    assert_eq!(doc.text_content(h1_id), "Hello");

    let p_id = doc.find_by_tag("p").expect("p element found");
    assert_eq!(doc.attr(p_id, "data-role"), Some("intro"));
    assert_eq!(doc.text_content(p_id), "World");

    // Underlying arena holds the full tree cleanly.
    assert!(doc.arena().live_nodes() >= 8);
}

#[test]
fn auto_closes_malformed_and_unclosed_html5_markup() {
    let html = "<div><p>First<p>Second<span>Third";
    let doc = parse_html(html);

    let div_id = doc.find_by_tag("div").expect("div exists");
    let p_nodes = doc.find_all_by_tag("p");
    assert_eq!(p_nodes.len(), 2, "html5ever must auto-close first <p>");
    assert_eq!(doc.text_content(p_nodes[0]), "First");
    assert_eq!(doc.text_content(p_nodes[1]), "SecondThird");
    assert_eq!(
        doc.arena().get(p_nodes[0]).and_then(|n| n.parent),
        Some(div_id)
    );
    assert_eq!(
        doc.arena().get(p_nodes[1]).and_then(|n| n.parent),
        Some(div_id)
    );
}

#[test]
fn preserves_comments_and_handles_scripts_and_styles() {
    let html = "<html><body><!-- hi --><style>body{margin:0}</style><script>1+1</script><p>ok</p></body></html>";
    let doc = parse_html(html);
    assert!(doc.find_by_tag("style").is_some());
    assert!(doc.find_by_tag("script").is_some());
    assert_eq!(doc.text_content(doc.find_by_tag("p").expect("p")), "ok");

    let has_comment = doc
        .all_nodes()
        .any(|(_, data)| matches!(data, NodeData::Comment(c) if c.trim() == "hi"));
    assert!(has_comment, "comment node must be preserved");
}

#[test]
fn foster_parenting_inserts_before_table() {
    let html = "<html><body><table>hello<span>!</span><tr><td>cell</td></tr></table></body></html>";
    let doc = parse_html(html);
    let body = doc.find_by_tag("body").expect("body");
    let table = doc.find_by_tag("table").expect("table");
    let children = &doc.arena().get(body).expect("body node").children;
    let table_pos = children
        .iter()
        .position(|&id| id == table)
        .expect("table in body");
    assert!(
        table_pos > 0,
        "foster-parented nodes must be inserted BEFORE <table>, got table_pos={table_pos}"
    );
    let td = doc.find_by_tag("td").expect("td");
    assert_eq!(doc.text_content(td), "cell");
}

#[test]
fn template_contents_are_isolated_from_active_dom() {
    let html = "<html><body><template id=\"t\"><p class=\"tpl\">Hidden</p></template><p>Visible</p></body></html>";
    let doc = parse_html(html);
    let active_ps = doc.find_all_by_tag("p");
    assert_eq!(
        active_ps.len(),
        1,
        "template <p> must not appear in live DOM"
    );
    assert_eq!(doc.text_content(active_ps[0]), "Visible");

    let tpl = doc.find_by_tag("template").expect("template");
    let frag = doc
        .template_contents(tpl)
        .expect("template DocumentFragment exists");
    assert_eq!(doc.text_content(frag), "Hidden");
}

#[test]
fn add_attrs_if_missing_preserves_original_attributes() {
    let html = r#"<html><body id="first"><body id="second" class="added">ok</body></html>"#;
    let doc = parse_html(html);
    let body = doc.find_by_tag("body").expect("body");
    assert_eq!(doc.attr(body, "id"), Some("first"));
    assert_eq!(doc.attr(body, "class"), Some("added"));
}

#[test]
fn malformed_hostile_html_inputs_never_panic() {
    let inputs = [
        "",
        "<<<<<>>>>><<<<",
        "</div></span></table></frameset>",
        "<a href=\"unterminated><b c='d>e",
        "<svg><script><math><mtext><table><div>",
        &"<div>".repeat(200),
    ];
    for input in inputs {
        let doc = parse_html(input);
        assert!(doc.arena().live_nodes() >= 1);
    }
}

#[test]
fn streaming_html_parser_matches_one_shot() {
    let chunks = [
        "<!doc",
        "type html><html><he",
        "ad><title>Stream</title></head><bo",
        "dy><div id=\"main\" class=\"a b\">He",
        "llo &amp; <strong>wor",
        "ld</strong><!-- note --></div><template><p>tpl</p></template></body></html>",
    ];
    let full: String = chunks.concat();
    let one_shot = parse_html(&full);
    let streamed = parse_html_chunks(&chunks);

    let div_a = one_shot.find_by_tag("div").expect("one_shot div");
    let div_b = streamed.find_by_tag("div").expect("streamed div");
    assert_eq!(one_shot.attr(div_a, "id"), streamed.attr(div_b, "id"));
    assert_eq!(one_shot.attr(div_a, "class"), streamed.attr(div_b, "class"));
    assert_eq!(one_shot.text_content(div_a), streamed.text_content(div_b));
    assert_eq!(streamed.text_content(div_b), "Hello & world");

    let mut manual = StreamingHtmlParser::new();
    for ch in ["<p>a", "b", "c</p>"] {
        manual.push_str(ch);
    }
    let doc = manual.finish();
    assert_eq!(doc.text_content(doc.find_by_tag("p").expect("p")), "abc");
}

#[test]
fn tracks_svg_mathml_and_attr_namespaces() {
    let html = r##"<!doctype html>
<html><body>
  <div id="d"></div>
  <svg viewBox="0 0 10 10"><a xlink:href="#x"></a></svg>
  <math><mi>x</mi></math>
</body></html>"##;
    let doc = parse_html(html);
    let div = doc.find_by_tag("div").expect("div");
    let svg = doc.find_by_tag("svg").expect("svg");
    let math = doc.find_by_tag("math").expect("math");
    let link = doc.find_by_tag("a").expect("svg a");

    assert_eq!(
        doc.element_namespace(div),
        Some("http://www.w3.org/1999/xhtml")
    );
    assert_eq!(
        doc.element_namespace(svg),
        Some("http://www.w3.org/2000/svg")
    );
    assert_eq!(
        doc.element_namespace(math),
        Some("http://www.w3.org/1998/Math/MathML")
    );
    assert_eq!(
        doc.attr_namespace(link, "href"),
        Some("http://www.w3.org/1999/xlink")
    );
}
