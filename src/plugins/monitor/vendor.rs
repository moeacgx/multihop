use crate::plugins::monitor::types::ProvinceResult;
use reqwest::blocking::Client;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

/// Single node check result (internal to vendor)
#[derive(Debug, Clone, PartialEq)]
struct NodeResult {
    /// Whether the node successfully opened the domain
    is_open: bool,
    /// Resolved IP address (if available)
    resolved_ip: Option<String>,
}

/// Error returned when vendor check fails
#[derive(Debug, Clone, PartialEq)]
pub enum VendorError {
    /// API key not found in environment
    MissingApiKey,
    /// Network or API error
    ApiError(String),
    /// Timeout waiting for results
    Timeout,
    /// No data returned
    NoData,
}

/// Result type for vendor operations
pub type VendorResult<T> = Result<T, VendorError>;

/// Trait for monitor vendor implementations
/// Allows swapping between real API and mock for testing
#[allow(dead_code)] // Public API trait
pub trait MonitorVendor: Send {
    /// Check a root domain across all provinces
    /// Returns Ok(province -> result mapping) or Err on failure
    /// Caller should log errors and not update domain status on error
    fn check_domain(&self, root_domain: &str) -> VendorResult<HashMap<String, ProvinceResult>>;
}

// Boce API response structures
#[derive(Debug, Deserialize)]
struct BoceCreateResponse {
    error_code: i32,
    error: String,
    data: Option<BoceCreateData>,
}

#[derive(Debug, Deserialize)]
struct BoceCreateData {
    id: String,
}

#[derive(Debug, Deserialize)]
struct BoceCurlResultResponse {
    error_code: i32,
    error: String,
    done: Option<bool>,
    list: Option<Vec<BoceCurlNodeResult>>,
}

#[derive(Debug, Deserialize)]
struct BoceCurlNodeResult {
    node_name: String,
    remote_ip: Option<String>,
    error_code: i32,
}

#[derive(Debug, Deserialize)]
struct BocePolluteResponse {
    error_code: i32,
    error: String,
    data: Option<HashMap<String, i32>>,
}

#[derive(Debug, Deserialize)]
struct BoceHijackResultResponse {
    error_code: i32,
    error: String,
    done: Option<bool>,
    list: Option<Vec<BoceHijackNodeResult>>,
}

#[derive(Debug, Deserialize)]
struct BoceHijackNodeResult {
    node_name: String,
    hijack: bool,
    remote_ip: Option<String>,
    report_source: Option<String>,
}

/// Boce.com vendor implementation
/// Uses official Boce API for HTTP, pollution, and hijack detection
/// Credentials read from BOCE_API_KEY environment variable
///
/// API Documentation:
/// - HTTP check: https://www.boce.com/document/api/137/12 (create), https://www.boce.com/document/api/137/42 (result)
/// - Pollution check: https://www.boce.com/document/api/144/134
/// - Hijack check: https://www.boce.com/document/api/142/135 (create), https://www.boce.com/document/api/142/143 (result)
/// - Node list: https://www.boce.com/document/api/70/72
pub struct BoceVendor {
    /// Built on first use, so creating the vendor and dropping it need no HTTP runtime
    client: OnceLock<Client>,
    /// Read on every call, so a key saved in the admin takes effect without a restart
    api_key: KeySource,
    #[cfg(test)]
    base_url: String,
}

/// Where the vendor gets its key from, asked at every call
pub type KeySource = Arc<dyn Fn() -> Option<String> + Send + Sync>;

impl BoceVendor {
    /// The key comes from `key_source` (admin settings first, then BOCE_API_KEY)
    pub fn new(key_source: KeySource) -> Self {
        Self {
            client: OnceLock::new(),
            api_key: key_source,
            #[cfg(test)]
            base_url: "https://api.boce.com".to_string(),
        }
    }

    fn client(&self) -> &Client {
        self.client.get_or_init(Client::new)
    }

    fn get_api_key(&self) -> VendorResult<String> {
        (self.api_key)().ok_or(VendorError::MissingApiKey)
    }

    #[cfg(test)]
    fn base_url(&self) -> &str {
        &self.base_url
    }

    #[cfg(not(test))]
    fn base_url(&self) -> &str {
        "https://api.boce.com"
    }

    /// Create HTTP check task
    /// Returns task ID on success
    fn create_http_task(&self, domain: &str) -> VendorResult<String> {
        let api_key = self.get_api_key()?;
        let url = format!(
            "{}/v3/task/create/curl?key={}&host=http://{}",
            self.base_url(),
            api_key,
            domain
        );

        let response = self
            .client()
            .get(&url)
            .timeout(Duration::from_secs(30))
            .send()
            .map_err(|e| VendorError::ApiError(e.without_url().to_string()))?
            .json::<BoceCreateResponse>()
            .map_err(|e| VendorError::ApiError(e.without_url().to_string()))?;

        if response.error_code != 0 {
            return Err(VendorError::ApiError(response.error));
        }

        response.data.map(|d| d.id).ok_or(VendorError::NoData)
    }

