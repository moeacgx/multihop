use std::fmt;
use std::str::FromStr;

/// Domain color reported by monitor plugin
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[allow(dead_code)]
pub enum DomainColor {
    Normal,
    Yellow,
    Red,
}

impl fmt::Display for DomainColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DomainColor::Normal => write!(f, "normal"),
            DomainColor::Yellow => write!(f, "yellow"),
            DomainColor::Red => write!(f, "red"),
        }
    }
}

impl FromStr for DomainColor {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "normal" => Ok(DomainColor::Normal),
            "yellow" => Ok(DomainColor::Yellow),
            "red" => Ok(DomainColor::Red),
            _ => Err(()),
        }
    }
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
