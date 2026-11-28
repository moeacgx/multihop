mod core;
mod plugins;
mod storage;

fn main() {
    println!("Multihop core skeleton");

    // Initialize plugin host
    let plugin_host = plugins::PluginHost::new();

    // Initialize core
    let _core = core::Core::new(plugin_host);

    println!("Core initialized with plugin host");
}

#[cfg(test)]
mod tests {
    use super::*;
    use plugins::DomainColor;
    use storage::{ExitMode, PageOverride, RootDomainRecord, UrlRecord};

    #[test]
    fn test_core_initialization() {
        let plugin_host = plugins::PluginHost::new();
        let _core = core::Core::new(plugin_host);
    }

    #[test]
    fn test_plugin_host_initialization() {
        let _plugin_host = plugins::PluginHost::new();
    }

    #[test]
    fn test_domain_status_stored_in_core() {
        let plugin_host = plugins::PluginHost::new();
        let mut core = core::Core::new(plugin_host);

        // Add a domain to storage first
        let domain = RootDomainRecord {
            root_domain: "example.com".to_string(),
            pool: "entry".to_string(),
            prefix: Some("test".to_string()),
            note: None,
            color: None,
            reason: None,
            pooled: false,
        };
        core.storage_mut().add_domain(domain).unwrap();

        // Simulate monitor plugin reporting through core
        core.handle_domain_status_report(
            "example.com".to_string(),
            DomainColor::Yellow,
            "High latency".to_string(),
        )
        .unwrap();

        // Core reads color from storage
        let color = core.get_domain_color("example.com");
        assert_eq!(color, Some(DomainColor::Yellow));

        // Retrieve full record
        let record = core.storage().get_domain("example.com").unwrap();
        assert_eq!(record.color, Some(DomainColor::Yellow));
        assert_eq!(record.reason, Some("High latency".to_string()));
    }

    #[test]
    fn test_domain_color_not_reported() {
        let plugin_host = plugins::PluginHost::new();
        let mut core = core::Core::new(plugin_host);

        // Add domain without color report
        let domain = RootDomainRecord {
            root_domain: "unreported.com".to_string(),
            pool: "entry".to_string(),
            prefix: Some("test".to_string()),
            note: None,
            color: None,
            reason: None,
            pooled: false,
        };
        core.storage_mut().add_domain(domain).unwrap();

        // No report means None, not Normal
        let color = core.get_domain_color("unreported.com");
        assert!(color.is_none());
    }

    #[test]
    fn test_storage_domain_operations() {
        use storage::Storage;

        let mut storage = Storage::in_memory().unwrap();

        // Add entry domain
        let entry_domain = RootDomainRecord {
            root_domain: "entry.example.com".to_string(),
            pool: "entry".to_string(),
            prefix: Some("short".to_string()),
            note: Some("Test entry".to_string()),
            color: None,
            reason: None,
            pooled: false,
        };
        storage.add_domain(entry_domain.clone()).unwrap();

        // Retrieve and verify
        let retrieved = storage.get_domain("entry.example.com").unwrap();
        assert_eq!(retrieved.root_domain, "entry.example.com");
        assert_eq!(retrieved.pool, "entry");
        assert_eq!(retrieved.prefix, Some("short".to_string()));
        assert_eq!(retrieved.pooled, false);

        // Add transit domain (no prefix)
        let transit_domain = RootDomainRecord {
            root_domain: "transit.example.com".to_string(),
            pool: "transit".to_string(),
            prefix: None,
            note: None,
            color: Some(DomainColor::Normal),
            reason: Some("All good".to_string()),
            pooled: true,
        };
        storage.add_domain(transit_domain).unwrap();

        // List by pool
        let entry_domains = storage.list_domains_by_pool("entry").unwrap();
        assert_eq!(entry_domains.len(), 1);
        let transit_domains = storage.list_domains_by_pool("transit").unwrap();
        assert_eq!(transit_domains.len(), 1);

        // Cannot add same domain to different pool
        let duplicate = RootDomainRecord {
            root_domain: "entry.example.com".to_string(),
            pool: "transit".to_string(),
            prefix: None,
            note: None,
            color: None,
            reason: None,
            pooled: false,
        };
        let result = storage.add_domain(duplicate);
        assert!(result.is_err());

        // Batch delete
        let deleted = storage
            .delete_domains(&["entry.example.com".to_string()])
            .unwrap();
        assert_eq!(deleted, 1);

        // Verify deleted
        let result = storage.get_domain("entry.example.com");
        assert!(result.is_err());
    }

