/// Domain color reported by monitor plugin
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum DomainColor {
    Normal,
    Yellow,
    Red,
}

/// Monitor plugin reports domain color and reason
/// Does not decide whether a domain can participate in extraction
pub struct MonitorPlugin {
    // Implementation deferred to future PRs
}

impl MonitorPlugin {
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for MonitorPlugin {
    fn default() -> Self {
        Self::new()
    }
}
