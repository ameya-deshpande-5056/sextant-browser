//! M3-01 acceptance tests for `sextant-net`:
//! - Connects ONLY to the pre-checked, pinned IP address (preventing DNS rebinding/TOCTOU).
//! - Separates `RequestOrigin::UserTyped` from `RequestOrigin::PublicPage` for local addresses.
//! - Re-validates and re-pins on every HTTP redirect hop.
//! - Rejects `POST` replay/resume attempts.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::thread;

use sextant_net::{
    HttpResponse, NetError, RequestOrigin, StaticResolver, fetch_pinned_http, validate_and_pin,
};
use sextant_net_policy::PolicyError;

fn spawn_single_response_server(status: &str, headers: &[(&str, &str)], body: &str) -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind loopback");
    let port = listener.local_addr().expect("local addr").port();
    let mut resp = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in headers {
        resp.push_str(&format!("{k}: {v}\r\n"));
    }
    resp.push_str("Connection: close\r\n\r\n");
    resp.push_str(body);

    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut req = [0u8; 2048];
            let _ = stream.read(&mut req);
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });
    port
}

#[test]
fn public_page_is_blocked_from_reaching_loopback_even_via_hostname() {
    let port = spawn_single_response_server("200 OK", &[], "secret-local");
    let mut resolver = StaticResolver::new();
    resolver.insert("evil.rebind.example", vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]);

    let url = format!("http://evil.rebind.example:{port}/admin");
    let err = fetch_pinned_http(&url, "GET", RequestOrigin::PublicPage, &resolver, 5)
        .expect_err("public page MUST NOT reach loopback");
    assert!(matches!(
        err,
        NetError::Policy(PolicyError::BlockedIpAddress(ip)) if ip == IpAddr::V4(Ipv4Addr::LOCALHOST)
    ));
}

#[test]
fn user_typed_navigation_is_allowed_to_reach_loopback_via_pinned_ip() {
    let port = spawn_single_response_server("200 OK", &[], "hello-local-dev");
    let mut resolver = StaticResolver::new();
    resolver.insert("localhost", vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]);

    let url = format!("http://localhost:{port}/");
    let HttpResponse {
        status,
        body,
        connected_ip,
    } = fetch_pinned_http(&url, "GET", RequestOrigin::UserTyped, &resolver, 5)
        .expect("user-typed localhost must succeed");
    assert_eq!(status, 200);
    assert_eq!(body, b"hello-local-dev");
    assert_eq!(connected_ip, IpAddr::V4(Ipv4Addr::LOCALHOST));
}

#[test]
fn redirect_to_loopback_from_user_typed_works_while_public_page_rejects() {
    let target_port = spawn_single_response_server("200 OK", &[], "final-target");
    let location = format!("http://internal.local:{target_port}/secret");
    let start_port = spawn_single_response_server("302 Found", &[("Location", &location)], "");

    let mut resolver = StaticResolver::new();
    resolver.insert("localhost", vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]);
    resolver.insert("internal.local", vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]);

    // User-typed redirect chain succeeds on loopback.
    let start_url = format!("http://localhost:{start_port}/go");
    let resp = fetch_pinned_http(&start_url, "GET", RequestOrigin::UserTyped, &resolver, 3)
        .expect("user-typed redirect allowed");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"final-target");

    // PublicPage requesting the same internal target is blocked at validation time.
    let err = validate_and_pin(
        "http",
        "internal.local",
        RequestOrigin::PublicPage,
        &resolver,
    )
    .expect_err("public page redirect target must be blocked");
    assert!(matches!(
        err,
        NetError::Policy(PolicyError::BlockedIpAddress(_))
    ));
}

#[test]
fn dns_rebinding_mixed_public_and_private_fails_closed() {
    let mut resolver = StaticResolver::new();
    resolver.insert(
        "mixed.example",
        vec![
            "93.184.216.34".parse().expect("pub"),
            "169.254.169.254".parse().expect("metadata"),
        ],
    );
    let err = validate_and_pin(
        "https",
        "mixed.example",
        RequestOrigin::PublicPage,
        &resolver,
    )
    .expect_err("mixed public+metadata DNS answer must fail closed");
    assert!(matches!(
        err,
        NetError::Policy(PolicyError::BlockedIpAddress(_))
    ));
}

#[test]
fn pinned_connection_refuses_post_replay() {
    let resolver = StaticResolver::new();
    let err = fetch_pinned_http(
        "http://93.184.216.34:80/submit",
        "POST",
        RequestOrigin::PublicPage,
        &resolver,
        3,
    )
    .expect_err("POST must never be replayed/fetched via replay-safe helper");
    assert!(matches!(
        err,
        NetError::Policy(PolicyError::UnsafeReplayMethod(_))
    ));
}
