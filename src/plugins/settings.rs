//! Where plugin configuration comes from: admin settings first, environment variables second,
//! otherwise missing.
//!
//! The admin settings live in SQLite (`plugin_settings`). The plugins read them through the
//! `PluginSettings` handle, which keeps a copy in memory so a plugin never has to lock the core
//! (the core is locked while a plugin runs). Every write goes through the core, which stores the
//! row first and then updates the copy; the next read, whether by a timer round or by a manual
//! operation, sees the new value without a restart.
//!
//! The handle also keeps the result of the last run of each plugin, for the plugin page.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub type EnvLookup = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Where a setting's current value comes from
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Admin,
    Env,
    Unset,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Admin => "后台设置",
            Source::Env => "环境变量",
            Source::Unset => "未设置",
        }
    }
}

/// How the last run of a plugin ended
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRecord {
    pub at: i64,
    pub ok: bool,
    /// The round was not run (plugin stopped, or configuration missing)
    pub skipped: bool,
    pub summary: String,
}

#[derive(Clone)]
pub struct PluginSettings {
    values: Arc<RwLock<HashMap<String, String>>>,
    env: EnvLookup,
    runs: Arc<Mutex<HashMap<String, RunRecord>>>,
}

impl Default for PluginSettings {
    fn default() -> Self {
        Self::new()
    }
}

fn non_empty(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl PluginSettings {
    /// Reads the real process environment. A `MULTIHOP_*` name still works as the old name of
    /// the matching `TIAOTIAOMAO_*` variable.
    pub fn new() -> Self {
        Self::with_env(crate::env_compat::var)
    }

    /// Reads a custom environment (tests)
    pub fn with_env(env: impl Fn(&str) -> Option<String> + Send + Sync + 'static) -> Self {
        Self {
            values: Arc::new(RwLock::new(HashMap::new())),
            env: Arc::new(env),
            runs: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Replace the whole copy of the admin settings
    pub fn replace_all(&self, values: HashMap<String, String>) {
        *self.values.write().unwrap_or_else(|e| e.into_inner()) = values;
    }

    /// An empty value removes the setting, so the plugin falls back to the environment
    pub fn apply(&self, key: &str, value: Option<&str>) {
        let mut map = self.values.write().unwrap_or_else(|e| e.into_inner());
        match value.map(str::trim).filter(|v| !v.is_empty()) {
            Some(v) => {
                map.insert(key.to_string(), v.to_string());
            }
            None => {
                map.remove(key);
            }
        }
    }

    pub fn admin_value(&self, key: &str) -> Option<String> {
        non_empty(
            self.values
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .get(key)
                .cloned(),
        )
    }

    pub fn env_value(&self, key: &str) -> Option<String> {
        non_empty((self.env)(key))
    }

    /// The value in use and where it comes from: admin settings, then the environment
    pub fn resolve(&self, key: &str) -> (Option<String>, Source) {
        if let Some(v) = self.admin_value(key) {
            return (Some(v), Source::Admin);
        }
        if let Some(v) = self.env_value(key) {
            return (Some(v), Source::Env);
        }
        (None, Source::Unset)
    }

    /// The value in use, for the plugins
    pub fn lookup(&self, key: &str) -> Option<String> {
        self.resolve(key).0
    }

    pub fn record_run(&self, plugin: &str, ok: bool, skipped: bool, summary: impl Into<String>) {
        self.runs.lock().unwrap_or_else(|e| e.into_inner()).insert(
            plugin.to_string(),
            RunRecord {
                at: now_secs(),
                ok,
                skipped,
                summary: summary.into(),
            },
        );
    }

    pub fn last_run(&self, plugin: &str) -> Option<RunRecord> {
        self.runs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(plugin)
            .cloned()
    }
}

/// "已设置（末 4 位 abcd）" for a secret. A secret of 4 characters or fewer shows no part of
/// itself.
pub fn mask_secret(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() > 4 {
        let tail: String = chars[chars.len() - 4..].iter().collect();
        format!("已设置（末 4 位 {}）", tail)
    } else {
        "已设置".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(env: &[(&'static str, &'static str)]) -> PluginSettings {
        let map: HashMap<&'static str, &'static str> = env.iter().cloned().collect();
        PluginSettings::with_env(move |k| map.get(k).map(|v| v.to_string()))
    }

    #[test]
    fn admin_setting_beats_environment_which_beats_missing() {
        let s = settings(&[("K", "from-env")]);
        assert_eq!(s.resolve("K"), (Some("from-env".into()), Source::Env));
        s.apply("K", Some("from-admin"));
        assert_eq!(s.resolve("K"), (Some("from-admin".into()), Source::Admin));
        assert_eq!(s.resolve("NOPE"), (None, Source::Unset));
    }

    #[test]
    fn clearing_falls_back_to_the_environment() {
        let s = settings(&[("K", "from-env")]);
        s.apply("K", Some("from-admin"));
        s.apply("K", None);
        assert_eq!(s.resolve("K"), (Some("from-env".into()), Source::Env));
        s.apply("K", Some("   "));
        assert_eq!(s.resolve("K").1, Source::Env);
    }

    #[test]
    fn a_new_value_is_seen_by_the_next_read_through_a_clone() {
        let s = settings(&[]);
        let other = s.clone();
        assert_eq!(other.lookup("K"), None);
        s.apply("K", Some("v1"));
        assert_eq!(other.lookup("K").as_deref(), Some("v1"));
        s.apply("K", Some("v2"));
        assert_eq!(other.lookup("K").as_deref(), Some("v2"));
    }

    #[test]
    fn mask_shows_only_the_last_four() {
        assert_eq!(mask_secret("abcdefgh1234"), "已设置（末 4 位 1234）");
        assert_eq!(mask_secret("abcd"), "已设置");
    }

    #[test]
    fn last_run_is_kept_per_plugin() {
        let s = settings(&[]);
        assert!(s.last_run("monitor").is_none());
        s.record_run("monitor", true, false, "上报 3 个");
        let r = s.last_run("monitor").unwrap();
        assert!(r.ok && !r.skipped);
        assert_eq!(r.summary, "上报 3 个");
        assert!(s.last_run("cloudflare").is_none());
    }
}
