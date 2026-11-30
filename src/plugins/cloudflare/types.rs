//! Shared types for the Cloudflare plugin: results, errors and the HTTP client trait.

use thiserror::Error;

/// Outcome of one add attempt for a root domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DnsAndCertStatus {
    /// Zone active, @ and * written, SSL mode flexible, edge certificate active
    Success,
    /// Zone lookup/creation or an @ / * record failed
    DnsFailed,
    /// SSL mode or edge certificate failed
    SslFailed,
    /// Zone exists but is not active yet: the NS has not been switched to Cloudflare
    NsNotSwitched,
    /// Configuration is missing or invalid; nothing was attempted
    ConfigError,
}

/// The step an add attempt stopped at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddStep {
    Zone,
    AtRecord,
    WildcardRecord,
    SslMode,
    EdgeCert,
}

impl AddStep {
    /// The value stored in `cloudflare_metadata.failed_step`
    pub fn label(self) -> &'static str {
        match self {
            AddStep::Zone => "zone",
            AddStep::AtRecord => "@ record",
            AddStep::WildcardRecord => "* record",
            AddStep::SslMode => "SSL mode",
            AddStep::EdgeCert => "edge certificate",
        }
    }

    /// The name used in the Chinese reason text
    pub fn zh(self) -> &'static str {
        match self {
            AddStep::Zone => "Zone",
            AddStep::AtRecord => "@ 记录",
            AddStep::WildcardRecord => "* 记录",
            AddStep::SslMode => "SSL 模式",
            AddStep::EdgeCert => "边缘证书",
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
    /// SSL mode is flexible and the edge certificate is active
    pub cert_configured: bool,
    /// Zone status is active
    pub ns_switched: bool,
    /// The SSL mode Cloudflare confirmed ("flexible") once that step succeeded
    pub ssl_mode: Option<String>,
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
            ssl_mode: None,
        }
    }

    /// Mark the attempt as stopped at `step`
    pub fn fail(mut self, status: DnsAndCertStatus, step: AddStep, error: impl ToString) -> Self {
        self.status = status;
        self.failed_step = Some(step);
        self.reason = Some(format!("{}这一步失败：{}", step.zh(), error.to_string()));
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
    #[error("{0}")]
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

/// Why a token check failed. The raw answer of Cloudflare is not kept: it is not shown to the
/// admin and could carry details that do not belong in a page or a log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyError {
    NoToken,
    /// The request did not reach Cloudflare (network, DNS, timeout)
    Network,
    /// Cloudflare answered but does not accept the token
    Rejected,
    /// Cloudflare accepts the token but it is not active (expired or disabled)
    Inactive,
    /// The answer was not what the API documents
    Unexpected,
}

impl VerifyError {
    pub fn message(self) -> &'static str {
        match self {
            VerifyError::NoToken => "还没有设置 API 令牌",
            VerifyError::Network => "连不上 Cloudflare，请检查服务器的网络",
            VerifyError::Rejected => "Cloudflare 不接受这个令牌，请检查令牌是否填对",
            VerifyError::Inactive => "令牌已过期或被停用，请在 Cloudflare 重新生成",
            VerifyError::Unexpected => "Cloudflare 返回了无法识别的内容，请稍后再试",
        }
    }
}

/// HTTP client trait so the plugin logic can be tested without real requests.
/// `RealHttpClient` (client.rs) implements it against the Cloudflare v4 API; tests use a mock.
pub trait HttpClient: Send + Sync {
    /// Check the token. https://developers.cloudflare.com/api/resources/user/subresources/tokens/methods/verify/
    fn verify_token(&self, token: &str) -> Result<(), VerifyError>;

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

    /// Set the zone SSL mode to flexible and read it back. Anything but `flexible` in the
    /// answer is an error with a Chinese reason.
    /// https://developers.cloudflare.com/api/resources/zones/subresources/settings/methods/edit/
    /// https://developers.cloudflare.com/ssl/origin-configuration/ssl-modes/
    fn set_ssl_mode_flexible(&self, zone_id: &str, token: &str) -> Result<(), CloudflareError>;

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
