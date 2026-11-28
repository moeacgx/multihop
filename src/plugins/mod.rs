mod cloudflare;
mod monitor;

pub use cloudflare::CloudflarePlugin;
pub use monitor::MonitorPlugin;

/// Plugin host that manages compiled-in plugins
/// Plugins are modules compiled into the main program, not dynamic libraries
#[allow(dead_code)]
pub struct PluginHost {
    monitor: MonitorPlugin,
    cloudflare: CloudflarePlugin,
}

impl PluginHost {
    pub fn new() -> Self {
        Self {
            monitor: MonitorPlugin::new(),
            cloudflare: CloudflarePlugin::new(),
        }
    }
}

impl Default for PluginHost {
    fn default() -> Self {
        Self::new()
    }
}
