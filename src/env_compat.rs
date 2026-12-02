//! 环境变量改名后的兼容层：程序现在读 `TIAOTIAOMAO_*`，同时继续认旧的 `MULTIHOP_*`。
//!
//! 规则只有一条：新名字优先，旧名字作为后备。真正用到旧名字时，在标准错误上每个变量只提示
//! 一次「已更名」，提醒运维改过来；提示不走 stdout，MCP 的协议输出不会被弄脏。
//!
//! 新名字怎么写：把旧变量名的 `MULTIHOP_` 前缀换成 `TIAOTIAOMAO_`，其余部分不变，例如
//! `MULTIHOP_DB_PATH` → `TIAOTIAOMAO_DB_PATH`。

use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::OnceLock;

/// 新前缀
pub const PREFIX: &str = "TIAOTIAOMAO_";
/// 旧前缀，只作为后备
pub const LEGACY_PREFIX: &str = "MULTIHOP_";

/// 已经提示过的旧变量名，保证每个变量只提示一次
fn already_warned() -> &'static Mutex<HashSet<String>> {
    static WARNED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    WARNED.get_or_init(|| Mutex::new(HashSet::new()))
}

/// 某个旧变量名是否已经提示过；第一次遇到时返回 false 并记下来
fn first_sight(old_name: &str) -> bool {
    let mut warned = already_warned().lock().unwrap_or_else(|e| e.into_inner());
    warned.insert(old_name.to_string())
}

/// 旧名字里的 `MULTIHOP_X` 对应新名字 `TIAOTIAOMAO_X`
pub fn renamed(old_name: &str) -> Option<String> {
    old_name
        .strip_prefix(LEGACY_PREFIX)
        .map(|rest| format!("{}{}", PREFIX, rest))
}

/// 在给定环境里解析一个变量：先用新名字，再退回旧名字。
///
/// 传入的 `name` 可以是任意一种写法（新的或旧的），都会按同一条规则找。返回值和它实际用到的
/// 名字，后者用于提示。
pub fn resolve(
    name: &str,
    get: impl Fn(&str) -> Option<String>,
) -> (Option<String>, Option<String>) {
    let (new_name, old_name) = match name.strip_prefix(LEGACY_PREFIX) {
        Some(rest) => (format!("{}{}", PREFIX, rest), name.to_string()),
        None => match name.strip_prefix(PREFIX) {
            Some(rest) => (name.to_string(), format!("{}{}", LEGACY_PREFIX, rest)),
            // 没有前缀的名字（ADMIN_PASSWORD 之类）没有旧名字可退
            None => (name.to_string(), String::new()),
        },
    };
    if let Some(value) = non_empty(get(&new_name)) {
        return (Some(value), None);
    }
    if old_name.is_empty() {
        return (None, None);
    }
    match non_empty(get(&old_name)) {
        Some(value) => (Some(value), Some(old_name)),
        None => (None, None),
    }
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|v| !v.trim().is_empty())
}

/// 读进程环境里的一个变量，兼容旧名字。用到旧名字时在标准错误提示一次。
pub fn var(name: &str) -> Option<String> {
    let (value, used_old) = resolve(name, |n| std::env::var(n).ok());
    if let Some(old_name) = used_old {
        if first_sight(&old_name) {
            eprintln!(
                "提示：环境变量 {} 已更名，本次沿用了旧名字；请改用 {}",
                old_name,
                renamed(&old_name).unwrap_or_else(|| name.to_string())
            );
        }
    }
    value
}

/// 启动时检查一次：哪些旧变量还在被使用，攒成一行日志。`var` 已经逐条提示过，这里只是
/// 再给运维一条能直接看到的总览。
#[allow(dead_code)]
pub fn startup_notice(names_used: &[String]) {
    if names_used.is_empty() {
        return;
    }
    tracing::warn!(
        "检测到仍在使用的旧环境变量名：{}。它们仍然有效，但请改用 TIAOTIAOMAO_ 前缀",
        names_used.join("、")
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn lookup<'a>(map: &'a HashMap<&'a str, &'a str>) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| map.get(name).map(|v| v.to_string())
    }

    #[test]
    fn new_name_wins_when_both_are_set() {
        let env = HashMap::from([("TIAOTIAOMAO_PORT", "9000"), ("MULTIHOP_PORT", "3000")]);
        assert_eq!(
            resolve("MULTIHOP_PORT", lookup(&env)),
            (Some("9000".to_string()), None)
        );
    }

    #[test]
    fn old_name_is_the_fallback() {
        let env = HashMap::from([("MULTIHOP_PORT", "3000")]);
        assert_eq!(
            resolve("MULTIHOP_PORT", lookup(&env)),
            (Some("3000".to_string()), Some("MULTIHOP_PORT".to_string()))
        );
    }

    #[test]
    fn either_name_can_be_asked_for() {
        let env = HashMap::from([("MULTIHOP_DB_PATH", "/tmp/a.db")]);
        assert_eq!(
            resolve("TIAOTIAOMAO_DB_PATH", lookup(&env)).0.as_deref(),
            Some("/tmp/a.db")
        );
        assert_eq!(resolve("TIAOTIAOMAO_API_TOKEN", lookup(&env)), (None, None));
    }

    #[test]
    fn names_without_a_prefix_have_no_legacy_form() {
        let env = HashMap::from([("ADMIN_PASSWORD", "x")]);
        assert_eq!(
            resolve("ADMIN_PASSWORD", lookup(&env)),
            (Some("x".to_string()), None)
        );
        assert_eq!(resolve("ADMIN_USERNAME", lookup(&env)), (None, None));
    }

    #[test]
    fn empty_values_count_as_unset() {
        let env = HashMap::from([("TIAOTIAOMAO_PORT", "  "), ("MULTIHOP_PORT", "3000")]);
        assert_eq!(
            resolve("MULTIHOP_PORT", lookup(&env)),
            (Some("3000".to_string()), Some("MULTIHOP_PORT".to_string()))
        );
    }

    #[test]
    fn renamed_maps_the_prefix() {
        assert_eq!(
            renamed("MULTIHOP_MCP_KEY").as_deref(),
            Some("TIAOTIAOMAO_MCP_KEY")
        );
        assert_eq!(renamed("ADMIN_PASSWORD"), None);
    }
}
