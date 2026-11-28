mod cloudflare;
mod monitor;

pub use cloudflare::CloudflarePlugin;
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
