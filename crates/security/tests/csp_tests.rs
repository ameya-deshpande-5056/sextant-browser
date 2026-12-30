//! Tests for `sextant_security::csp`.

use sextant_security::Origin;
use sextant_security::csp::CspPolicy;

#[test]
fn csp_enforces_default_src_and_script_src() {
    let page = Origin::parse("https://app.example/").expect("page");
    let csp = CspPolicy::parse(
        "default-src 'self'; script-src 'self' https://cdn.example; img-src https:; frame-src 'none'",
    );

    assert!(csp.allows_url("script-src", "https://app.example/app.js", &page));
    assert!(csp.allows_url("script-src", "https://cdn.example/lib.js", &page));
    assert!(!csp.allows_url("script-src", "https://evil.example/x.js", &page));
    assert!(!csp.allows_inline("script-src"));

    assert!(csp.allows_url("img-src", "https://images.other.org/a.png", &page));
    assert!(!csp.allows_url("img-src", "http://images.other.org/a.png", &page));
    assert!(!csp.allows_url("frame-src", "https://app.example/frame", &page));

    // Unlisted directive falls back to default-src 'self'.
    assert!(csp.allows_url("connect-src", "https://app.example/api", &page));
    assert!(!csp.allows_url("connect-src", "https://other.example/api", &page));
}

#[test]
fn csp_first_directive_wins_and_unsafe_inline_opt_in() {
    let csp = CspPolicy::parse("script-src 'unsafe-inline'; script-src 'none'");
    assert!(csp.allows_inline("script-src"));
}
