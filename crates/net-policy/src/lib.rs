//! Network security policies shared by the browser networking layer and download manager.
//!
//! Enforces SSRF protections by blocking web-initiated requests (including after redirects)
//! from targeting private, loopback, link-local, or otherwise non-global IP addresses.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Reason a network target or replay attempt was rejected by policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyError {
    /// Scheme is not permitted for web-initiated downloads.
    DisallowedScheme(String),
    /// Resolved IP address is private, loopback, link-local, or non-global.
    BlockedIpAddress(IpAddr),
    /// HTTP method is not safe to replay (e.g., `POST` or non-idempotent requests).
    UnsafeReplayMethod(String),
}

/// Returns `true` if `scheme` is permitted for web-initiated downloads (`http` or `https`).
#[must_use]
pub fn is_allowed_download_scheme(scheme: &str) -> bool {
    scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
}

/// Returns `true` if `method` may be safely replayed/resumed by the download manager.
///
/// Only `GET` and `HEAD` are allowed; `POST` and other stateful methods must never be replayed.
#[must_use]
pub fn is_replay_safe_method(method: &str) -> bool {
    method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("HEAD")
}

/// Returns `true` if `ip` is a private, loopback, link-local, multicast, unspecified,
/// or otherwise non-globally-routable address that web content must not reach.
#[must_use]
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

fn is_blocked_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || ip.is_unspecified()
        // 0.0.0.0/8 ("this network")
        || octets[0] == 0
        // 100.64.0.0/10 (Carrier-Grade NAT, RFC 6598)
        || (octets[0] == 100 && (64..=127).contains(&octets[1]))
        // 198.18.0.0/15 (Benchmarking, RFC 2544)
        || (octets[0] == 198 && (octets[1] == 18 || octets[1] == 19))
}

fn is_blocked_ipv6(ip: Ipv6Addr) -> bool {
    // Check IPv4-mapped IPv6 addresses (e.g., ::ffff:127.0.0.1) against IPv4 rules.
    if let Some(mapped_v4) = ip.to_ipv4_mapped() {
        return is_blocked_ipv4(mapped_v4);
    }

    let segments = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        // fc00::/7 (Unique Local Addresses, RFC 4193)
        || (segments[0] & 0xfe00) == 0xfc00
        // fe80::/10 (Link-Local Unicast, RFC 4291)
        || (segments[0] & 0xffc0) == 0xfe80
        // 2001:db8::/32 (Documentation, RFC 3849)
        || (segments[0] == 0x2001 && segments[1] == 0x0db8)
}

/// Validates a web-initiated download target against scheme and IP-blocking rules.
///
/// Must be called on every resolved IP address, including after each HTTP redirect hop.
pub fn check_download_target(scheme: &str, ip: IpAddr) -> Result<(), PolicyError> {
    if !is_allowed_download_scheme(scheme) {
        return Err(PolicyError::DisallowedScheme(scheme.to_owned()));
    }
    if is_blocked_ip(ip) {
        return Err(PolicyError::BlockedIpAddress(ip));
    }
    Ok(())
}

/// Validates that an HTTP method is safe for segmented replay or resume.
pub fn check_replay_safe(method: &str) -> Result<(), PolicyError> {
    if !is_replay_safe_method(method) {
        return Err(PolicyError::UnsafeReplayMethod(method.to_owned()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_private_and_local_ipv4() {
        for addr in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "192.0.2.1",
            "198.18.0.1",
        ] {
            let ip: IpAddr = addr.parse().expect("valid IP");
            assert!(is_blocked_ip(ip), "expected {addr} to be blocked");
        }
    }

    #[test]
    fn blocks_private_local_and_mapped_ipv6() {
        for addr in [
            "::1",
            "::",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "ff02::1",
            "2001:db8::1",
            "::ffff:127.0.0.1",
            "::ffff:10.20.30.40",
            "::ffff:169.254.169.254",
        ] {
            let ip: IpAddr = addr.parse().expect("valid IPv6");
            assert!(is_blocked_ip(ip), "expected {addr} to be blocked");
        }
    }

    #[test]
    fn allows_public_ips_and_https_http() {
        for addr in [
            "93.184.216.34",
            "1.1.1.1",
            "2606:2800:220:1:248:1893:25c8:1946",
        ] {
            let ip: IpAddr = addr.parse().expect("valid public IP");
            assert!(!is_blocked_ip(ip), "expected {addr} to be allowed");
            assert!(check_download_target("https", ip).is_ok());
            assert!(check_download_target("http", ip).is_ok());
        }
        assert!(check_download_target("file", "93.184.216.34".parse().expect("valid IP")).is_err());
        assert!(check_download_target("ftp", "93.184.216.34".parse().expect("valid IP")).is_err());
    }

    #[test]
    fn never_replays_post_or_mutating_methods() {
        assert!(check_replay_safe("GET").is_ok());
        assert!(check_replay_safe("head").is_ok());
        assert!(check_replay_safe("POST").is_err());
        assert!(check_replay_safe("PUT").is_err());
        assert!(check_replay_safe("DELETE").is_err());
        assert!(check_replay_safe("PATCH").is_err());
    }
}
