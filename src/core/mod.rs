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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::monitor::MonitorPlugin;
    use crate::storage::{DomainPool, RootDomainRecord};

    #[test]
    fn test_monitor_does_not_toggle_dispatch_switch() {
        let plugin_host = PluginHost::new();
        let mut core = Core::new(plugin_host);

        // Add a domain to pool
        core.storage_mut()
            .add_domain(RootDomainRecord {
                root_domain: "test.com".to_string(),
                pool: DomainPool::Entry,
                prefix: Some("www".to_string()),
                note: None,
                color: None,
                reason: None,
                pooled: true,
            })
            .unwrap();

        // Get initial dispatch switch state
        let initial_switches = core.storage().get_switches().unwrap();
        let initial_dispatch = initial_switches.dispatch;

        // Simulate monitor reporting yellow
        core.handle_domain_status_report(
            "test.com".to_string(),
            DomainColor::Yellow,
            "建议处理：测试原因".to_string(),
        )
        .unwrap();

        // Verify dispatch switch unchanged
        let after_switches = core.storage().get_switches().unwrap();
        assert_eq!(
            initial_dispatch, after_switches.dispatch,
            "Dispatch switch should not change after monitor report"
        );

        // Verify color was updated
        let color = core.get_domain_color("test.com");
        assert_eq!(color, Some(DomainColor::Yellow));
    }

    #[test]
    fn test_monitor_recovery_does_not_toggle_switch() {
        let plugin_host = PluginHost::new();
        let mut core = Core::new(plugin_host);

        // Add domain
        core.storage_mut()
            .add_domain(RootDomainRecord {
                root_domain: "recover.com".to_string(),
                pool: DomainPool::Transit,
                prefix: None,
                note: None,
                color: None,
                reason: None,
                pooled: true,
            })
            .unwrap();

        // Report red
        core.handle_domain_status_report(
            "recover.com".to_string(),
            DomainColor::Red,
            "立即处理：所有省份不可访问".to_string(),
        )
        .unwrap();

        let switches_after_red = core.storage().get_switches().unwrap();

        // Recover to normal
        core.handle_domain_status_report(
            "recover.com".to_string(),
            DomainColor::Normal,
            "已恢复".to_string(),
        )
        .unwrap();

        let switches_after_recovery = core.storage().get_switches().unwrap();
        assert_eq!(
            switches_after_red.dispatch, switches_after_recovery.dispatch,
            "Dispatch switch should not change when domain recovers"
        );

        // Verify color was updated to normal
        let color = core.get_domain_color("recover.com");
        assert_eq!(color, Some(DomainColor::Normal));
    }

    #[test]
    fn test_monitor_plugin_integration() {
        use crate::plugins::monitor::vendor::MockVendor;
        use crate::plugins::monitor::vendor::ProvinceResult;

        // Create mock vendor with predetermined results
        let mut mock = MockVendor::new();
        mock.set_result(
            "example.com",
            vec![
                (
                    "Beijing".to_string(),
                    ProvinceResult::Unavailable { failed_ratio: 0.8 },
                ),
                (
                    "Shanghai".to_string(),
                    ProvinceResult::Unavailable { failed_ratio: 0.9 },
                ),
                ("Guangdong".to_string(), ProvinceResult::Available),
            ]
            .into_iter()
            .collect(),
        );

        let monitor = MonitorPlugin::with_vendor(Box::new(mock));
        let (color, reason) = monitor.check_domain("example.com");

        assert_eq!(color, DomainColor::Yellow);
        assert!(reason.contains("建议处理"));
        assert!(reason.contains("2/3"));
    }
}
