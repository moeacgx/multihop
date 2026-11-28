//! Shared types for the Cloudflare plugin: results, errors and the HTTP client trait.

use thiserror::Error;

/// Outcome of one add attempt for a root domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DnsAndCertStatus {
    /// Zone active, @ and * written, origin certificate issued, SSL mode Full (strict), edge certificate active
    Success,
    /// Zone lookup/creation or an @ / * record failed
    DnsFailed,
    /// Origin certificate, SSL mode or edge certificate failed
    CertFailed,
    /// Zone exists but is not active yet: the NS has not been switched to Cloudflare
    NsNotSwitched,
    /// Environment configuration is missing or invalid; nothing was attempted
    ConfigError,
}

/// The step an add attempt stopped at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddStep {
    Zone,
    AtRecord,
    WildcardRecord,
    OriginCert,
    SslMode,
    EdgeCert,
}

impl AddStep {
    pub fn label(self) -> &'static str {
        match self {
            AddStep::Zone => "zone",
            AddStep::AtRecord => "@ record",
            AddStep::WildcardRecord => "* record",
            AddStep::OriginCert => "origin certificate",
            AddStep::SslMode => "SSL mode",
            AddStep::EdgeCert => "edge certificate",
        }
    }
}

/// Result of adding one root domain. Everything that was written is reported here even when a
/// later step failed, so the caller can persist it and a retry or delete can pick it up.
#[derive(Debug, Clone)]
pub struct OperationResult {
    pub root_domain: String,
    pub status: DnsAndCertStatus,
    /// Step that failed (None for Success and NsNotSwitched)
    pub failed_step: Option<AddStep>,
    /// Human-readable reason when the status is not Success
    pub reason: Option<String>,
    pub zone_id: Option<String>,
    /// True when this call created the zone
    pub zone_created: bool,
    /// Cloudflare name servers; set while the zone is not active yet
    pub ns_records: Option<Vec<String>>,
    pub at_record_id: Option<String>,
    pub wildcard_record_id: Option<String>,
    /// Origin certificate issued, SSL mode strict and edge certificate active
    pub cert_configured: bool,
    /// Zone status is active
    pub ns_switched: bool,
    pub cert_path: Option<String>,
    pub key_path: Option<String>,
}

impl OperationResult {
    pub fn new(root_domain: &str) -> Self {
        Self {
            root_domain: root_domain.to_string(),
            status: DnsAndCertStatus::Success,
            failed_step: None,
            reason: None,
            zone_id: None,
            zone_created: false,
            ns_records: None,
            at_record_id: None,
            wildcard_record_id: None,
            cert_configured: false,
            ns_switched: false,
            cert_path: None,
            key_path: None,
        }
    }

    /// Mark the attempt as stopped at `step`
    pub fn fail(mut self, status: DnsAndCertStatus, step: AddStep, error: impl ToString) -> Self {
        self.status = status;
        self.failed_step = Some(step);
        self.reason = Some(format!("{} failed: {}", step.label(), error.to_string()));
        self
    }
}

/// What is left at Cloudflare after a delete attempt. A record whose ID is still set here was
/// not deleted and must be kept in storage so the delete can be retried.
#[derive(Debug, Clone, Default)]
pub struct DeleteOutcome {
    pub at_remaining: Option<String>,
    pub wildcard_remaining: Option<String>,
    pub errors: Vec<String>,
}

impl DeleteOutcome {
    pub fn is_complete(&self) -> bool {
        self.at_remaining.is_none() && self.wildcard_remaining.is_none()
    }
}

#[derive(Debug, Error)]
pub enum CloudflareError {
    #[error("API request failed: {0}")]
    ApiError(String),
    #[error("DNS record operation failed: {0}")]
    DnsRecordFailed(String),
    #[error("Certificate operation failed: {0}")]
    CertificateFailed(String),
    #[error("Invalid configuration: {0}")]
    InvalidConfig(String),
}

/// Cloudflare zone info
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneInfo {
    pub zone_id: String,
    pub ns_records: Vec<String>,
    /// Zone status as reported by Cloudflare: "active" once the NS points at Cloudflare, "pending" before
    pub status: String,
}

impl ZoneInfo {
    pub fn is_active(&self) -> bool {
        self.status == "active"
    }
}

/// A DNS record as returned by Cloudflare
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsRecord {
    pub id: String,
    pub record_type: String,
    /// Fully qualified name, e.g. `example.com` or `*.example.com`
    pub name: String,
    pub content: String,
    pub proxied: bool,
}

/// HTTP client trait so the plugin logic can be tested without real requests.
/// `RealHttpClient` (client.rs) implements it against the Cloudflare v4 API; tests use a mock.
pub trait HttpClient: Send + Sync {
    /// Look a zone up by name. https://developers.cloudflare.com/api/resources/zones/methods/list/
    fn get_zone(&self, domain: &str, token: &str) -> Result<Option<ZoneInfo>, CloudflareError>;

    /// Create a zone; the returned `ns_records` are the name servers the user must switch to.
    /// https://developers.cloudflare.com/api/resources/zones/methods/create/
    fn create_zone(
        &self,
        domain: &str,
        account_id: &str,
        token: &str,
    ) -> Result<ZoneInfo, CloudflareError>;

    /// DNS records with exactly this fully qualified name.
    /// https://developers.cloudflare.com/api/resources/dns/subresources/records/methods/list/
    fn find_dns_records(
        &self,
        zone_id: &str,
        name: &str,
        token: &str,
    ) -> Result<Vec<DnsRecord>, CloudflareError>;

    /// Create a proxied A (IPv4 content) or AAAA (IPv6 content) record.
    /// https://developers.cloudflare.com/api/resources/dns/subresources/records/methods/create/
    fn create_dns_record(
        &self,
        zone_id: &str,
        name: &str,
        content: &str,
        token: &str,
    ) -> Result<DnsRecord, CloudflareError>;

    /// Delete a record. A record that is already gone counts as deleted.
    /// https://developers.cloudflare.com/api/resources/dns/subresources/records/methods/delete/
    fn delete_dns_record(
        &self,
        zone_id: &str,
        record_id: &str,
        token: &str,
    ) -> Result<(), CloudflareError>;

    /// Sign a CSR with Cloudflare Origin CA and return the certificate PEM.
    /// https://developers.cloudflare.com/api/resources/origin_ca_certificates/methods/create/
    fn issue_origin_certificate(
        &self,
        hostnames: &[String],
        csr_pem: &str,
        token: &str,
    ) -> Result<String, CloudflareError>;

    /// Set the zone SSL mode to Full (strict).
    /// https://developers.cloudflare.com/api/resources/zones/subresources/settings/methods/edit/
    /// https://developers.cloudflare.com/ssl/origin-configuration/ssl-modes/
    fn set_ssl_mode_strict(&self, zone_id: &str, token: &str) -> Result<(), CloudflareError>;

    /// True when Cloudflare's universal edge certificate covers all `hostnames` and is active.
    /// https://developers.cloudflare.com/api/resources/ssl/subresources/certificate_packs/methods/list/
    /// https://developers.cloudflare.com/ssl/edge-certificates/universal-ssl/
    fn edge_certificate_active(
        &self,
        zone_id: &str,
        hostnames: &[String],
        token: &str,
    ) -> Result<bool, CloudflareError>;
}
