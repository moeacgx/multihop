mod cloudflare;
mod jump_engine;

pub use jump_engine::{JumpEngine, JumpResult, LayerType};

use crate::plugins::{DomainColor, PluginHost};
use crate::storage::{Storage, StorageResult};

#[allow(unused_imports)]
pub use cloudflare::{CloudflareAddOutcome, CloudflareDeleteOutcome};

/// Core owns the three domain pools, jump engine, three global switches, and plugin host
#[allow(dead_code)]
pub struct Core {
    /// Storage layer
    storage: Storage,
    /// Jump engine
    jump_engine: JumpEngine,
    /// Plugin host (doesn't store color/reason anymore)
    plugin_host: PluginHost,
}

#[allow(dead_code)]
impl Core {
    pub fn new(plugin_host: PluginHost) -> Self {
        Self::with_storage(Storage::in_memory().unwrap(), plugin_host)
    }

    pub fn with_storage(storage: Storage, plugin_host: PluginHost) -> Self {
        Self {
            storage,
            jump_engine: JumpEngine::new(),
            plugin_host,
        }
    }

    /// Get plugin host reference
    pub fn plugin_host(&self) -> &PluginHost {
        &self.plugin_host
    }

    /// Get mutable plugin host reference
    pub fn plugin_host_mut(&mut self) -> &mut PluginHost {
        &mut self.plugin_host
    }

    /// Get storage reference
    pub fn storage(&self) -> &Storage {
        &self.storage
    }

    /// Get mutable storage reference
    pub fn storage_mut(&mut self) -> &mut Storage {
        &mut self.storage
    }

    /// Handle domain status report from monitor plugin
    /// This is called when plugin_host receives a report
    pub fn handle_domain_status_report(
        &mut self,
        root_domain: String,
        color: DomainColor,
        reason: String,
    ) -> StorageResult<()> {
        self.storage
            .update_domain_status(&root_domain, color, reason)
    }

    /// Get domain color from storage
    /// Returns None if domain doesn't exist or not yet reported
    pub fn get_domain_color(&self, domain: &str) -> Option<DomainColor> {
        self.storage
            .get_domain(domain)
            .ok()
            .and_then(|record| record.color)
    }
}
