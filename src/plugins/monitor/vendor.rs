use std::collections::HashMap;

/// Result of checking a single province
#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)] // Used in tests
pub enum ProvinceResult {
    /// Province is accessible (most nodes succeeded and resolved to Cloudflare)
    Available,
    /// More than half of nodes in this province failed to open
    Unavailable { failed_ratio: f64 },
    /// Resolved to non-Cloudflare address
    ResolvedToNonCloudflare { ip: String },
}

/// Trait for monitor vendor implementations
/// Allows swapping between real API and mock for testing
#[allow(dead_code)] // Public API trait
pub trait MonitorVendor: Send {
    /// Check a root domain across all provinces
    /// Returns province -> result mapping
    fn check_domain(&self, root_domain: &str) -> HashMap<String, ProvinceResult>;
}

/// Boce.com vendor implementation
/// Uses official Boce API for HTTP, pollution, and hijack detection
/// Credentials read from environment variables (not stored in repo)
pub struct BoceVendor {
    // Future: api_key from env var
    // For now, placeholder
}

impl BoceVendor {
    pub fn new() -> Self {
        Self {}
    }
}

impl MonitorVendor for BoceVendor {
    fn check_domain(&self, _root_domain: &str) -> HashMap<String, ProvinceResult> {
        // TODO: Implement real Boce API calls
        // 1. Create HTTP check task (api.boce.com/v3/task/create/curl)
        // 2. Poll for results (api.boce.com/v3/task/curl/:id)
        // 3. Create pollution check (api.boce.com/v3/task/create/pollute)
        // 4. Create hijack check task (api.boce.com/v3/task/create/hijack)
        // 5. Aggregate results by province
        // 6. Calculate failed_ratio per province
        //
        // For now, return empty to pass compilation
        HashMap::new()
    }
}

/// Mock vendor for testing
/// Pre-configured results without making real API calls
#[cfg(test)]
pub struct MockVendor {
    results: HashMap<String, HashMap<String, ProvinceResult>>,
}

#[cfg(test)]
impl MockVendor {
    pub fn new() -> Self {
        Self {
            results: HashMap::new(),
        }
    }

    pub fn set_result(&mut self, domain: &str, provinces: HashMap<String, ProvinceResult>) {
        self.results.insert(domain.to_string(), provinces);
    }
}

#[cfg(test)]
impl MonitorVendor for MockVendor {
    fn check_domain(&self, root_domain: &str) -> HashMap<String, ProvinceResult> {
        self.results
            .get(root_domain)
            .cloned()
            .unwrap_or_else(HashMap::new)
    }
}
