//! Mock Cloudflare client for tests. No request ever leaves the process.

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard};

use super::types::{CloudflareError, DnsRecord, HttpClient, VerifyError, ZoneInfo};

pub struct MockState {
    /// Zones by domain name
    pub zones: HashMap<String, ZoneInfo>,
    pub zone_status_on_create: String,
    /// (zone id, record)
    pub records: Vec<(String, DnsRecord)>,
    pub next_id: u32,
    /// Every client call, e.g. `create_zone example.com`
    pub calls: Vec<String>,
    pub fail_get_zone: HashSet<String>,
    pub fail_create_zone: bool,
    pub fail_create_record_names: HashSet<String>,
    pub fail_ssl: bool,
    /// What Cloudflare reports when the SSL mode is read back after the change
    pub ssl_readback: String,
    /// SSL mode per zone ID, as last set
    pub ssl_modes: HashMap<String, String>,
    pub edge_active: bool,
    pub fail_delete_ids: HashSet<String>,
    /// What `verify_token` answers (None: the token is fine)
    pub verify_error: Option<VerifyError>,
    /// Tokens that came with calls, in order (every call records the token it was given)
    pub tokens: Vec<String>,
}

#[derive(Clone)]
pub struct MockClient(Arc<Mutex<MockState>>);

pub fn zone_info(domain: &str, status: &str) -> ZoneInfo {
    ZoneInfo {
        zone_id: format!("zone-{}", domain),
        ns_records: vec![
            "ada.ns.cloudflare.com".to_string(),
            "bob.ns.cloudflare.com".to_string(),
        ],
        status: status.to_string(),
    }
}

impl MockClient {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(MockState {
            zones: HashMap::new(),
            zone_status_on_create: "pending".to_string(),
            records: Vec::new(),
            next_id: 0,
            calls: Vec::new(),
            fail_get_zone: HashSet::new(),
            fail_create_zone: false,
            fail_create_record_names: HashSet::new(),
            fail_ssl: false,
            ssl_readback: "flexible".to_string(),
            ssl_modes: HashMap::new(),
            edge_active: true,
            fail_delete_ids: HashSet::new(),
            verify_error: None,
            tokens: Vec::new(),
        })))
    }

    pub fn state(&self) -> MutexGuard<'_, MockState> {
        self.0.lock().unwrap()
    }

    /// Number of calls that start with `prefix`
    pub fn count(&self, prefix: &str) -> usize {
        self.state()
            .calls
            .iter()
            .filter(|c| c.starts_with(prefix))
            .count()
    }

    pub fn add_zone(&self, domain: &str, status: &str) {
        self.state()
            .zones
            .insert(domain.to_string(), zone_info(domain, status));
    }

    pub fn add_record(
        &self,
        domain: &str,
        name: &str,
        record_type: &str,
        content: &str,
        proxied: bool,
    ) {
        let mut state = self.state();
        state.next_id += 1;
        let record = DnsRecord {
            id: format!("pre-{}", state.next_id),
            record_type: record_type.to_string(),
            name: name.to_string(),
            content: content.to_string(),
            proxied,
        };
        state.records.push((format!("zone-{}", domain), record));
    }
}

impl HttpClient for MockClient {
    fn verify_token(&self, token: &str) -> Result<(), VerifyError> {
        let mut state = self.state();
        state.calls.push("verify_token".to_string());
        state.tokens.push(token.to_string());
        match state.verify_error {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    fn get_zone(&self, domain: &str, token: &str) -> Result<Option<ZoneInfo>, CloudflareError> {
        let mut state = self.state();
        state.tokens.push(token.to_string());
        state.calls.push(format!("get_zone {}", domain));
        if state.fail_get_zone.contains(domain) {
            return Err(CloudflareError::ApiError("zone lookup failed".to_string()));
        }
        Ok(state.zones.get(domain).cloned())
    }

    fn create_zone(
        &self,
        domain: &str,
        _account_id: &str,
        _token: &str,
    ) -> Result<ZoneInfo, CloudflareError> {
        let mut state = self.state();
        state.calls.push(format!("create_zone {}", domain));
        if state.fail_create_zone {
            return Err(CloudflareError::ApiError(
                "zone creation failed".to_string(),
            ));
        }
        let zone = zone_info(domain, &state.zone_status_on_create.clone());
        state.zones.insert(domain.to_string(), zone.clone());
        Ok(zone)
    }

    fn find_dns_records(
        &self,
        zone_id: &str,
        name: &str,
        _token: &str,
    ) -> Result<Vec<DnsRecord>, CloudflareError> {
        let mut state = self.state();
        state.calls.push(format!("find_dns_records {}", name));
        Ok(state
            .records
            .iter()
            .filter(|(zone, r)| zone == zone_id && r.name == name)
            .map(|(_, r)| r.clone())
            .collect())
    }

    fn create_dns_record(
        &self,
        zone_id: &str,
        name: &str,
        content: &str,
        _token: &str,
    ) -> Result<DnsRecord, CloudflareError> {
        let mut state = self.state();
        state.calls.push(format!("create_dns_record {}", name));
        if state.fail_create_record_names.contains(name) {
            return Err(CloudflareError::DnsRecordFailed(format!(
                "cannot create {}",
                name
            )));
        }
        state.next_id += 1;
        let record_type = match content.parse::<IpAddr>() {
            Ok(IpAddr::V6(_)) => "AAAA",
            _ => "A",
        };
        let record = DnsRecord {
            id: format!("rec-{}", state.next_id),
            record_type: record_type.to_string(),
            name: name.to_string(),
            content: content.to_string(),
            proxied: true,
        };
        state.records.push((zone_id.to_string(), record.clone()));
        Ok(record)
    }

    fn delete_dns_record(
        &self,
        _zone_id: &str,
        record_id: &str,
        _token: &str,
    ) -> Result<(), CloudflareError> {
        let mut state = self.state();
        state.calls.push(format!("delete_dns_record {}", record_id));
        if state.fail_delete_ids.contains(record_id) {
            return Err(CloudflareError::DnsRecordFailed(
                "delete refused".to_string(),
            ));
        }
        // an unknown ID is already gone, which counts as deleted
        state.records.retain(|(_, r)| r.id != record_id);
        Ok(())
    }

    fn set_ssl_mode_flexible(&self, zone_id: &str, _token: &str) -> Result<(), CloudflareError> {
        let mut state = self.state();
        state
            .calls
            .push(format!("set_ssl_mode_flexible {}", zone_id));
        if state.fail_ssl {
            return Err(CloudflareError::CertificateFailed(
                "设置 SSL 模式没有成功：Cloudflare 拒绝了这次修改".to_string(),
            ));
        }
        if state.ssl_readback != "flexible" {
            let reported = state.ssl_readback.clone();
            return Err(CloudflareError::CertificateFailed(format!(
                "读回 SSL 模式：Cloudflare 回报的 SSL 模式是 {}，不是灵活（flexible）",
                reported
            )));
        }
        state
            .ssl_modes
            .insert(zone_id.to_string(), "flexible".to_string());
        Ok(())
    }

    fn edge_certificate_active(
        &self,
        zone_id: &str,
        _hostnames: &[String],
        _token: &str,
    ) -> Result<bool, CloudflareError> {
        let mut state = self.state();
        state
            .calls
            .push(format!("edge_certificate_active {}", zone_id));
        Ok(state.edge_active)
    }
}
