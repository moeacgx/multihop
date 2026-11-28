//! Cloudflare plugin configuration. Everything comes from environment variables; nothing is
//! stored in the repository.

use std::fmt;
use std::net::IpAddr;
use std::path::PathBuf;

use super::types::CloudflareError;

pub const ENV_API_TOKEN: &str = "CLOUDFLARE_API_TOKEN";
pub const ENV_ACCOUNT_ID: &str = "CLOUDFLARE_ACCOUNT_ID";
pub const ENV_SOURCE_IP: &str = "MULTIHOP_SOURCE_IP";
pub const ENV_CERT_DIR: &str = "MULTIHOP_CERT_DIR";

#[derive(Clone)]
pub struct CloudflareConfig {
    pub api_token: String,
    pub account_id: String,
    /// Origin address the proxied @ and * records point at
    pub source_ip: IpAddr,
    /// Directory for origin certificates and private keys (one sub-directory per root domain)
    pub cert_dir: PathBuf,
}

impl fmt::Debug for CloudflareConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CloudflareConfig")
            .field("api_token", &"<redacted>")
            .field("account_id", &self.account_id)
            .field("source_ip", &self.source_ip)
            .field("cert_dir", &self.cert_dir)
            .finish()
    }
}

impl CloudflareConfig {
    pub fn from_env() -> Result<Self, CloudflareError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, CloudflareError> {
        let mut missing: Vec<&str> = Vec::new();
        let mut read = |name: &'static str| -> String {
            match get(name)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
            {
                Some(v) => v,
                None => {
                    missing.push(name);
                    String::new()
                }
            }
        };
        let api_token = read(ENV_API_TOKEN);
        let account_id = read(ENV_ACCOUNT_ID);
        let source_ip = read(ENV_SOURCE_IP);
        let cert_dir = read(ENV_CERT_DIR);
        if !missing.is_empty() {
            return Err(CloudflareError::InvalidConfig(format!(
                "missing environment variables: {}",
                missing.join(", ")
            )));
        }
        let source_ip: IpAddr = source_ip.parse().map_err(|_| {
            CloudflareError::InvalidConfig(format!(
                "{} is not a valid IPv4/IPv6 address: {}",
                ENV_SOURCE_IP, source_ip
            ))
        })?;
        Ok(Self {
            api_token,
            account_id,
            source_ip,
            cert_dir: PathBuf::from(cert_dir),
        })
    }

    /// A for IPv4 origins, AAAA for IPv6 origins
    pub fn record_type(&self) -> &'static str {
        match self.source_ip {
            IpAddr::V4(_) => "A",
            IpAddr::V6(_) => "AAAA",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn lookup(pairs: &[(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<&'static str, &'static str> = pairs.iter().cloned().collect();
        move |k| map.get(k).map(|v| v.to_string())
    }

    #[test]
    fn reads_all_variables() {
        let cfg = CloudflareConfig::from_lookup(lookup(&[
            (ENV_API_TOKEN, "tok"),
            (ENV_ACCOUNT_ID, "acc"),
            (ENV_SOURCE_IP, "203.0.113.7"),
            (ENV_CERT_DIR, "/var/lib/multihop/certs"),
        ]))
        .unwrap();
        assert_eq!(cfg.api_token, "tok");
        assert_eq!(cfg.record_type(), "A");
        assert_eq!(cfg.cert_dir, PathBuf::from("/var/lib/multihop/certs"));
    }

    #[test]
    fn ipv6_source_uses_aaaa() {
        let cfg = CloudflareConfig::from_lookup(lookup(&[
            (ENV_API_TOKEN, "tok"),
            (ENV_ACCOUNT_ID, "acc"),
            (ENV_SOURCE_IP, "2001:db8::1"),
            (ENV_CERT_DIR, "certs"),
        ]))
        .unwrap();
        assert_eq!(cfg.record_type(), "AAAA");
    }

    #[test]
    fn lists_every_missing_variable() {
        let err = CloudflareConfig::from_lookup(lookup(&[(ENV_API_TOKEN, "tok")])).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains(ENV_ACCOUNT_ID));
        assert!(msg.contains(ENV_SOURCE_IP));
        assert!(msg.contains(ENV_CERT_DIR));
        assert!(!msg.contains(ENV_API_TOKEN));
    }

    #[test]
    fn rejects_invalid_ip_and_hides_token_in_debug() {
        let err = CloudflareConfig::from_lookup(lookup(&[
            (ENV_API_TOKEN, "secret-token"),
            (ENV_ACCOUNT_ID, "acc"),
            (ENV_SOURCE_IP, "not-an-ip"),
            (ENV_CERT_DIR, "certs"),
        ]))
        .unwrap_err();
        assert!(err.to_string().contains(ENV_SOURCE_IP));

        let cfg = CloudflareConfig {
            api_token: "secret-token".into(),
            account_id: "acc".into(),
            source_ip: "1.2.3.4".parse().unwrap(),
            cert_dir: PathBuf::from("certs"),
        };
        assert!(!format!("{:?}", cfg).contains("secret-token"));
    }
}
