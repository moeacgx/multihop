//! What the visit log stores of the client address. `TIAOTIAOMAO_STORE_IP` (old name
//! `MULTIHOP_STORE_IP`) picks the mode:
//!
//! - `masked` (the default): IPv4 keeps its first three parts, IPv6 its first three groups;
//!   the rest becomes `*`. Enough to tell one network from another, not enough to single out a
//!   person.
//! - `full`: the address as Cloudflare or the socket gave it.
//! - `off`: nothing at all; the visit log says so.
//!
//! The mode is read once. A bad value is reported and `masked` is used, so a typo never turns
//! into full addresses in the log.

use std::net::IpAddr;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpStoreMode {
    Masked,
    Full,
    Off,
}

/// `TIAOTIAOMAO_STORE_IP` (old name `MULTIHOP_STORE_IP`), read once
pub fn mode() -> IpStoreMode {
    static MODE: OnceLock<IpStoreMode> = OnceLock::new();
    *MODE.get_or_init(|| parse_mode(crate::env_compat::var("TIAOTIAOMAO_STORE_IP").as_deref()))
}

/// Parse the setting without touching the environment
pub fn parse_mode(raw: Option<&str>) -> IpStoreMode {
    match raw.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") | Some("masked") => IpStoreMode::Masked,
        Some("full") => IpStoreMode::Full,
        Some("off") => IpStoreMode::Off,
        Some(other) => {
            tracing::warn!(
                "TIAOTIAOMAO_STORE_IP 的值 {:?} 无效，只能是 masked、full 或 off，已改用 masked",
                other
            );
            IpStoreMode::Masked
        }
    }
}

/// IPv4: `120.231.67.5` → `120.231.67.*`. IPv6: `2001:db8:85a3:8d3:…` → `2001:db8:85a3:*`.
/// An IPv4 address written in IPv6 form is masked as IPv4.
pub fn mask(ip: IpAddr) -> String {
    match ip.to_canonical() {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            format!("{}.{}.{}.*", octets[0], octets[1], octets[2])
        }
        IpAddr::V6(v6) => {
            let groups: Vec<String> = v6
                .segments()
                .iter()
                .take(3)
                .map(|g| format!("{:x}", g))
                .collect();
            format!("{}:*", groups.join(":"))
        }
    }
}

/// What goes into the visit log for an address under a mode
pub fn stored(ip: Option<IpAddr>, mode: IpStoreMode) -> Option<String> {
    match mode {
        IpStoreMode::Off => None,
        IpStoreMode::Full => ip.map(|ip| ip.to_canonical().to_string()),
        IpStoreMode::Masked => ip.map(mask),
    }
}

/// `masked` / `full` / `off` for the page note
pub fn mode_label(mode: IpStoreMode) -> &'static str {
    match mode {
        IpStoreMode::Masked => "脱敏",
        IpStoreMode::Full => "完整",
        IpStoreMode::Off => "不记录",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> Option<IpAddr> {
        Some(text.parse().unwrap())
    }

    #[test]
    fn ipv4_keeps_the_first_three_parts() {
        assert_eq!(mask(ip("120.231.67.99").unwrap()), "120.231.67.*");
        assert_eq!(mask(ip("10.0.0.1").unwrap()), "10.0.0.*");
    }

    #[test]
    fn ipv6_keeps_the_first_three_groups() {
        assert_eq!(
            mask(ip("2001:db8:85a3:8d3:1319:8a2e:370:7334").unwrap()),
            "2001:db8:85a3:*"
        );
        assert_eq!(mask(ip("2001:db8:85a3::7334").unwrap()), "2001:db8:85a3:*");
    }

    #[test]
    fn an_ipv4_address_in_ipv6_form_is_masked_as_ipv4() {
        assert_eq!(mask(ip("::ffff:120.231.67.99").unwrap()), "120.231.67.*");
    }

    #[test]
    fn the_three_modes_store_masked_full_or_nothing() {
        let address = ip("120.231.67.99");
        assert_eq!(
            stored(address, IpStoreMode::Masked).as_deref(),
            Some("120.231.67.*")
        );
        assert_eq!(
            stored(address, IpStoreMode::Full).as_deref(),
            Some("120.231.67.99")
        );
        assert_eq!(stored(address, IpStoreMode::Off), None);
        // without an address there is nothing to store under any mode
        assert_eq!(stored(None, IpStoreMode::Masked), None);
        assert_eq!(stored(None, IpStoreMode::Full), None);
    }

    #[test]
    fn the_setting_defaults_to_masked_and_rejects_anything_else() {
        assert_eq!(parse_mode(None), IpStoreMode::Masked);
        assert_eq!(parse_mode(Some("")), IpStoreMode::Masked);
        assert_eq!(parse_mode(Some("masked")), IpStoreMode::Masked);
        assert_eq!(parse_mode(Some(" FULL ")), IpStoreMode::Full);
        assert_eq!(parse_mode(Some("off")), IpStoreMode::Off);
        assert_eq!(parse_mode(Some("yes")), IpStoreMode::Masked);
        assert_eq!(mode_label(IpStoreMode::Masked), "脱敏");
        assert_eq!(mode_label(IpStoreMode::Full), "完整");
        assert_eq!(mode_label(IpStoreMode::Off), "不记录");
    }
}
