/// Domain pool holds domain records
/// A root domain record only appears in one pool
pub struct DomainPool {
    // Implementation deferred to future PRs
}

impl DomainPool {
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for DomainPool {
    fn default() -> Self {
        Self::new()
    }
}
