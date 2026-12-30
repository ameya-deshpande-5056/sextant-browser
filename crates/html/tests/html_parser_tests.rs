//! M2-01 acceptance tests for `sextant-html` (`html5ever` -> `sextant-dom-arena`).

use sextant_html::{NodeData, parse_html};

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
