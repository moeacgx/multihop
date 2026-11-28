mod cloudflare_ranges;
mod types;
#[cfg(test)]
pub mod vendor;
#[cfg(not(test))]
mod vendor;

use cloudflare_ranges::is_cloudflare_ip;
pub use types::DomainColor;
use vendor::{MonitorVendor, ProvinceResult};

use std::collections::HashMap;

/// Monitor plugin reports domain color and reason
/// Does not decide whether a domain can participate in extraction
#[allow(dead_code)] // Public API, used in tests
pub struct MonitorPlugin {
    vendor: Box<dyn MonitorVendor>,
}

impl MonitorPlugin {
    /// Create monitor plugin with the given vendor implementation
    pub fn with_vendor(vendor: Box<dyn MonitorVendor>) -> Self {
        Self { vendor }
    }

    /// Create monitor plugin with default vendor
    /// In production, reads credentials from environment variables
    pub fn new() -> Self {
        Self::with_vendor(Box::new(vendor::BoceVendor::new()))
    }

    /// Check a root domain and return (color, reason)
    /// Panics if domain is not in pools (caller should validate)
    #[allow(dead_code)] // Public API, used in tests
    pub fn check_domain(&self, root_domain: &str) -> (DomainColor, String) {
        let provinces = self.vendor.check_domain(root_domain);
        calculate_domain_status(provinces)
    }
}

impl Default for MonitorPlugin {
    fn default() -> Self {
        Self::new()
    }
}

