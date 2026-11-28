mod core;
mod plugins;

fn main() {
    println!("Multihop core skeleton");

    // Initialize plugin host
    let plugin_host = plugins::PluginHost::new();

    // Initialize core
    let _core = core::Core::new(plugin_host);

    println!("Core initialized with plugin host");
}

#[cfg(test)]
mod tests {
    use super::*;
    use plugins::{DnsAndCertStatus, DomainColor};

    #[test]
    fn test_core_initialization() {
        let plugin_host = plugins::PluginHost::new();
        let _core = core::Core::new(plugin_host);
    }

    #[test]
    fn test_plugin_host_initialization() {
        let _plugin_host = plugins::PluginHost::new();
    }

    #[test]
    fn test_domain_status_report_through_host() {
        let mut plugin_host = plugins::PluginHost::new();

        // Plugin reports domain status through host
        plugin_host.submit_domain_status(
            "example.com".to_string(),
            DomainColor::Yellow,
            "High latency".to_string(),
        );

        // Core can read the reported status through host
        let status = plugin_host.get_domain_status("example.com");
        assert!(status.is_some());
        let (color, reason) = status.unwrap();
        assert_eq!(color, DomainColor::Yellow);
        assert_eq!(reason, "High latency");
    }

    #[test]
    fn test_domain_color_not_reported() {
        let plugin_host = plugins::PluginHost::new();

        // No report means None, not Normal
        let status = plugin_host.get_domain_status("unreported.com");
        assert!(status.is_none());
    }

    #[test]
    fn test_dns_cert_report_through_host() {
        let mut plugin_host = plugins::PluginHost::new();

        // Cloudflare plugin reports DNS and cert status through host
        plugin_host.submit_dns_cert_status("example.com".to_string(), DnsAndCertStatus::Success);

        let status = plugin_host.get_dns_cert_status("example.com");
        assert!(status.is_some());
        assert_eq!(status.unwrap(), DnsAndCertStatus::Success);
    }

    #[test]
    fn test_core_reads_domain_color() {
        let mut plugin_host = plugins::PluginHost::new();
        plugin_host.submit_domain_status(
            "example.com".to_string(),
            DomainColor::Red,
            "Blocked".to_string(),
        );

        let core = core::Core::new(plugin_host);

        // Core reads color through its plugin host
        let color = core.get_domain_color("example.com");
        assert!(color.is_some());
        assert_eq!(color.unwrap(), DomainColor::Red);

        // Not reported domain returns None
        let color_unreported = core.get_domain_color("unreported.com");
        assert!(color_unreported.is_none());
    }
}
