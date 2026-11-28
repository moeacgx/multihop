use crate::plugins::DomainColor;
use std::fmt;
use std::str::FromStr;

/// Exit mode for a URL
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitMode {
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

impl Default for ExitMode {
    fn default() -> Self {
        ExitMode::DirectJump
    }
}

/// Page override setting (three-way)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageOverride {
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

impl Default for PageOverride {
    fn default() -> Self {
        PageOverride::FollowGlobal
    }
}

/// Root domain record in a pool
#[derive(Debug, Clone)]
pub struct RootDomainRecord {
    pub root_domain: String,
    pub pool: String,           // "entry", "transit", "exit"
    pub prefix: Option<String>, // Only for entry pool
    pub note: Option<String>,
    pub color: Option<DomainColor>, // None if not yet reported
    pub reason: Option<String>,     // None if not yet reported
    pub pooled: bool,               // false = not yet pooled, cannot be drawn
}

/// URL record
#[derive(Debug, Clone)]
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
#[derive(Debug, Clone)]
pub struct CategoryRecord {
    pub id: Option<i64>,
    pub name: String,
    pub note: Option<String>,
}

/// Global switches record
#[derive(Debug, Clone)]
pub struct SwitchesRecord {
    pub dispatch: bool,     // default false
    pub transit_page: bool, // default true
    pub exit_page: bool,    // default true
}