/// Calculate domain color and reason from province results
#[allow(dead_code)] // Used in tests
fn calculate_domain_status(provinces: HashMap<String, ProvinceResult>) -> (DomainColor, String) {
    let total = provinces.len();
    if total == 0 {
        return (DomainColor::Normal, "No provinces checked".to_string());
    }

    let mut failed_provinces = Vec::new();

    for (province, result) in &provinces {
        let is_failed = match result {
            ProvinceResult::Unavailable { failed_ratio } => {
                // More than half nodes failed
                *failed_ratio > 0.5
            }
            ProvinceResult::ResolvedToNonCloudflare { ip } => {
                // Resolved to non-Cloudflare address
                !is_cloudflare_ip(ip)
            }
            ProvinceResult::Available => false,
        };

        if is_failed {
            failed_provinces.push(province.clone());
        }
    }

    let failed_count = failed_provinces.len();
    let failed_ratio = failed_count as f64 / total as f64;

    // Less than 2/3 failed: Normal
    if failed_ratio < 2.0 / 3.0 {
        return (
            DomainColor::Normal,
            format!("{}/{} provinces accessible", total - failed_count, total),
        );
    }

    // All failed: Red
    if failed_count == total {
        return (
            DomainColor::Red,
            format!(
                "立即处理：所有省份不可访问 ({})",
                failed_provinces.join(", ")
            ),
        );
    }

    // Between 2/3 and all: Yellow
    (
        DomainColor::Yellow,
        format!(
            "建议处理：{}/{} 省份不可访问 ({})",
            failed_count,
            total,
            failed_provinces.join(", ")
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use vendor::MockVendor;

    #[test]
    fn test_all_available_is_normal() {
        let mut mock = MockVendor::new();
        mock.set_result(
            "example.com",
            vec![
                ("Beijing".to_string(), ProvinceResult::Available),
                ("Shanghai".to_string(), ProvinceResult::Available),
                ("Guangdong".to_string(), ProvinceResult::Available),
            ]
            .into_iter()
            .collect(),
        );

        let plugin = MonitorPlugin::with_vendor(Box::new(mock));
        let (color, reason) = plugin.check_domain("example.com");

        assert_eq!(color, DomainColor::Normal);
        assert!(reason.contains("3/3"));
    }

    #[test]
    fn test_all_failed_is_red() {
        let mut mock = MockVendor::new();
        mock.set_result(
            "bad.com",
            vec![
                (
                    "Beijing".to_string(),
                    ProvinceResult::Unavailable { failed_ratio: 0.6 },
                ),
                (
                    "Shanghai".to_string(),
                    ProvinceResult::Unavailable { failed_ratio: 0.8 },
                ),
                (
                    "Guangdong".to_string(),
                    ProvinceResult::Unavailable { failed_ratio: 1.0 },
                ),
            ]
            .into_iter()
            .collect(),
        );

        let plugin = MonitorPlugin::with_vendor(Box::new(mock));
        let (color, reason) = plugin.check_domain("bad.com");

        assert_eq!(color, DomainColor::Red);
        assert!(reason.contains("立即处理"));
        assert!(reason.contains("所有省份不可访问"));
    }

    #[test]
    fn test_two_thirds_failed_is_yellow() {
        let mut mock = MockVendor::new();
        mock.set_result(
            "partial.com",
            vec![
                (
                    "Beijing".to_string(),
                    ProvinceResult::Unavailable { failed_ratio: 0.6 },
                ),
                (
                    "Shanghai".to_string(),
                    ProvinceResult::Unavailable { failed_ratio: 0.7 },
                ),
                ("Guangdong".to_string(), ProvinceResult::Available),
            ]
            .into_iter()
            .collect(),
        );

        let plugin = MonitorPlugin::with_vendor(Box::new(mock));
        let (color, reason) = plugin.check_domain("partial.com");

        assert_eq!(color, DomainColor::Yellow);
        assert!(reason.contains("建议处理"));
        assert!(reason.contains("2/3"));
    }

    #[test]
    fn test_exactly_two_thirds_boundary() {
        let mut mock = MockVendor::new();
        // 6 provinces, 4 failed = exactly 2/3
        mock.set_result(
            "boundary.com",
            vec![
                (
                    "P1".to_string(),
                    ProvinceResult::Unavailable { failed_ratio: 0.6 },
                ),
                (
                    "P2".to_string(),
                    ProvinceResult::Unavailable { failed_ratio: 0.6 },
                ),
                (
                    "P3".to_string(),
                    ProvinceResult::Unavailable { failed_ratio: 0.6 },
                ),
                (
                    "P4".to_string(),
                    ProvinceResult::Unavailable { failed_ratio: 0.6 },
                ),
                ("P5".to_string(), ProvinceResult::Available),
                ("P6".to_string(), ProvinceResult::Available),
            ]
            .into_iter()
            .collect(),
        );

        let plugin = MonitorPlugin::with_vendor(Box::new(mock));
        let (color, reason) = plugin.check_domain("boundary.com");

        assert_eq!(color, DomainColor::Yellow);
        assert!(reason.contains("建议处理"));
    }

    #[test]
    fn test_just_below_two_thirds_is_normal() {
        let mut mock = MockVendor::new();
        // 7 provinces, 4 failed = 4/7 < 2/3
        mock.set_result(
            "below.com",
            vec![
                (
                    "P1".to_string(),
                    ProvinceResult::Unavailable { failed_ratio: 0.6 },
                ),
                (
                    "P2".to_string(),
                    ProvinceResult::Unavailable { failed_ratio: 0.6 },
                ),
                (
                    "P3".to_string(),
                    ProvinceResult::Unavailable { failed_ratio: 0.6 },
                ),
                (
                    "P4".to_string(),
                    ProvinceResult::Unavailable { failed_ratio: 0.6 },
                ),
                ("P5".to_string(), ProvinceResult::Available),
                ("P6".to_string(), ProvinceResult::Available),
                ("P7".to_string(), ProvinceResult::Available),
            ]
            .into_iter()
            .collect(),
        );

        let plugin = MonitorPlugin::with_vendor(Box::new(mock));
        let (color, reason) = plugin.check_domain("below.com");

        assert_eq!(color, DomainColor::Normal);
        assert!(reason.contains("3/7"));
    }

    #[test]
    fn test_non_cloudflare_ip_counts_as_failed() {
        let mut mock = MockVendor::new();
        mock.set_result(
            "hijacked.com",
            vec![
                (
                    "Beijing".to_string(),
                    ProvinceResult::ResolvedToNonCloudflare {
                        ip: "1.2.3.4".to_string(),
                    },
                ),
                (
                    "Shanghai".to_string(),
                    ProvinceResult::ResolvedToNonCloudflare {
                        ip: "5.6.7.8".to_string(),
                    },
                ),
                (
                    "Guangdong".to_string(),
                    ProvinceResult::ResolvedToNonCloudflare {
                        ip: "9.10.11.12".to_string(),
                    },
                ),
            ]
            .into_iter()
            .collect(),
        );

        let plugin = MonitorPlugin::with_vendor(Box::new(mock));
        let (color, reason) = plugin.check_domain("hijacked.com");

        assert_eq!(color, DomainColor::Red);
        assert!(reason.contains("立即处理"));
    }

    #[test]
    fn test_cloudflare_ip_is_available() {
        let mut mock = MockVendor::new();
        mock.set_result(
            "good.com",
            vec![
                (
                    "Beijing".to_string(),
                    ProvinceResult::ResolvedToNonCloudflare {
                        ip: "104.16.1.1".to_string(), // Cloudflare IP
                    },
                ),
                (
                    "Shanghai".to_string(),
                    ProvinceResult::ResolvedToNonCloudflare {
                        ip: "172.64.1.1".to_string(), // Cloudflare IP
                    },
                ),
                ("Guangdong".to_string(), ProvinceResult::Available),
            ]
            .into_iter()
            .collect(),
        );

        let plugin = MonitorPlugin::with_vendor(Box::new(mock));
        let (color, _reason) = plugin.check_domain("good.com");

        assert_eq!(color, DomainColor::Normal);
    }
}
