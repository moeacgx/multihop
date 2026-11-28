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

    /// Report color and reason for a root domain
    /// Color is used in extraction, reason is for humans
    #[allow(dead_code)]
    pub fn report(&self, _domain: &str) -> (DomainColor, String) {
        (DomainColor::Normal, String::from("Not implemented"))
    }
}

impl Default for MonitorPlugin {
    fn default() -> Self {
        Self::new()
    }
}
