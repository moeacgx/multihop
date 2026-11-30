//! Cloudflare plugin: zone, proxied `@` and `*` records, origin and edge certificates.
//! Behaviour is described in `docs/plugins/cloudflare.md`.
#![allow(dead_code)]

mod add;
mod cert;
mod client;
mod config;
mod plugin;
#[cfg(test)]
pub mod testing;
#[cfg(test)]
mod tests;
mod types;

#[allow(unused_imports)]
pub use config::{CloudflareConfig, ENV_ACCOUNT_ID, ENV_API_TOKEN, ENV_CERT_DIR, ENV_SOURCE_IP};
#[allow(unused_imports)]
pub use plugin::CloudflarePlugin;
#[allow(unused_imports)]
pub use types::{
    AddStep, CloudflareError, DeleteOutcome, DnsAndCertStatus, DnsRecord, HttpClient,
    OperationResult, VerifyError, ZoneInfo,
};
