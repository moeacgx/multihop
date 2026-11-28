//! Core side of the Cloudflare plugin.
//!
//! The plugin only reports what it did. Here the core persists it (zone ID, both record IDs,
//! certificate state) and decides pool membership: a root domain is pooled only when the
//! plugin reports full success (DNS, NS switched, certificates) and everything was stored.
//! Batches are handled domain by domain, so one failure never touches the others.

use crate::plugins::{AddStep, DnsAndCertStatus, OperationResult};
use crate::storage::CloudflareMetadata;

use super::Core;

#[cfg(test)]
mod tests;

/// Result of adding one root domain
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct CloudflareAddOutcome {
    pub root_domain: String,
    /// True only when the domain was put into the pool
    pub pooled: bool,
    pub status: DnsAndCertStatus,
    pub failed_step: Option<AddStep>,
    /// Why the domain is not pooled (None when pooled)
    pub reason: Option<String>,
    /// Name servers to switch to; set while the zone is not active
    pub ns_records: Option<Vec<String>>,
    pub zone_created: bool,
}

/// Result of deleting one root domain
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct CloudflareDeleteOutcome {
    pub root_domain: String,
    /// True when the Cloudflare records and the pool record are gone
    pub removed: bool,
    pub reason: Option<String>,
}

fn status_label(status: DnsAndCertStatus) -> &'static str {
    match status {
        DnsAndCertStatus::Success => "success",
        DnsAndCertStatus::DnsFailed => "dns_failed",
        DnsAndCertStatus::CertFailed => "cert_failed",
        DnsAndCertStatus::NsNotSwitched => "ns_not_switched",
        DnsAndCertStatus::ConfigError => "config_error",
    }
}

impl CloudflareAddOutcome {
    fn from_result(res: &OperationResult) -> Self {
        Self {
            root_domain: res.root_domain.clone(),
            pooled: false,
            status: res.status,
            failed_step: res.failed_step,
            reason: res.reason.clone(),
            ns_records: res.ns_records.clone(),
            zone_created: res.zone_created,
        }
    }

    fn rejected(root_domain: &str, reason: String) -> Self {
        Self {
            root_domain: root_domain.to_string(),
            pooled: false,
            status: DnsAndCertStatus::ConfigError,
            failed_step: None,
            reason: Some(reason),
            ns_records: None,
            zone_created: false,
        }
    }
}

/// Stored state = what this attempt wrote, plus IDs from an earlier attempt on the same zone
/// that this attempt did not get to (so an early failure never forgets a record that exists).
fn merged_metadata(
    existing: Option<CloudflareMetadata>,
    res: &OperationResult,
    zone_id: &str,
    status: &str,
) -> CloudflareMetadata {
    let old = existing.filter(|m| m.zone_id == zone_id);
    let (old_at, old_wildcard, old_cert, old_key) = match old {
        Some(m) => (
            m.at_record_id,
            m.wildcard_record_id,
            m.cert_path,
            m.cert_key_path,
        ),
        None => (None, None, None, None),
    };
    CloudflareMetadata {
        root_domain: res.root_domain.clone(),
        zone_id: zone_id.to_string(),
        at_record_id: res.at_record_id.clone().or(old_at),
        wildcard_record_id: res.wildcard_record_id.clone().or(old_wildcard),
        cert_configured: res.cert_configured,
        ns_switched: res.ns_switched,
        cert_path: res.cert_path.clone().or(old_cert),
        cert_key_path: res.key_path.clone().or(old_key),
        status: status.to_string(),
        failed_step: res.failed_step.map(|s| s.label().to_string()),
        last_error: res.reason.clone(),
        ns_records: res.ns_records.clone().unwrap_or_default(),
    }
}

