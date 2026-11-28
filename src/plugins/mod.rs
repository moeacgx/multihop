mod cloudflare;
mod monitor;

pub use cloudflare::{CloudflarePlugin, DnsAndCertStatus};
pub use monitor::{DomainColor, MonitorPlugin};

use std::collections::HashMap;

/// Domain status report from monitor plugin
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct DomainStatusReport {
    pub domain: String,
    pub color: DomainColor,
    pub reason: String,
}

/// DNS and certificate status report from Cloudflare plugin
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct DnsAndCertReport {
    pub domain: String,
    pub status: DnsAndCertStatus,
}

/// Plugin host that manages compiled-in plugins
/// Provides narrow interfaces for plugins to report to core
#[allow(dead_code)]
pub struct PluginHost {
    monitor: MonitorPlugin,
    cloudflare: CloudflarePlugin,
    /// Domain color and reason reported by monitor plugin
    domain_status: HashMap<String, (DomainColor, String)>,
    /// DNS and certificate status reported by Cloudflare plugin
    dns_cert_status: HashMap<String, DnsAndCertStatus>,
}

#[allow(dead_code)]
impl PluginHost {
    pub fn new() -> Self {
        Self {
            monitor: MonitorPlugin::new(),
            cloudflare: CloudflarePlugin::new(),
            domain_status: HashMap::new(),
            dns_cert_status: HashMap::new(),
        }
    }

    /// Submit domain status report from monitor plugin
    /// Only allows submitting domain + color + reason
    pub fn submit_domain_status(&mut self, domain: String, color: DomainColor, reason: String) {
        self.domain_status.insert(domain, (color, reason));
    }

    /// Submit DNS and certificate status from Cloudflare plugin
    pub fn submit_dns_cert_status(&mut self, domain: String, status: DnsAndCertStatus) {
        self.dns_cert_status.insert(domain, status);
    }

    /// Get domain status reported by monitor plugin
    /// Returns None if not yet reported
    pub fn get_domain_status(&self, domain: &str) -> Option<(DomainColor, String)> {
        self.domain_status.get(domain).cloned()
    }

    /// Get DNS and certificate status reported by Cloudflare plugin
    pub fn get_dns_cert_status(&self, domain: &str) -> Option<DnsAndCertStatus> {
        self.dns_cert_status.get(domain).cloned()
    }

    /// Get monitor plugin reference
    pub fn monitor(&self) -> &MonitorPlugin {
        &self.monitor
    }

    /// Get cloudflare plugin reference
    pub fn cloudflare(&self) -> &CloudflarePlugin {
        &self.cloudflare
    }
}

impl Default for PluginHost {
    fn default() -> Self {
        Self::new()
    }
}
