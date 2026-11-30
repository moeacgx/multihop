//! The add flow: zone, proxied @ and *, SSL mode flexible, edge certificate.
//!
//! The SSL mode is flexible: visitors reach Cloudflare over HTTPS, Cloudflare reaches the
//! origin over HTTP on port 80, so the origin needs no certificate and nothing is written to
//! local disk.
//!
//! Every step is idempotent, so a retry after a partial failure continues where the last attempt
//! stopped: an existing zone and matching records are reused, and the SSL mode and edge
//! certificate are only set or read. `on_progress` is called after every step that wrote
//! something, with everything written so far, so the caller can persist it before a later step
//! can fail.

use std::net::IpAddr;

use super::config::CloudflareConfig;
use super::plugin::{validate_root_domain, CloudflarePlugin};
use super::types::{AddStep, CloudflareError, DnsAndCertStatus, DnsRecord, OperationResult};

fn config_failure(mut res: OperationResult, error: CloudflareError) -> OperationResult {
    res.status = DnsAndCertStatus::ConfigError;
    res.reason = Some(error.to_string());
    res
}

impl CloudflarePlugin {
    pub fn add_domain(
        &self,
        root_domain: &str,
        on_progress: &mut dyn FnMut(&OperationResult),
    ) -> OperationResult {
        use DnsAndCertStatus::{DnsFailed, NsNotSwitched, SslFailed};

        let mut res = OperationResult::new(root_domain);
        if let Err(e) = validate_root_domain(root_domain) {
            return config_failure(res, e);
        }
        let cfg = match self.config() {
            Ok(cfg) => cfg,
            Err(e) => return config_failure(res, e),
        };
        let token = cfg.api_token.as_str();
        let wildcard = format!("*.{}", root_domain);

        // 1. zone: reuse an existing one, otherwise create it (its name servers are reported)
        let zone = match self.http.get_zone(root_domain, token) {
            Ok(Some(zone)) => zone,
            Ok(None) => match self.http.create_zone(root_domain, &cfg.account_id, token) {
                Ok(zone) => {
                    res.zone_created = true;
                    zone
                }
                Err(e) => return res.fail(DnsFailed, AddStep::Zone, e),
            },
            Err(e) => return res.fail(DnsFailed, AddStep::Zone, e),
        };
        res.zone_id = Some(zone.zone_id.clone());
        res.ns_switched = zone.is_active();
        if !zone.is_active() {
            res.ns_records = Some(zone.ns_records.clone());
        }
        on_progress(&res);

        // 2. proxied @ and * (each one is recorded as soon as it exists)
        match self.ensure_record(&cfg, &zone.zone_id, root_domain) {
            Ok(record) => {
                res.at_record_id = Some(record.id);
                on_progress(&res);
            }
            Err(e) => return res.fail(DnsFailed, AddStep::AtRecord, e),
        }
        match self.ensure_record(&cfg, &zone.zone_id, &wildcard) {
            Ok(record) => {
                res.wildcard_record_id = Some(record.id);
                on_progress(&res);
            }
            Err(e) => return res.fail(DnsFailed, AddStep::WildcardRecord, e),
        }

        // 3. SSL mode flexible; the client reads the value back and fails unless it is flexible
        if let Err(e) = self.http.set_ssl_mode_flexible(&zone.zone_id, token) {
            return res.fail(SslFailed, AddStep::SslMode, e);
        }
        res.ssl_mode = Some("flexible".to_string());
        on_progress(&res);

        // 4. NS switch is judged by the zone status only (active / pending), never by DNS lookups.
        //    Cloudflare issues the edge certificate after activation, so nothing more can be
        //    checked until the name servers have been switched.
        if !zone.is_active() {
            res.status = NsNotSwitched;
            res.reason =
                Some("Zone 还没有生效：请到域名注册商把 NS 改成返回的地址，再重新接入".to_string());
            return res;
        }

        // 5. the universal edge certificate must cover the root and the first-level wildcard and be
        //    active: visitors still reach Cloudflare over HTTPS
        let hostnames = [root_domain.to_string(), wildcard];
        match self
            .http
            .edge_certificate_active(&zone.zone_id, &hostnames, token)
        {
            Ok(true) => {}
            Ok(false) => {
                return res.fail(
                    SslFailed,
                    AddStep::EdgeCert,
                    "通用证书还没有覆盖根域名和 *.根域名，或还没有生效，请稍后重试",
                )
            }
            Err(e) => return res.fail(SslFailed, AddStep::EdgeCert, e),
        }
        res.cert_configured = true;
        on_progress(&res);
        res
    }

    /// Set the SSL mode of an existing zone to flexible and read it back. Nothing else is touched.
    pub fn set_ssl_flexible(&self, zone_id: &str) -> Result<(), CloudflareError> {
        let cfg = self.config()?;
        self.http.set_ssl_mode_flexible(zone_id, &cfg.api_token)
    }

    /// Reuse the record when it already exists exactly as we need it (same address type, address
    /// and proxied). Any other record on that name is left alone and reported as a conflict
    /// instead of being overwritten or duplicated.
    fn ensure_record(
        &self,
        cfg: &CloudflareConfig,
        zone_id: &str,
        name: &str,
    ) -> Result<DnsRecord, CloudflareError> {
        let token = cfg.api_token.as_str();
        let existing = self.http.find_dns_records(zone_id, name, token)?;
        if existing.is_empty() {
            return self
                .http
                .create_dns_record(zone_id, name, &cfg.source_ip.to_string(), token);
        }
        let matching = existing.iter().find(|r| {
            r.record_type == cfg.record_type()
                && r.proxied
                && r.content.parse::<IpAddr>().ok() == Some(cfg.source_ip)
        });
        if let Some(record) = matching {
            return Ok(record.clone());
        }
        let other = &existing[0];
        Err(CloudflareError::DnsRecordFailed(format!(
            "{} already has a different record ({} {} proxied={}); not overwriting it",
            name, other.record_type, other.content, other.proxied
        )))
    }
}
