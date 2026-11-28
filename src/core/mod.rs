mod domain_pool;
mod jump_engine;
mod switches;

use crate::plugins::PluginHost;

pub use domain_pool::DomainPool;
pub use jump_engine::JumpEngine;
pub use switches::Switches;

/// Core owns the three domain pools, jump engine, three global switches, and plugin host
#[allow(dead_code)]
pub struct Core {
    /// Entry domain pool
    entry_pool: DomainPool,
    /// Transit domain pool
    transit_pool: DomainPool,
    /// Exit domain pool
    exit_pool: DomainPool,
    /// Jump engine
    jump_engine: JumpEngine,
    /// Three global switches: dispatch, transit page, exit page
    switches: Switches,
    /// Plugin host
    plugin_host: PluginHost,
}

impl Core {
    pub fn new(plugin_host: PluginHost) -> Self {
        Self {
            entry_pool: DomainPool::new(),
            transit_pool: DomainPool::new(),
            exit_pool: DomainPool::new(),
            jump_engine: JumpEngine::new(),
            switches: Switches::new(),
            plugin_host,
        }
    }
}
