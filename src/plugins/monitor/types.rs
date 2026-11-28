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

/// Result of checking a single province
#[derive(Debug, Clone, PartialEq)]
pub enum ProvinceResult {
    /// All nodes in province are open and resolved to Cloudflare
    Available,
    /// More than half nodes failed to open
    Unavailable { failed_ratio: f64 },
    /// Nodes resolved to non-Cloudflare IP address
    ResolvedToNonCloudflare { ip: String },
}
