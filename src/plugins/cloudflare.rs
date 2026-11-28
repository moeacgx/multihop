use std::collections::HashMap;
use thiserror::Error;

/// DNS and certificate status
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum DnsAndCertStatus {
    /// Both DNS and certificate succeeded
    Success,
    /// DNS failed
    DnsFailed,
    /// Certificate failed
    CertFailed,
    /// NS not switched to Cloudflare
    NsNotSwitched,
    /// Both failed
    BothFailed,
}

/// Cloudflare API errors
#[derive(Debug, Error)]
#[allow(dead_code)]
pub enum CloudflareError {
    #[error("API request failed: {0}")]
    ApiError(String),
    #[error("Zone not found: {0}")]
    ZoneNotFound(String),
    #[error("DNS record creation failed: {0}")]
    DnsRecordFailed(String),
    #[error("Certificate configuration failed: {0}")]
    CertificateFailed(String),
    #[error("NS not switched to Cloudflare")]
    NsNotSwitched,
}

/// DNS record info for tracking
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct DnsRecordInfo {
    pub record_id: String,   // ID returned by Cloudflare API
    pub record_type: String, // "A" or "CNAME", etc.
}

/// Cloudflare zone info
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ZoneInfo {
    pub zone_id: String,
    pub ns_records: Vec<String>, // Nameservers returned by Cloudflare
}

/// Root domain Cloudflare state
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct CloudflareDomainState {
    pub zone_info: Option<ZoneInfo>,
    pub at_record: Option<DnsRecordInfo>,       // @ record
    pub wildcard_record: Option<DnsRecordInfo>, // * record
    pub cert_configured: bool,
    pub ns_switched: bool, // Did user switch NS to Cloudflare?
}

/// Cloudflare plugin handles DNS and certificate integration
/// Root domain enters core's pool only after both DNS and certificate succeed
#[allow(dead_code)]
pub struct CloudflarePlugin {
    // Maps root domain -> state
    domain_states: HashMap<String, CloudflareDomainState>,
    // HTTP client abstraction for testing
    http_client: Box<dyn HttpClient>,
}

/// HTTP client trait for testability
#[allow(dead_code)]
pub trait HttpClient: Send + Sync {
    /// Create a zone in Cloudflare
    fn create_zone(&self, domain: &str, api_token: &str) -> Result<ZoneInfo, CloudflareError>;

    /// Get zone info (checks if zone exists)
    fn get_zone(&self, domain: &str, api_token: &str) -> Result<Option<ZoneInfo>, CloudflareError>;

    /// Create DNS record (@)
    fn create_dns_record_root(
        &self,
        zone_id: &str,
        api_token: &str,
    ) -> Result<DnsRecordInfo, CloudflareError>;

    /// Create DNS record (*)
    fn create_dns_record_wildcard(
        &self,
        zone_id: &str,
        api_token: &str,
    ) -> Result<DnsRecordInfo, CloudflareError>;

    /// Delete DNS record
    fn delete_dns_record(
        &self,
        zone_id: &str,
        record_id: &str,
        api_token: &str,
    ) -> Result<(), CloudflareError>;

    /// Configure certificate
    fn configure_certificate(
        &self,
        zone_id: &str,
        domain: &str,
        api_token: &str,
    ) -> Result<(), CloudflareError>;

    /// Check if NS has been switched to Cloudflare (manual check)
    fn check_ns_switched(
        &self,
        domain: &str,
        expected_ns: &[String],
    ) -> Result<bool, CloudflareError>;
}

#[allow(dead_code)]
impl CloudflarePlugin {
    pub fn new() -> Self {
        Self::with_client(Box::new(RealHttpClient))
    }

    pub fn with_client(http_client: Box<dyn HttpClient>) -> Self {
        Self {
            domain_states: HashMap::new(),
            http_client,
        }
    }

