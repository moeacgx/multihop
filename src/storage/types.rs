use crate::plugins::DomainColor;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Domain pool type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DomainPool {
    Entry,
    Transit,
    Exit,
}

impl fmt::Display for DomainPool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DomainPool::Entry => write!(f, "entry"),
            DomainPool::Transit => write!(f, "transit"),
            DomainPool::Exit => write!(f, "exit"),
        }
    }
}

impl FromStr for DomainPool {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "entry" => Ok(DomainPool::Entry),
            "transit" => Ok(DomainPool::Transit),
            "exit" => Ok(DomainPool::Exit),
            _ => Err(()),
        }
    }
}

/// Exit mode for a URL
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[allow(dead_code)] // Public API used in tests
pub enum ExitMode {
    #[default]
    DirectJump,
    Nested,
}

impl fmt::Display for ExitMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExitMode::DirectJump => write!(f, "direct"),
            ExitMode::Nested => write!(f, "nested"),
        }
    }
}

impl FromStr for ExitMode {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "direct" => Ok(ExitMode::DirectJump),
            "nested" => Ok(ExitMode::Nested),
            _ => Err(()),
        }
    }
}

/// Page override setting (three-way)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[allow(dead_code)] // Public API used in tests
pub enum PageOverride {
    #[default]
    FollowGlobal,
    ForceOn,
    ForceOff,
}

impl fmt::Display for PageOverride {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PageOverride::FollowGlobal => write!(f, "follow"),
            PageOverride::ForceOn => write!(f, "on"),
            PageOverride::ForceOff => write!(f, "off"),
        }
    }
}

impl FromStr for PageOverride {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "follow" => Ok(PageOverride::FollowGlobal),
            "on" => Ok(PageOverride::ForceOn),
            "off" => Ok(PageOverride::ForceOff),
            _ => Err(()),
        }
    }
}

/// Root domain record in a pool
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)] // Public API used in tests
pub struct RootDomainRecord {
    pub root_domain: String,
    pub pool: DomainPool,
    pub prefix: Option<String>, // Only for entry pool
    pub note: Option<String>,
    pub color: Option<DomainColor>, // None if not yet reported
    pub reason: Option<String>,     // None if not yet reported
    pub pooled: bool,               // false = not yet pooled, cannot be drawn
}

/// URL record
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)] // Public API used in tests
pub struct UrlRecord {
    pub id: Option<i64>,
    pub name: String,
    pub link: String,
    pub note: Option<String>,
    pub entry_domain: String,
    pub transit_layers: i32,                 // default 2, min 0
    pub exit_mode: ExitMode,                 // default DirectJump
    pub transit_page_override: PageOverride, // default FollowGlobal
    pub exit_page_override: PageOverride,    // default FollowGlobal
}

/// Category record
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)] // Public API used in tests
pub struct CategoryRecord {
    pub id: Option<i64>,
    pub name: String,
    pub note: Option<String>,
}

/// Global switches record
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)] // Public API used in tests
pub struct SwitchesRecord {
    pub dispatch: bool,     // default false
    pub transit_page: bool, // default true
    pub exit_page: bool,    // default true
}

/// Cloudflare metadata for a root domain
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct CloudflareMetadata {
    pub root_domain: String,
    pub zone_id: String,
    pub at_record_id: Option<String>,       // ID of @ DNS record
    pub wildcard_record_id: Option<String>, // ID of * DNS record
    /// SSL mode is flexible and the edge certificate is active (rows from the strict days: the
    /// origin certificate was issued too)
    pub cert_configured: bool,
    pub ns_switched: bool,
    /// Legacy column from the origin certificate days: new rows leave it empty
    pub cert_path: Option<String>,
    /// Legacy column from the origin certificate days: new rows leave it empty
    pub cert_key_path: Option<String>,
    /// Outcome of the last add attempt: in_progress, success, dns_failed, ssl_failed,
    /// ns_not_switched, config_error, delete_failed (or unknown for rows from older versions).
    /// `cert_failed` is the old name of `ssl_failed` and may still be stored.
    pub status: String,
    /// Step the last attempt stopped at (e.g. "* record")
    pub failed_step: Option<String>,
    /// Reason of the last failure or pending state
    pub last_error: Option<String>,
    /// Cloudflare name servers to switch to while the zone is pending
    pub ns_records: Vec<String>,
    /// The SSL mode Cloudflare confirmed ("flexible"). Empty for rows from the strict days.
    pub ssl_mode: Option<String>,
}
