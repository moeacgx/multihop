use ipnet::{Ipv4Net, Ipv6Net};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

/// Cloudflare IPv4 ranges
/// Source: https://www.cloudflare.com/ips-v4
/// Last verified: 2023-09-28 per official page
#[allow(dead_code)] // Used in tests
const CLOUDFLARE_IPV4_RANGES: &[&str] = &[
    "103.21.244.0/22",
    "103.22.200.0/22",
    "103.31.4.0/22",
    "104.16.0.0/13",
    "104.24.0.0/14",
    "108.162.192.0/18",
    "131.0.72.0/22",
    "141.101.64.0/18",
    "162.158.0.0/15",
    "172.64.0.0/13",
    "173.245.48.0/20",
    "188.114.96.0/20",
    "190.93.240.0/20",
    "197.234.240.0/22",
    "198.41.128.0/17",
];

/// Cloudflare IPv6 ranges
/// Source: https://www.cloudflare.com/ips-v6
#[allow(dead_code)] // Used in tests
const CLOUDFLARE_IPV6_RANGES: &[&str] = &[
    "2400:cb00::/32",
    "2405:8100::/32",
    "2405:b500::/32",
    "2606:4700::/32",
    "2803:f800::/32",
    "2a06:98c0::/29",
    "2c0f:f248::/32",
];

/// Check if an IP address belongs to Cloudflare's ranges
/// Supports both IPv4 and IPv6 addresses
#[allow(dead_code)] // Public API, used in tests
pub fn is_cloudflare_ip(ip: &str) -> bool {
    // Try to parse as IPv4
    if let Ok(ipv4) = Ipv4Addr::from_str(ip) {
        return is_cloudflare_ipv4(&ipv4);
    }

    // Try to parse as IPv6
    if let Ok(ipv6) = Ipv6Addr::from_str(ip) {
        return is_cloudflare_ipv6(&ipv6);
    }

    // Invalid IP format
    false
}

#[allow(dead_code)] // Used in tests
fn is_cloudflare_ipv4(ip: &Ipv4Addr) -> bool {
    for range_str in CLOUDFLARE_IPV4_RANGES {
        if let Ok(range) = Ipv4Net::from_str(range_str) {
            if range.contains(ip) {
                return true;
            }
        }
    }
    false
}

#[allow(dead_code)] // Used in tests
fn is_cloudflare_ipv6(ip: &Ipv6Addr) -> bool {
    for range_str in CLOUDFLARE_IPV6_RANGES {
        if let Ok(range) = Ipv6Net::from_str(range_str) {
            if range.contains(ip) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cloudflare_ip_104_16() {
        assert!(is_cloudflare_ip("104.16.1.1"));
        assert!(is_cloudflare_ip("104.16.255.255"));
        assert!(is_cloudflare_ip("104.23.255.255")); // 104.16.0.0/13 covers up to 104.23.x.x
    }

    #[test]
    fn test_cloudflare_ip_172_64() {
        assert!(is_cloudflare_ip("172.64.0.1"));
        assert!(is_cloudflare_ip("172.71.255.255")); // 172.64.0.0/13 covers up to 172.71.x.x
    }

    #[test]
    fn test_non_cloudflare_ip() {
        assert!(!is_cloudflare_ip("1.2.3.4"));
        assert!(!is_cloudflare_ip("8.8.8.8"));
        assert!(!is_cloudflare_ip("192.168.1.1"));
        assert!(!is_cloudflare_ip("10.0.0.1"));
    }

    #[test]
    fn test_cloudflare_ip_103_21() {
        assert!(is_cloudflare_ip("103.21.244.1"));
        assert!(is_cloudflare_ip("103.21.247.255")); // 103.21.244.0/22
    }

    #[test]
    fn test_edge_cases() {
        assert!(!is_cloudflare_ip("104.15.255.255")); // Just before 104.16.0.0/13
        assert!(is_cloudflare_ip("104.24.0.0")); // Start of 104.24.0.0/14
    }

    #[test]
    fn test_cloudflare_ip_104_24() {
        assert!(is_cloudflare_ip("104.24.0.0"));
        assert!(is_cloudflare_ip("104.27.255.255")); // 104.24.0.0/14 covers up to 104.27.x.x
    }

    #[test]
    fn test_invalid_ip() {
        assert!(!is_cloudflare_ip("not_an_ip"));
        assert!(!is_cloudflare_ip(""));
        assert!(!is_cloudflare_ip("256.256.256.256"));
    }

    #[test]
    fn test_ipv6_not_yet_supported() {
        // IPv6 addresses should now be supported
        assert!(is_cloudflare_ip("2400:cb00::1")); // Cloudflare IPv6
        assert!(is_cloudflare_ip("2606:4700::1")); // Cloudflare IPv6
        assert!(!is_cloudflare_ip("2001:db8::1")); // Non-Cloudflare IPv6
    }

    #[test]
    fn test_cloudflare_ipv6_ranges() {
        // Test various Cloudflare IPv6 ranges
        assert!(is_cloudflare_ip("2400:cb00::1234"));
        assert!(is_cloudflare_ip("2405:8100::abcd"));
        assert!(is_cloudflare_ip("2405:b500::5678"));
        assert!(is_cloudflare_ip("2606:4700::9999"));
        assert!(is_cloudflare_ip("2803:f800::ffff"));
        assert!(is_cloudflare_ip("2a06:98c0::1"));
        assert!(is_cloudflare_ip("2c0f:f248::2"));
    }

    #[test]
    fn test_non_cloudflare_ipv6() {
        // Google DNS
        assert!(!is_cloudflare_ip("2001:4860:4860::8888"));
        // Documentation range
        assert!(!is_cloudflare_ip("2001:db8::1"));
        // Private ULA
        assert!(!is_cloudflare_ip("fd00::1"));
    }
}