    /// Add a root domain to Cloudflare
    /// Returns DNS and certificate status
    pub fn add_domain(
        &mut self,
        root_domain: &str,
        api_token: &str,
    ) -> Result<DnsAndCertStatus, CloudflareError> {
        // Get or create zone
        let zone_info = match self.http_client.get_zone(root_domain, api_token)? {
            Some(info) => info,
            None => {
                // Zone doesn't exist, create it
                self.http_client.create_zone(root_domain, api_token)?
            }
        };

        let zone_id = zone_info.zone_id.clone();

        // Create @ record
        let at_record = self
            .http_client
            .create_dns_record_root(&zone_id, api_token)
            .map_err(|e| CloudflareError::DnsRecordFailed(e.to_string()))?;

        // Create * record
        let wildcard_record = self
            .http_client
            .create_dns_record_wildcard(&zone_id, api_token)
            .map_err(|e| CloudflareError::DnsRecordFailed(e.to_string()))?;

        // Configure certificate
        self.http_client
            .configure_certificate(&zone_id, root_domain, api_token)
            .map_err(|e| CloudflareError::CertificateFailed(e.to_string()))?;

        // Check if NS has been switched
        let ns_switched = self
            .http_client
            .check_ns_switched(root_domain, &zone_info.ns_records)
            .unwrap_or(false);

        // Store state
        let state = CloudflareDomainState {
            zone_info: Some(zone_info),
            at_record: Some(at_record),
            wildcard_record: Some(wildcard_record),
            cert_configured: true,
            ns_switched,
        };
        self.domain_states.insert(root_domain.to_string(), state);

        // Return status
        let status = if ns_switched {
            DnsAndCertStatus::Success
        } else {
            DnsAndCertStatus::NsNotSwitched
        };

        Ok(status)
    }

    /// Delete a root domain from Cloudflare
    pub fn delete_domain(
        &mut self,
        root_domain: &str,
        api_token: &str,
    ) -> Result<(), CloudflareError> {
        if let Some(state) = self.domain_states.remove(root_domain) {
            if let Some(zone_info) = state.zone_info {
                // Delete @ record
                if let Some(at_record) = state.at_record {
                    self.http_client.delete_dns_record(
                        &zone_info.zone_id,
                        &at_record.record_id,
                        api_token,
                    )?;
                }

                // Delete * record
                if let Some(wildcard_record) = state.wildcard_record {
                    self.http_client.delete_dns_record(
                        &zone_info.zone_id,
                        &wildcard_record.record_id,
                        api_token,
                    )?;
                }
            }
        }
        Ok(())
    }

    /// Get status of a domain
    pub fn get_status(&self, root_domain: &str) -> Option<DnsAndCertStatus> {
        self.domain_states.get(root_domain).map(|state| {
            if !state.ns_switched {
                DnsAndCertStatus::NsNotSwitched
            } else if state.cert_configured
                && state.at_record.is_some()
                && state.wildcard_record.is_some()
            {
                DnsAndCertStatus::Success
            } else if !state.cert_configured {
                DnsAndCertStatus::CertFailed
            } else {
                DnsAndCertStatus::DnsFailed
            }
        })
    }

    /// Get zone info if domain was added
    pub fn get_zone_info(&self, root_domain: &str) -> Option<ZoneInfo> {
        self.domain_states
            .get(root_domain)
            .and_then(|state| state.zone_info.clone())
    }
}

impl Default for CloudflarePlugin {
    fn default() -> Self {
        Self::new()
    }
}

/// Real HTTP client implementation for Cloudflare API
struct RealHttpClient;

impl HttpClient for RealHttpClient {
    fn create_zone(&self, _domain: &str, _api_token: &str) -> Result<ZoneInfo, CloudflareError> {
        // Implementation deferred - will call Cloudflare API in future
        Err(CloudflareError::ApiError(
            "Real HTTP client not yet implemented".to_string(),
        ))
    }