#[allow(dead_code)]
impl Core {
    /// Add one root domain through the Cloudflare plugin. The domain must already be in the
    /// pool list (not pooled yet). Progress is stored after every step that wrote something, so
    /// whatever exists at Cloudflare is recorded even when a later step fails.
    pub fn add_cloudflare_domain(&mut self, root_domain: &str) -> CloudflareAddOutcome {
        if let Err(e) = self.storage.get_domain(root_domain) {
            return CloudflareAddOutcome::rejected(root_domain, e.to_string());
        }

        let storage = &mut self.storage;
        let mut save_error: Option<String> = None;
        let result = self.plugin_host.add_cloudflare_domain(
            root_domain,
            &mut |progress: &OperationResult| {
                if let Some(zone_id) = progress.zone_id.as_deref() {
                    let existing = storage.get_cloudflare_metadata(root_domain).ok().flatten();
                    let meta = merged_metadata(existing, progress, zone_id, "in_progress");
                    if let Err(e) = storage.save_cloudflare_metadata(meta) {
                        save_error.get_or_insert(format!("saving progress failed: {}", e));
                    }
                }
            },
        );

        // final state of this attempt (nothing to store if it failed before a zone existed)
        if let Some(zone_id) = result.zone_id.as_deref() {
            let existing = storage.get_cloudflare_metadata(root_domain).ok().flatten();
            let meta = merged_metadata(existing, &result, zone_id, status_label(result.status));
            if let Err(e) = storage.save_cloudflare_metadata(meta) {
                save_error.get_or_insert(format!("saving result failed: {}", e));
            }
        }

        // pooled only on full success that was also stored; every other outcome stays unpooled
        let want_pooled = result.status == DnsAndCertStatus::Success && save_error.is_none();
        let mut outcome = CloudflareAddOutcome::from_result(&result);
        match storage.update_domain_pooled(root_domain, want_pooled) {
            Ok(()) => outcome.pooled = want_pooled,
            Err(e) => {
                save_error.get_or_insert(format!("updating pooled state failed: {}", e));
            }
        }
        if let Some(err) = save_error {
            outcome.pooled = false;
            outcome.reason = Some(match outcome.reason.take() {
                Some(reason) => format!("{}; {}", reason, err),
                None => err,
            });
        }
        outcome
    }

    /// Batch add: every root domain is judged on its own, results come back in input order
    pub fn add_cloudflare_domains(&mut self, root_domains: &[String]) -> Vec<CloudflareAddOutcome> {
        root_domains
            .iter()
            .map(|domain| self.add_cloudflare_domain(domain))
            .collect()
    }

    /// Delete one root domain: the `@` and `*` records are removed by the IDs read from storage
    /// (so this also works after a restart), then metadata and pool record are removed. If a
    /// record cannot be deleted, the remaining IDs stay in storage, the domain is taken out of
    /// the pool but kept, and the delete can be retried.
    pub fn delete_cloudflare_domain(&mut self, root_domain: &str) -> CloudflareDeleteOutcome {
        let done = |removed: bool, reason: Option<String>| CloudflareDeleteOutcome {
            root_domain: root_domain.to_string(),
            removed,
            reason,
        };
        if let Err(e) = self.storage.get_domain(root_domain) {
            return done(false, Some(e.to_string()));
        }
        let metadata = match self.storage.get_cloudflare_metadata(root_domain) {
            Ok(metadata) => metadata,
            Err(e) => return done(false, Some(format!("reading stored state failed: {}", e))),
        };

        if let Some(meta) = metadata {
            let outcome = self.plugin_host.delete_cloudflare_domain(
                &meta.zone_id,
                meta.at_record_id.as_deref(),
                meta.wildcard_record_id.as_deref(),
            );
            if !outcome.is_complete() {
                let reason = outcome.errors.join("; ");
                let mut kept = meta;
                kept.at_record_id = outcome.at_remaining;
                kept.wildcard_record_id = outcome.wildcard_remaining;
                kept.status = "delete_failed".to_string();
                kept.last_error = Some(reason.clone());
                let mut reason = reason;
                if let Err(e) = self.storage.save_cloudflare_metadata(kept) {
                    reason = format!("{}; saving the remaining record IDs failed: {}", reason, e);
                }
                if let Err(e) = self.storage.update_domain_pooled(root_domain, false) {
                    reason = format!("{}; updating pooled state failed: {}", reason, e);
                }
                return done(false, Some(reason));
            }
            if let Err(e) = self.storage.delete_cloudflare_metadata(root_domain) {
                return done(false, Some(format!("removing stored state failed: {}", e)));
            }
        }

        match self.storage.delete_domains(&[root_domain.to_string()]) {
            Ok(_) => done(true, None),
            Err(e) => done(
                false,
                Some(format!("removing the pool record failed: {}", e)),
            ),
        }
    }

    /// Batch delete: every root domain is handled on its own
    pub fn delete_cloudflare_domains(
        &mut self,
        root_domains: &[String],
    ) -> Vec<CloudflareDeleteOutcome> {
        root_domains
            .iter()
            .map(|domain| self.delete_cloudflare_domain(domain))
            .collect()
    }
}