    /// Poll HTTP check result
    /// Returns node results grouped by province
    fn poll_http_result(&self, task_id: &str) -> VendorResult<Vec<BoceCurlNodeResult>> {
        let api_key = self.get_api_key()?;
        let url = format!(
            "{}/v3/task/curl/{}?key={}",
            self.base_url(),
            task_id,
            api_key
        );

        // Poll up to 12 times (2 minutes total)
        for _ in 0..12 {
            let response = self
                .client()
                .get(&url)
                .timeout(Duration::from_secs(30))
                .send()
                .map_err(|e| VendorError::ApiError(e.without_url().to_string()))?
                .json::<BoceCurlResultResponse>()
                .map_err(|e| VendorError::ApiError(e.without_url().to_string()))?;

            if response.error_code != 0 {
                return Err(VendorError::ApiError(response.error));
            }

            if response.done == Some(true) {
                return response.list.ok_or(VendorError::NoData);
            }

            thread::sleep(Duration::from_secs(10));
        }

        Err(VendorError::Timeout)
    }

    /// Check pollution (synchronous API)
    fn check_pollution(&self, domain: &str) -> VendorResult<bool> {
        let api_key = self.get_api_key()?;
        let url = format!(
            "{}/v3/task/create/pollute?key={}&host={}",
            self.base_url(),
            api_key,
            domain
        );

        let response = self
            .client()
            .get(&url)
            .timeout(Duration::from_secs(30))
            .send()
            .map_err(|e| VendorError::ApiError(e.without_url().to_string()))?
            .json::<BocePolluteResponse>()
            .map_err(|e| VendorError::ApiError(e.without_url().to_string()))?;

        if response.error_code != 0 {
            return Err(VendorError::ApiError(response.error));
        }

        // -1 = not registered, 0 = normal, 1 = polluted
        let is_polluted = response
            .data
            .and_then(|data| data.get(domain).copied())
            .map(|status| status == 1)
            .unwrap_or(false);

        Ok(is_polluted)
    }

    /// Create hijack check task
    fn create_hijack_task(&self, domain: &str) -> VendorResult<String> {
        let api_key = self.get_api_key()?;
        let url = format!(
            "{}/v3/task/create/hijack?key={}&host=http://{}",
            self.base_url(),
            api_key,
            domain
        );

        let response = self
            .client()
            .get(&url)
            .timeout(Duration::from_secs(30))
            .send()
            .map_err(|e| VendorError::ApiError(e.without_url().to_string()))?
            .json::<BoceCreateResponse>()
            .map_err(|e| VendorError::ApiError(e.without_url().to_string()))?;

        if response.error_code != 0 {
            return Err(VendorError::ApiError(response.error));
        }

        response.data.map(|d| d.id).ok_or(VendorError::NoData)
    }

    /// Poll hijack check result
    fn poll_hijack_result(&self, task_id: &str) -> VendorResult<Vec<BoceHijackNodeResult>> {
        let api_key = self.get_api_key()?;
        let url = format!(
            "{}/v3/task/hijack/{}?key={}",
            self.base_url(),
            task_id,
            api_key
        );

        // Poll up to 24 times (2 minutes total, every 5 seconds)
        for _ in 0..24 {
            let response = self
                .client()
                .get(&url)
                .timeout(Duration::from_secs(30))
                .send()
                .map_err(|e| VendorError::ApiError(e.without_url().to_string()))?
                .json::<BoceHijackResultResponse>()
                .map_err(|e| VendorError::ApiError(e.without_url().to_string()))?;

            if response.error_code != 0 {
                return Err(VendorError::ApiError(response.error));
            }

            if response.done == Some(true) {
                return response.list.ok_or(VendorError::NoData);
            }

            thread::sleep(Duration::from_secs(5));
        }

        Err(VendorError::Timeout)
    }

    /// Extract province name from node_name (e.g., "河北电信" -> "河北")
    fn extract_province(node_name: &str) -> String {
        // node_name format is usually "省份 + 运营商" like "河北电信"
        // Strip common ISP suffixes
        node_name
            .trim_end_matches("电信")
            .trim_end_matches("联通")
            .trim_end_matches("移动")
            .trim_end_matches("铁通")
            .to_string()
    }
}