    fn get_zone(
        &self,
        _domain: &str,
        _api_token: &str,
    ) -> Result<Option<ZoneInfo>, CloudflareError> {
        // Implementation deferred
        Err(CloudflareError::ApiError(
            "Real HTTP client not yet implemented".to_string(),
        ))
    }

    fn create_dns_record_root(
        &self,
        _zone_id: &str,
        _api_token: &str,
    ) -> Result<DnsRecordInfo, CloudflareError> {
        // Implementation deferred
        Err(CloudflareError::ApiError(
            "Real HTTP client not yet implemented".to_string(),
        ))
    }

    fn create_dns_record_wildcard(
        &self,
        _zone_id: &str,
        _api_token: &str,
    ) -> Result<DnsRecordInfo, CloudflareError> {
        // Implementation deferred
        Err(CloudflareError::ApiError(
            "Real HTTP client not yet implemented".to_string(),
        ))
    }

    fn delete_dns_record(
        &self,
        _zone_id: &str,
        _record_id: &str,
        _api_token: &str,
    ) -> Result<(), CloudflareError> {
        // Implementation deferred
        Err(CloudflareError::ApiError(
            "Real HTTP client not yet implemented".to_string(),
        ))
    }

    fn configure_certificate(
        &self,
        _zone_id: &str,
        _domain: &str,
        _api_token: &str,
    ) -> Result<(), CloudflareError> {
        // Implementation deferred
        Err(CloudflareError::ApiError(
            "Real HTTP client not yet implemented".to_string(),
        ))
    }

    fn check_ns_switched(
        &self,
        _domain: &str,
        _expected_ns: &[String],
    ) -> Result<bool, CloudflareError> {
        // Implementation deferred
        Err(CloudflareError::ApiError(
            "Real HTTP client not yet implemented".to_string(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mock HTTP client for testing
    struct MockHttpClient {
        create_zone_success: bool,
        zone_exists: bool,
        dns_success: bool,
        cert_success: bool,
        ns_switched: bool,
    }

    impl HttpClient for MockHttpClient {
        fn create_zone(&self, domain: &str, _api_token: &str) -> Result<ZoneInfo, CloudflareError> {
            if self.create_zone_success {
                Ok(ZoneInfo {
                    zone_id: format!("zone_{}", domain),
                    ns_records: vec!["ns1.example.com".to_string(), "ns2.example.com".to_string()],
                })
            } else {
                Err(CloudflareError::ApiError(
                    "Zone creation failed".to_string(),
                ))
            }
        }

        fn get_zone(
            &self,
            domain: &str,
            _api_token: &str,
        ) -> Result<Option<ZoneInfo>, CloudflareError> {
            if self.zone_exists {
                Ok(Some(ZoneInfo {
                    zone_id: format!("zone_{}", domain),
                    ns_records: vec!["ns1.example.com".to_string(), "ns2.example.com".to_string()],
                }))
            } else {
                Ok(None)
            }
        }

        fn create_dns_record_root(
            &self,
            zone_id: &str,
            _api_token: &str,
        ) -> Result<DnsRecordInfo, CloudflareError> {
            if self.dns_success {
                Ok(DnsRecordInfo {
                    record_id: format!("{}_at_record", zone_id),
                    record_type: "A".to_string(),
                })
            } else {
                Err(CloudflareError::DnsRecordFailed(
                    "@ record failed".to_string(),
                ))
            }
        }

        fn create_dns_record_wildcard(
            &self,
            zone_id: &str,
            _api_token: &str,
        ) -> Result<DnsRecordInfo, CloudflareError> {
            if self.dns_success {
                Ok(DnsRecordInfo {
                    record_id: format!("{}_wildcard_record", zone_id),
                    record_type: "A".to_string(),
                })
            } else {
                Err(CloudflareError::DnsRecordFailed(
                    "* record failed".to_string(),
                ))
            }
        }

        fn delete_dns_record(
            &self,
            _zone_id: &str,
            _record_id: &str,
            _api_token: &str,
        ) -> Result<(), CloudflareError> {
            Ok(())
        }

        fn configure_certificate(
            &self,
            _zone_id: &str,
            _domain: &str,
            _api_token: &str,
        ) -> Result<(), CloudflareError> {
            if self.cert_success {
                Ok(())
            } else {
                Err(CloudflareError::CertificateFailed(
                    "Certificate configuration failed".to_string(),
                ))
            }
        }

        fn check_ns_switched(
            &self,
            _domain: &str,
            _expected_ns: &[String],
        ) -> Result<bool, CloudflareError> {
            Ok(self.ns_switched)
        }
    }

    #[test]
    fn test_add_domain_success_with_ns_switched() {
        let mock_client = Box::new(MockHttpClient {
            create_zone_success: true,
            zone_exists: false,
            dns_success: true,
            cert_success: true,
            ns_switched: true,
        });
        let mut plugin = CloudflarePlugin::with_client(mock_client);

        let result = plugin.add_domain("example.com", "fake_token");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), DnsAndCertStatus::Success);

        // Verify state was stored
        assert!(plugin.get_zone_info("example.com").is_some());
    }

    #[test]
    fn test_add_domain_ns_not_switched() {
        let mock_client = Box::new(MockHttpClient {
            create_zone_success: true,
            zone_exists: false,
            dns_success: true,
            cert_success: true,
            ns_switched: false,
        });
        let mut plugin = CloudflarePlugin::with_client(mock_client);

        let result = plugin.add_domain("example.com", "fake_token");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), DnsAndCertStatus::NsNotSwitched);
    }

