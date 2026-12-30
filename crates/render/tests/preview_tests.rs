//! Tests for the **EXPERIMENTAL** `https://` preview fetcher (`M2-05`).

use sextant_render::{
    PreviewError, PreviewLimits, extract_stylesheet_urls, fetch_https_preview, inline_stylesheets,
    parse_http_response, validate_https_url,
};
use url::Url;

#[test]
fn rejects_non_https_schemes() {
    for bad in [
        "http://example.com",
        "file:///etc/passwd",
        "data:text/html,hi",
        "ftp://example.com/a",
    ] {
        let err = validate_https_url(bad).expect_err("non-https must be rejected");
        assert!(matches!(err, PreviewError::UnsupportedScheme(_)), "{err:?}");
    }
}

#[test]
fn rejects_private_and_loopback_ips() {
    let limits = PreviewLimits::default();
    for bad in [
        "https://127.0.0.1/",
        "https://10.0.0.1/",
        "https://192.168.1.1/",
        "https://[::1]/",
    ] {
        let err = fetch_https_preview(bad, &limits).expect_err("private IP must be blocked");
        assert!(
            matches!(err, PreviewError::Policy(_)),
            "expected Policy error for {bad}, got {err:?}"
        );
    }
}

#[test]
fn enforces_size_limit_and_chunked_decoding() {
    let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nSet-Cookie: a=b\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
    let (status, loc, body) = parse_http_response(raw, 64).expect("decode chunked");
    assert_eq!(status, 200);
    assert!(loc.is_none());
    assert_eq!(body, b"hello world");

    let err = parse_http_response(raw, 4).expect_err("must enforce byte limit");
    assert!(matches!(err, PreviewError::ResponseTooLarge { limit: 4 }));
}

#[test]
fn extracts_only_https_stylesheets_and_respects_cap() {
    let base = Url::parse("https://example.com/dir/page.html").expect("valid base");
    let html = r#"
    <head>
      <link rel="stylesheet" href="/a.css">
      <link rel="stylesheet" href="https://cdn.example.com/b.css">
      <link rel="stylesheet" href="http://insecure.example.com/c.css">
      <link rel="icon" href="/favicon.ico">
      <link rel="stylesheet" href="d.css">
    </head>"#;
    let urls = extract_stylesheet_urls(&base, html, 2);
    assert_eq!(urls.len(), 2);
    assert_eq!(urls[0].as_str(), "https://example.com/a.css");
    assert_eq!(urls[1].as_str(), "https://cdn.example.com/b.css");
}

#[test]
fn inlines_css_safely_and_prevents_style_tag_breakout() {
    let html = "<html><head></head><body><p>hi</p></body></html>";
    let css = vec!["p { color: red; } </style><script>alert(1)</script>".to_owned()];
    let out = inline_stylesheets(html, &css);
    assert!(out.contains("<style>\np { color: red; } <\\/style><script>"));
    assert!(out.contains("</head>"));
}