impl MonitorVendor for BoceVendor {
    fn check_domain(&self, root_domain: &str) -> VendorResult<HashMap<String, ProvinceResult>> {
        // 1. Create and poll HTTP check
        let http_task_id = self.create_http_task(root_domain)?;
        let http_results = self.poll_http_result(&http_task_id)?;

        // 2. Check pollution
        let is_polluted = self.check_pollution(root_domain)?;

        // 3. Create and poll hijack check
        let hijack_task_id = self.create_hijack_task(root_domain)?;
        let hijack_results = self.poll_hijack_result(&hijack_task_id)?;

        // 4. Aggregate nodes by province
        let mut provinces: HashMap<String, Vec<NodeResult>> = HashMap::new();

        // Merge HTTP and hijack results by node_name
        let mut hijack_map: HashMap<String, &BoceHijackNodeResult> = hijack_results
            .iter()
            .map(|r| (r.node_name.clone(), r))
            .collect();

        for http_node in &http_results {
            let province = Self::extract_province(&http_node.node_name);
            let hijack_node = hijack_map.remove(&http_node.node_name);

            // Determine if node is open
            // Open = HTTP success (error_code == 0) AND not hijacked AND not polluted
            let is_open = http_node.error_code == 0
                && !is_polluted
                && hijack_node
                    .map(|h| {
                        // Only use hijack result if report_source is not empty
                        h.report_source.is_some() && !h.hijack
                    })
                    .unwrap_or(true); // If no hijack data, assume not hijacked

            provinces.entry(province).or_default().push(NodeResult {
                is_open,
                resolved_ip: http_node.remote_ip.clone(),
            });
        }

        // Handle remaining hijack results not in HTTP
        for (node_name, hijack_node) in hijack_map {
            let province = Self::extract_province(&node_name);
            let is_open = !is_polluted
                && hijack_node
                    .report_source
                    .as_ref()
                    .map(|s| !s.is_empty() && !hijack_node.hijack)
                    .unwrap_or(false);

            provinces.entry(province).or_default().push(NodeResult {
                is_open,
                resolved_ip: hijack_node.remote_ip.clone(),
            });
        }

        // Convert nodes to ProvinceResult enums
        let result: HashMap<String, ProvinceResult> = provinces
            .into_iter()
            .map(|(province, nodes)| {
                let province_result = Self::aggregate_province_nodes(&nodes);
                (province, province_result)
            })
            .collect();

        if result.is_empty() {
            return Err(VendorError::NoData);
        }

        Ok(result)
    }
}

impl BoceVendor {
    /// Aggregate node results into a single ProvinceResult
    /// - If more than half nodes are down, mark as Unavailable
    /// - Otherwise, if any node resolved to non-Cloudflare IP, mark as ResolvedToNonCloudflare
    /// - Otherwise mark as Available
    fn aggregate_province_nodes(nodes: &[NodeResult]) -> ProvinceResult {
        use crate::plugins::monitor::cloudflare_ranges::is_cloudflare_ip;

        if nodes.is_empty() {
            return ProvinceResult::Available;
        }

        // Count failed nodes (not open)
        let failed_count = nodes.iter().filter(|n| !n.is_open).count();
        let failed_ratio = failed_count as f64 / nodes.len() as f64;

        // If more than half failed, mark as unavailable
        if failed_ratio > 0.5 {
            return ProvinceResult::Unavailable { failed_ratio };
        }

        // Check if any node resolved to non-Cloudflare IP
        for node in nodes {
            if let Some(ip) = &node.resolved_ip {
                if !is_cloudflare_ip(ip) {
                    return ProvinceResult::ResolvedToNonCloudflare { ip: ip.clone() };
                }
            }
        }

        ProvinceResult::Available
    }
}

/// Mock vendor for testing
/// Pre-configured results without making real API calls
#[cfg(test)]
pub struct MockVendor {
    results: HashMap<String, VendorResult<HashMap<String, ProvinceResult>>>,
}

#[cfg(test)]
impl MockVendor {
    pub fn new() -> Self {
        Self {
            results: HashMap::new(),
        }
    }

    pub fn set_result(
        &mut self,
        domain: &str,
        result: VendorResult<HashMap<String, ProvinceResult>>,
    ) {
        self.results.insert(domain.to_string(), result);
    }
}

#[cfg(test)]
impl MonitorVendor for MockVendor {
    fn check_domain(&self, root_domain: &str) -> VendorResult<HashMap<String, ProvinceResult>> {
        self.results
            .get(root_domain)
            .cloned()
            .unwrap_or(Err(VendorError::NoData))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_api_error_does_not_leak_key_in_url() {
        // Construct a vendor with a fake API key and a base URL pointing to
        // a non-existent local port. This will cause reqwest to fail with
        // a connection error that would normally contain the full URL.
        let vendor = BoceVendor {
            client: OnceLock::new(),
            api_key: Arc::new(|| Some("SECRET_KEY_12345".to_string())),
            base_url: "http://127.0.0.1:1".to_string(),
        };

        // Try to create an HTTP task. This will fail to connect to the
        // non-existent local port and generate a reqwest error.
        let result = vendor.create_http_task("example.com");

        // The error should not contain the secret key
        assert!(result.is_err());
        let error_message = format!("{:?}", result.unwrap_err());
        assert!(
            !error_message.contains("SECRET_KEY_12345"),
            "Error message should not contain API key: {}",
            error_message
        );
        // But it should still contain some useful error information
        assert!(
            !error_message.is_empty(),
            "Error message should not be empty"
        );
    }
}