    #[test]
    fn test_add_domain_dns_failed() {
        let mock_client = Box::new(MockHttpClient {
            create_zone_success: true,
            zone_exists: false,
            dns_success: false,
            cert_success: true,
            ns_switched: false,
        });
        let mut plugin = CloudflarePlugin::with_client(mock_client);

        let result = plugin.add_domain("example.com", "fake_token");
        assert!(result.is_err());
    }

    #[test]
    fn test_add_domain_cert_failed() {
        let mock_client = Box::new(MockHttpClient {
            create_zone_success: true,
            zone_exists: false,
            dns_success: true,
            cert_success: false,
            ns_switched: false,
        });
        let mut plugin = CloudflarePlugin::with_client(mock_client);

        let result = plugin.add_domain("example.com", "fake_token");
        assert!(result.is_err());
    }

    #[test]
    fn test_add_domain_zone_exists() {
        let mock_client = Box::new(MockHttpClient {
            create_zone_success: false,
            zone_exists: true,
            dns_success: true,
            cert_success: true,
            ns_switched: true,
        });
        let mut plugin = CloudflarePlugin::with_client(mock_client);

        let result = plugin.add_domain("example.com", "fake_token");
        assert!(result.is_ok());
    }

    #[test]
    fn test_delete_domain() {
        let mock_client = Box::new(MockHttpClient {
            create_zone_success: true,
            zone_exists: false,
            dns_success: true,
            cert_success: true,
            ns_switched: true,
        });
        let mut plugin = CloudflarePlugin::with_client(mock_client);

        // Add first
        plugin.add_domain("example.com", "fake_token").unwrap();
        assert!(plugin.get_zone_info("example.com").is_some());

        // Delete
        let result = plugin.delete_domain("example.com", "fake_token");
        assert!(result.is_ok());
        assert!(plugin.get_zone_info("example.com").is_none());
    }

    #[test]
    fn test_get_status() {
        let mock_client = Box::new(MockHttpClient {
            create_zone_success: true,
            zone_exists: false,
            dns_success: true,
            cert_success: true,
            ns_switched: true,
        });
        let mut plugin = CloudflarePlugin::with_client(mock_client);

        plugin.add_domain("example.com", "fake_token").unwrap();
        let status = plugin.get_status("example.com");
        assert_eq!(status, Some(DnsAndCertStatus::Success));
    }
}
