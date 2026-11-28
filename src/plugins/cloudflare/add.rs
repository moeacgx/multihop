//! The add flow: zone, proxied @ and *, origin certificate, SSL mode, edge certificate.
//!
//! Every step is idempotent, so a retry after a partial failure continues where the last attempt
//! stopped: an existing zone and matching records are reused, an already issued origin
//! certificate is kept, and the SSL mode and edge certificate are only set or read.
//! `on_progress` is called after every step that wrote something, with everything written so
//! far, so the caller can persist it before a later step can fail.

use std::net::IpAddr;

use super::cert::{cert_files_for, generate_csr, origin_cert_exists, write_origin_cert, CertFiles};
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
        use DnsAndCertStatus::{CertFailed, DnsFailed, NsNotSwitched};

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

        // 3. origin certificate for the root domain and *.root domain, kept on local disk
        let files = cert_files_for(&cfg.cert_dir, root_domain);
        if !origin_cert_exists(&files) {
            if let Err(e) = self.issue_origin_cert(&cfg, root_domain, &files) {
                return res.fail(CertFailed, AddStep::OriginCert, e);
            }
        }
        res.cert_path = Some(files.cert_path.to_string_lossy().into_owned());
        res.key_path = Some(files.key_path.to_string_lossy().into_owned());
        on_progress(&res);

        // 4. SSL mode Full (strict)
        if let Err(e) = self.http.set_ssl_mode_strict(&zone.zone_id, token) {
            return res.fail(CertFailed, AddStep::SslMode, e);
        }

        // 5. NS switch is judged by the zone status only (active / pending), never by DNS lookups.
        //    Cloudflare issues the edge certificate after activation, so nothing more can be
        //    checked until the name servers have been switched.
        if !zone.is_active() {
            res.status = NsNotSwitched;
            res.reason = Some(
                "zone is pending: switch the name servers at the registrar to the ones returned, then add the domain again"
                    .to_string(),
            );
            return res;
        }

        // 6. the universal edge certificate must cover the root and the first-level wildcard and be active
        let hostnames = [root_domain.to_string(), wildcard];
        match self.http.edge_certificate_active(&zone.zone_id, &hostnames, token) {
            Ok(true) => {}
            Ok(false) => {
                return res.fail(
                    CertFailed,
                    AddStep::EdgeCert,
                    "universal certificate for the root and the wildcard is not active yet; try again later",
                )
            }
            Err(e) => return res.fail(CertFailed, AddStep::EdgeCert, e),
        }
        res.cert_configured = true;
        on_progress(&res);
        res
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

    fn issue_origin_cert(
        &self,
        cfg: &CloudflareConfig,
        root_domain: &str,
        files: &CertFiles,
    ) -> Result<(), CloudflareError> {
        // The key pair is generated here; Origin CA only signs the CSR, so the private key
        // never leaves this machine.
        let generated = generate_csr(root_domain)?;
        let hostnames = vec![root_domain.to_string(), format!("*.{}", root_domain)];
        let cert_pem =
            self.http
                .issue_origin_certificate(&hostnames, &generated.csr_pem, &cfg.api_token)?;
        write_origin_cert(files, &cert_pem, &generated.key_pem)
    }
}
