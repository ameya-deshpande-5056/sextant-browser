//! Tests for same-origin policy, mixed-content blocking, CORS, and cookie rules.

use sextant_security::{
    CookieRule, Origin, SameSite, check_cors_response, cookie_matches_request,
    is_mixed_content_blocked,
};

#[test]
fn same_origin_normalizes_default_ports() {
    let a = Origin::parse("https://Example.COM/page").expect("a");
    let b = Origin::parse("https://example.com:443/other").expect("b");
    let c = Origin::parse("http://example.com/page").expect("c");
    assert!(a.is_same_origin(&b));
    assert!(!a.is_same_origin(&c));
}

#[test]
fn blocks_mixed_content_on_https_pages() {
    let https = Origin::parse("https://app.example/").expect("https");
    let http = Origin::parse("http://app.example/").expect("http");
    assert!(is_mixed_content_blocked(&https, "http://cdn.example/a.js"));
    assert!(!is_mixed_content_blocked(
        &https,
        "https://cdn.example/a.js"
    ));
    assert!(!is_mixed_content_blocked(&http, "http://cdn.example/a.js"));
}

#[test]
fn cors_rejects_wildcard_with_credentials() {
    let req = Origin::parse("https://app.example/").expect("req");
    let target = Origin::parse("https://api.example/").expect("target");
    assert!(check_cors_response(&req, &req, None, true));
    assert!(check_cors_response(&req, &target, Some("*"), false));
    assert!(!check_cors_response(&req, &target, Some("*"), true));
    assert!(check_cors_response(
        &req,
        &target,
        Some("https://app.example"),
        true
    ));
    assert!(!check_cors_response(
        &req,
        &target,
        Some("https://evil.example"),
        false
    ));
}

#[test]
fn cookie_rules_prevent_domain_spoofing_and_enforce_secure_and_samesite() {
    let cookie = CookieRule {
        domain: "example.com".to_owned(),
        path: "/app".to_owned(),
        secure: true,
        same_site: SameSite::Lax,
    };
    let same = Origin::parse("https://example.com/").expect("same");
    let cross = Origin::parse("https://other.org/").expect("cross");

    assert!(cookie_matches_request(
        &cookie,
        "https://sub.example.com/app/home",
        &same,
        false
    ));
    assert!(!cookie_matches_request(
        &cookie,
        "https://evil-example.com/app/home",
        &same,
        false
    ));
    assert!(!cookie_matches_request(
        &cookie,
        "http://example.com/app/home",
        &same,
        true
    ));
    assert!(!cookie_matches_request(
        &cookie,
        "https://example.com/app/home",
        &cross,
        false
    ));
    assert!(cookie_matches_request(
        &cookie,
        "https://example.com/app/home",
        &cross,
        true
    ));
}
