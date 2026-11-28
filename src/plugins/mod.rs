pub mod cloudflare;
pub mod monitor;

#[allow(unused_imports)]
pub use cloudflare::{
    AddStep, CloudflareConfig, CloudflareError, CloudflarePlugin, DeleteOutcome, DnsAndCertStatus,
    DnsRecord, HttpClient, OperationResult, ZoneInfo,
};
#[allow(unused_imports)]
pub use cloudflare::{ENV_ACCOUNT_ID, ENV_API_TOKEN, ENV_CERT_DIR, ENV_SOURCE_IP};
pub use monitor::{DomainColor, MonitorPlugin};

/// Plugin host that manages compiled-in plugins
/// Provides narrow interfaces for plugins to report to core
/// Does NOT store domain status - that's moved to core's storage
#[allow(dead_code)]
pub struct PluginHost {
    monitor: MonitorPlugin,
    cloudflare: CloudflarePlugin,
}

#[allow(dead_code)]
impl PluginHost {
    pub fn new() -> Self {
        Self {
            monitor: MonitorPlugin::new(),
            cloudflare: CloudflarePlugin::new(),
        }
    }

    /// Build a host with specific plugins (tests use a mock monitor vendor and a mock HTTP client)
    pub fn with_plugins(monitor: MonitorPlugin, cloudflare: CloudflarePlugin) -> Self {
        Self {
            monitor,
            cloudflare,
        }
    }

    /// Build a host with a specific Cloudflare plugin (e.g. one using a mock HTTP client in tests)
    pub fn with_cloudflare(cloudflare: CloudflarePlugin) -> Self {
        Self {
            monitor: MonitorPlugin::new(),
            cloudflare,
        }
    }

    /// Get monitor plugin reference
    pub fn monitor(&self) -> &MonitorPlugin {
        &self.monitor
    }

    /// Get cloudflare plugin reference
    pub fn cloudflare(&self) -> &CloudflarePlugin {
        &self.cloudflare
    }

    /// Run the Cloudflare add flow for one root domain. The host only passes the plugin's
    /// progress and result on to the core; the core decides what is stored and whether the
    /// domain enters the pool.
    pub fn add_cloudflare_domain(
        &self,
        root_domain: &str,
        on_progress: &mut dyn FnMut(&OperationResult),
    ) -> OperationResult {
        self.cloudflare.add_domain(root_domain, on_progress)
    }

    /// Delete the `@` and `*` records by the IDs the core read from storage
    pub fn delete_cloudflare_domain(
        &self,
        zone_id: &str,
        at_record_id: Option<&str>,
        wildcard_record_id: Option<&str>,
    ) -> DeleteOutcome {
        self.cloudflare
            .delete_domain(zone_id, at_record_id, wildcard_record_id)
    }
}

impl Default for PluginHost {
    fn default() -> Self {
        Self::new()
    }
}
