//! Input checks for the admin API. Every message is meant to be shown to the operator, so they
//! are written in Chinese and say which field is wrong.

use rand::Rng;

use crate::storage::{DomainPool, RootDomainRecord};

fn is_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 63
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A root domain: lower-case ASCII labels separated by dots, at least two labels.
/// IDNs must be given in punycode, the same rule the Cloudflare plugin applies.
pub fn root_domain(input: &str) -> Result<String, String> {
    let value = input.trim().trim_end_matches('.').to_ascii_lowercase();
    if value.is_empty() {
        return Err("根域名不能为空".to_string());
    }
    if !value.is_ascii() {
        return Err(format!(
            "根域名「{}」含有非 ASCII 字符，国际化域名请填 punycode 形式（xn-- 开头）",
            input.trim()
        ));
    }
    if value.len() > 253 {
        return Err(format!("根域名「{}」太长", value));
    }
    let labels: Vec<&str> = value.split('.').collect();
    if labels.len() < 2 || !labels.iter().all(|l| is_label(l)) {
        return Err(format!(
            "「{}」不是合法的根域名，只能用小写字母、数字和连字符，并用点分隔，例如 example.com",
            value
        ));
    }
    Ok(value)
}

/// An entry prefix: one label
pub fn prefix(input: &str) -> Result<String, String> {
    let value = input.trim().to_ascii_lowercase();
    if value.is_empty() {
        return Err("入口域名必须填写前缀".to_string());
    }
    if !is_label(&value) {
        return Err(format!(
            "前缀「{}」不合法，只能用小写字母、数字和连字符，不能以连字符开头或结尾",
            value
        ));
    }
    Ok(value)
}

/// Build the record of a newly added root domain. New domains are never pooled.
pub fn new_domain_record(
    root: &str,
    pool: &str,
    prefix_value: Option<&str>,
    note: Option<&str>,
) -> Result<RootDomainRecord, String> {
    let pool: DomainPool = pool
        .parse()
        .map_err(|_| "域名池只能是入口、中转或出口".to_string())?;
    let root_domain = root_domain(root)?;
    let prefix = match pool {
        DomainPool::Entry => Some(self::prefix(prefix_value.unwrap_or(""))?),
        // transit and exit roots have no fixed prefix
        _ => None,
    };
    Ok(RootDomainRecord {
        root_domain,
        pool,
        prefix,
        note: clean_note(note)?,
        color: None,
        reason: None,
        pooled: false,
    })
}

pub fn clean_note(note: Option<&str>) -> Result<Option<String>, String> {
    let note = note.map(str::trim).filter(|n| !n.is_empty());
    if let Some(n) = note {
        if n.chars().count() > 500 {
            return Err("备注不能超过 500 个字".to_string());
        }
    }
    Ok(note.map(str::to_string))
}

pub fn name(input: &str, what: &str) -> Result<String, String> {
    let value = input.trim();
    if value.is_empty() {
        return Err(format!("{}不能为空", what));
    }
    if value.chars().count() > 100 {
        return Err(format!("{}不能超过 100 个字", what));
    }
    Ok(value.to_string())
}

/// A target link: http or https with a host
pub fn target_link(input: &str) -> Result<String, String> {
    let value = input.trim();
    if value.is_empty() {
        return Err("目标链接不能为空".to_string());
    }
    if value.len() > 2048 {
        return Err("目标链接太长".to_string());
    }
    let rest = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
        .ok_or_else(|| "目标链接必须以 http:// 或 https:// 开头".to_string())?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() || value.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("目标链接格式不正确".to_string());
    }
    Ok(value.to_string())
}

/// A short code: letters, digits, `-` and `_`
pub fn short_code(input: &str) -> Result<String, String> {
    let value = input.trim();
    if value.is_empty() {
        return Err("短码不能为空".to_string());
    }
    if value.len() > 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("短码只能用字母、数字、连字符和下划线，最长 64 位".to_string());
    }
    Ok(value.to_string())
}

pub fn random_short_code() -> String {
    const CHARS: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut rng = rand::thread_rng();
    (0..6)
        .map(|_| CHARS[rng.gen_range(0..CHARS.len())] as char)
        .collect()
}

pub fn transit_layers(value: Option<i32>) -> Result<i32, String> {
    let layers = value.unwrap_or(2);
    if layers < 0 {
        return Err("中转层数不能小于 0".to_string());
    }
    Ok(layers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_domains_are_normalised_and_checked() {
        assert_eq!(root_domain(" Example.COM. ").unwrap(), "example.com");
        assert!(root_domain("").is_err());
        assert!(root_domain("localhost").is_err());
        assert!(root_domain("bad_domain.com").is_err());
        assert!(root_domain("-a.com").is_err());
        assert!(root_domain("例子.com").unwrap_err().contains("punycode"));
        assert!(root_domain("a..com").is_err());
    }

    #[test]
    fn entry_needs_a_prefix_other_pools_drop_it() {
        assert!(new_domain_record("a.com", "entry", None, None).is_err());
        let entry = new_domain_record("a.com", "entry", Some("Go"), None).unwrap();
        assert_eq!(entry.prefix.as_deref(), Some("go"));
        let transit = new_domain_record("b.com", "transit", Some("x"), None).unwrap();
        assert_eq!(transit.prefix, None);
        assert!(!transit.pooled);
        assert!(new_domain_record("b.com", "other", None, None).is_err());
    }

    #[test]
    fn links_and_short_codes() {
        assert!(target_link("https://example.com/a?b=1").is_ok());
        assert!(target_link("ftp://example.com").is_err());
        assert!(target_link("https://").is_err());
        assert!(target_link("https://exa mple.com").is_err());
        assert!(short_code("abc-1_X").is_ok());
        assert!(short_code("a/b").is_err());
        assert!(short_code("").is_err());
        assert_eq!(random_short_code().len(), 6);
    }

    #[test]
    fn negative_layers_are_rejected() {
        assert_eq!(transit_layers(None).unwrap(), 2);
        assert_eq!(transit_layers(Some(0)).unwrap(), 0);
        assert!(transit_layers(Some(-1)).is_err());
    }
}