    #[test]
    fn test_storage_url_operations() {
        use storage::Storage;

        let mut storage = Storage::in_memory().unwrap();

        // Create URL with defaults
        let url = UrlRecord {
            id: None,
            name: "Test Site".to_string(),
            link: "https://example.com".to_string(),
            note: Some("A test URL".to_string()),
            entry_domain: "entry.example.com".to_string(),
            transit_layers: 2,
            exit_mode: ExitMode::DirectJump,
            transit_page_override: PageOverride::FollowGlobal,
            exit_page_override: PageOverride::FollowGlobal,
        };

        let url_id = storage.create_url(url).unwrap();
        assert!(url_id > 0);

        // Retrieve
        let retrieved = storage.get_url(url_id).unwrap();
        assert_eq!(retrieved.name, "Test Site");
        assert_eq!(retrieved.transit_layers, 2);
        assert_eq!(retrieved.exit_mode, ExitMode::DirectJump);
        assert_eq!(retrieved.transit_page_override, PageOverride::FollowGlobal);

        // List all
        let urls = storage.list_urls().unwrap();
        assert_eq!(urls.len(), 1);

        // Delete
        storage.delete_url(url_id).unwrap();
        let result = storage.get_url(url_id);
        assert!(result.is_err());
    }

    #[test]
    fn test_storage_category_operations() {
        use storage::Storage;

        let mut storage = Storage::in_memory().unwrap();

        // Create URL
        let url = UrlRecord {
            id: None,
            name: "Test Site".to_string(),
            link: "https://example.com".to_string(),
            note: None,
            entry_domain: "entry.example.com".to_string(),
            transit_layers: 0,
            exit_mode: ExitMode::Nested,
            transit_page_override: PageOverride::ForceOn,
            exit_page_override: PageOverride::ForceOff,
        };
        let url_id = storage.create_url(url).unwrap();

        // Create categories
        let cat1_id = storage
            .create_category("Tech".to_string(), Some("Technology sites".to_string()))
            .unwrap();
        let cat2_id = storage.create_category("News".to_string(), None).unwrap();

        // Add URL to both categories (many-to-many)
        storage.add_url_to_category(url_id, cat1_id).unwrap();
        storage.add_url_to_category(url_id, cat2_id).unwrap();

        // Get categories for URL
        let categories = storage.get_url_categories(url_id).unwrap();
        assert_eq!(categories.len(), 2);

        // Get URLs in category
        let urls_in_tech = storage.get_category_urls(cat1_id).unwrap();
        assert_eq!(urls_in_tech.len(), 1);
        assert_eq!(urls_in_tech[0].name, "Test Site");

        // Remove from one category
        storage.remove_url_from_category(url_id, cat1_id).unwrap();
        let categories_after = storage.get_url_categories(url_id).unwrap();
        assert_eq!(categories_after.len(), 1);
        assert_eq!(categories_after[0].name, "News");
    }

    #[test]
    fn test_storage_switches() {
        use storage::{Storage, SwitchesRecord};

        let mut storage = Storage::in_memory().unwrap();

        // Check defaults
        let switches = storage.get_switches().unwrap();
        assert_eq!(switches.dispatch, false);
        assert_eq!(switches.transit_page, true);
        assert_eq!(switches.exit_page, true);

        // Update
        let new_switches = SwitchesRecord {
            dispatch: true,
            transit_page: false,
            exit_page: true,
        };
        storage.update_switches(new_switches).unwrap();

        // Verify
        let updated = storage.get_switches().unwrap();
        assert_eq!(updated.dispatch, true);
        assert_eq!(updated.transit_page, false);
        assert_eq!(updated.exit_page, true);
    }

    #[test]
    fn test_domain_pooled_state() {
        use storage::Storage;

        let mut storage = Storage::in_memory().unwrap();

        // Domain not yet pooled
        let domain = RootDomainRecord {
            root_domain: "pending.example.com".to_string(),
            pool: "entry".to_string(),
            prefix: Some("wait".to_string()),
            note: None,
            color: None,
            reason: None,
            pooled: false,
        };
        storage.add_domain(domain).unwrap();

        let retrieved = storage.get_domain("pending.example.com").unwrap();
        assert_eq!(retrieved.pooled, false);

        // Update to pooled (this will be done by Cloudflare plugin in issue #7)
        let pooled_domain = RootDomainRecord {
            root_domain: "pending.example.com".to_string(),
            pool: "entry".to_string(),
            prefix: Some("wait".to_string()),
            note: None,
            color: None,
            reason: None,
            pooled: true,
        };
        storage.add_domain(pooled_domain).unwrap();

        let updated = storage.get_domain("pending.example.com").unwrap();
        assert_eq!(updated.pooled, true);
    }

    #[test]
    fn test_delete_domain_does_not_affect_existing_hostnames() {
        use storage::Storage;

        let mut storage = Storage::in_memory().unwrap();

        // This test documents that domain deletion only removes pool records
        // It does not modify existing hostnames or issued short links
        // (Those are managed by other parts of the system)

        let domain = RootDomainRecord {
            root_domain: "temp.example.com".to_string(),
            pool: "entry".to_string(),
            prefix: Some("tmp".to_string()),
            note: None,
            color: None,
            reason: None,
            pooled: true,
        };
        storage.add_domain(domain).unwrap();

        // Delete domain
        let deleted = storage
            .delete_domains(&["temp.example.com".to_string()])
            .unwrap();
        assert_eq!(deleted, 1);

        // Domain gone from pool
        let result = storage.get_domain("temp.example.com");
        assert!(result.is_err());

        // Note: This test doesn't verify that existing hostnames/links are preserved
        // because those data structures don't exist yet. Future issues will add them.
    }
}
