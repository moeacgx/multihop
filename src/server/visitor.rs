//! Who is visiting, without keeping who they are: the client address and the User-Agent go into
//! a SHA-256 together with the day's random salt, and only the first 16 hex characters of the
//! result are stored. The same person has the same id all day and a different one tomorrow.

use std::net::{IpAddr, SocketAddr};

use axum::http::HeaderMap;
use sha2::{Digest, Sha256};

/// The entry domains sit behind Cloudflare, which puts the visitor's address in
/// `CF-Connecting-IP`. Without that header the address of the TCP peer is used.
/// `X-Forwarded-For` is never read: anyone can send it.
pub fn client_ip(headers: &HeaderMap, peer: Option<SocketAddr>) -> Option<IpAddr> {
    let from_cloudflare = headers
        .get("cf-connecting-ip")
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.trim().parse::<IpAddr>().ok());
    from_cloudflare.or_else(|| peer.map(|addr| addr.ip()))
}

/// 16 hex characters
pub fn visitor_id(salt: &str, ip: Option<IpAddr>, user_agent: &str) -> String {
    let ip = ip
        .map(|ip| ip.to_canonical().to_string())
        .unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update([0u8]);
    hasher.update(ip.as_bytes());
    hasher.update([0u8]);
    hasher.update(user_agent.as_bytes());
    let digest = hasher.finalize();
    digest[..8].iter().map(|b| format!("{:02x}", b)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(*name, value.parse().unwrap());
        }
        map
    }

    fn peer(addr: &str) -> Option<SocketAddr> {
        Some(addr.parse().unwrap())
    }

    #[test]
    fn cloudflare_header_wins_over_the_peer_address() {
        let h = headers(&[("cf-connecting-ip", "198.51.100.7")]);
        assert_eq!(
            client_ip(&h, peer("10.0.0.1:5555")),
            Some("198.51.100.7".parse().unwrap())
        );
        let v6 = headers(&[("cf-connecting-ip", "2001:db8::1")]);
        assert_eq!(
            client_ip(&v6, peer("10.0.0.1:5555")),
            Some("2001:db8::1".parse().unwrap())
        );
    }

    #[test]
    fn without_the_header_the_peer_address_is_used_without_its_port() {
        let h = HeaderMap::new();
        assert_eq!(
            client_ip(&h, peer("203.0.113.9:40000")),
            Some("203.0.113.9".parse().unwrap())
        );
        assert_eq!(client_ip(&h, None), None);
    }

    #[test]
    fn x_forwarded_for_is_never_trusted() {
        let h = headers(&[("x-forwarded-for", "198.51.100.7")]);
        assert_eq!(
            client_ip(&h, peer("203.0.113.9:40000")),
            Some("203.0.113.9".parse().unwrap())
        );
        assert_eq!(client_ip(&h, None), None);
    }

    #[test]
    fn a_garbled_cloudflare_header_falls_back_to_the_peer() {
        let h = headers(&[("cf-connecting-ip", "not an address")]);
        assert_eq!(
            client_ip(&h, peer("203.0.113.9:40000")),
            Some("203.0.113.9".parse().unwrap())
        );
    }

    #[test]
    fn the_id_is_16_hex_characters_and_repeats_for_the_same_inputs() {
        let ip = Some("203.0.113.9".parse().unwrap());
        let id = visitor_id("salt", ip, "Mozilla/5.0");
        assert_eq!(id.len(), 16);
        assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(id, visitor_id("salt", ip, "Mozilla/5.0"));
    }

    #[test]
    fn another_address_agent_or_day_gives_another_id() {
        let ip = Some("203.0.113.9".parse().unwrap());
        let base = visitor_id("salt", ip, "Mozilla/5.0");
        assert_ne!(
            base,
            visitor_id("salt", Some("203.0.113.10".parse().unwrap()), "Mozilla/5.0")
        );
        assert_ne!(base, visitor_id("salt", ip, "Mozilla/5.0 Firefox"));
        assert_ne!(base, visitor_id("other-salt", ip, "Mozilla/5.0"));
    }

    #[test]
    fn the_id_does_not_contain_the_address() {
        let ip = Some("203.0.113.9".parse().unwrap());
        let id = visitor_id("salt", ip, "Mozilla/5.0");
        assert!(!id.contains("203"));
    }

    #[test]
    fn an_ipv4_address_in_ipv6_form_is_the_same_visitor() {
        let plain = Some("203.0.113.9".parse().unwrap());
        let mapped = Some("::ffff:203.0.113.9".parse().unwrap());
        assert_eq!(
            visitor_id("salt", plain, "ua"),
            visitor_id("salt", mapped, "ua")
        );
    }
}
