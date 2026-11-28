mod admin;
mod core;
mod page;
mod plugins;
mod storage;

use std::env;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;

#[tokio::main]
async fn main() {
    // Initialize tracing
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();

    tracing::info!("Starting Multihop");

    // Get storage path from environment or use default
    let storage_path = env::var("MULTIHOP_DB_PATH")
        .ok()
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let mut path = env::current_dir().expect("Failed to get current directory");
            path.push("multihop.db");
            path
        });

    tracing::info!("Using database: {}", storage_path.display());

    // Initialize storage
    let storage = storage::Storage::open(&storage_path).expect("Failed to initialize storage");

    // Initialize plugin host
    let plugin_host = plugins::PluginHost::new();

    // Initialize core with file-based storage
    let _core = core::Core::with_storage(storage, plugin_host);

    tracing::info!("Core initialized with persistent storage");

    // Initialize admin credentials from environment
    let admin_username = env::var("ADMIN_USERNAME").unwrap_or_else(|_| "admin".to_string());
    let admin_password = env::var("ADMIN_PASSWORD").expect(
        "ADMIN_PASSWORD environment variable is required. Set it to configure admin access.",
    );

    let credentials = admin::Credentials::from_password(admin_username.clone(), &admin_password)
        .expect("Failed to hash admin password");

    let auth = admin::AdminAuth::new(Some(credentials));

    tracing::info!("Admin user configured: {}", admin_username);

    // Reopen storage for admin interface
    let admin_storage =
        storage::Storage::open(&storage_path).expect("Failed to open storage for admin");

    // Create app state
    let app_state = admin::handlers::AppState {
        storage: Arc::new(Mutex::new(admin_storage)),
        auth,
    };

    // Create router
    let app = admin::create_admin_router(app_state);

    // Get admin port from environment or use default
    let admin_port = env::var("ADMIN_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(3000);

    let addr = SocketAddr::from(([127, 0, 0, 1], admin_port));
    tracing::info!("Admin interface listening on http://{}", addr);

    // Start server
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Failed to bind admin server");

    axum::serve(listener, app)
        .await
        .expect("Failed to start admin server");
}

#[cfg(test)]
mod tests {
    use super::*;
    use plugins::DomainColor;
    use storage::{DomainPool, ExitMode, PageOverride, RootDomainRecord, UrlRecord};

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
            pool: DomainPool::Entry,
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
            pool: DomainPool::Entry,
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
            pool: DomainPool::Entry,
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
        assert_eq!(retrieved.pool, DomainPool::Entry);
        assert_eq!(retrieved.prefix, Some("short".to_string()));
        assert_eq!(retrieved.pooled, false);

        // Add transit domain (no prefix)
        let transit_domain = RootDomainRecord {
            root_domain: "transit.example.com".to_string(),
            pool: DomainPool::Transit,
            prefix: None,
            note: None,
            color: Some(DomainColor::Normal),
            reason: Some("All good".to_string()),
            pooled: true,
        };
        storage.add_domain(transit_domain).unwrap();

        // List by pool
        let entry_domains = storage.list_domains_by_pool(DomainPool::Entry).unwrap();
        assert_eq!(entry_domains.len(), 1);
        let transit_domains = storage.list_domains_by_pool(DomainPool::Transit).unwrap();
        assert_eq!(transit_domains.len(), 1);

        // Cannot add same domain to different pool
        let duplicate = RootDomainRecord {
            root_domain: "entry.example.com".to_string(),
            pool: DomainPool::Transit,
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
    fn test_entry_prefix_immutable() {
        use storage::Storage;

        let mut storage = Storage::in_memory().unwrap();

        // Add entry domain with prefix
        let domain = RootDomainRecord {
            root_domain: "immutable.example.com".to_string(),
            pool: DomainPool::Entry,
            prefix: Some("original".to_string()),
            note: None,
            color: None,
            reason: None,
            pooled: false,
        };
        storage.add_domain(domain).unwrap();

        // Try to add again with different prefix - should fail
        let updated = RootDomainRecord {
            root_domain: "immutable.example.com".to_string(),
            pool: DomainPool::Entry,
            prefix: Some("changed".to_string()),
            note: Some("Updated note".to_string()),
            color: None,
            reason: None,
            pooled: true,
        };
        let result = storage.add_domain(updated);
        assert!(result.is_err());

        // Prefix should remain unchanged
        let retrieved = storage.get_domain("immutable.example.com").unwrap();
        assert_eq!(retrieved.prefix, Some("original".to_string()));
    }

    #[test]
    fn test_batch_add_domains() {
        use storage::Storage;

        let mut storage = Storage::in_memory().unwrap();

        let domains = vec![
            RootDomainRecord {
                root_domain: "batch1.example.com".to_string(),
                pool: DomainPool::Entry,
                prefix: Some("b1".to_string()),
                note: None,
                color: None,
                reason: None,
                pooled: false,
            },
            RootDomainRecord {
                root_domain: "batch2.example.com".to_string(),
                pool: DomainPool::Transit,
                prefix: None,
                note: None,
                color: None,
                reason: None,
                pooled: true,
            },
            RootDomainRecord {
                root_domain: "batch1.example.com".to_string(), // Duplicate
                pool: DomainPool::Entry,
                prefix: Some("different".to_string()),
                note: None,
                color: None,
                reason: None,
                pooled: false,
            },
        ];

        let results = storage.add_domains_batch(domains);
        assert_eq!(results.len(), 3);
        assert!(results[0].is_ok()); // First one succeeds
        assert!(results[1].is_ok()); // Second one succeeds
        assert!(results[2].is_err()); // Duplicate fails

        // Verify only two were added
        let entry_domains = storage.list_domains_by_pool(DomainPool::Entry).unwrap();
        assert_eq!(entry_domains.len(), 1);
        let transit_domains = storage.list_domains_by_pool(DomainPool::Transit).unwrap();
        assert_eq!(transit_domains.len(), 1);
    }

    #[test]
    fn test_batch_delete_domains() {
        use storage::Storage;

        let mut storage = Storage::in_memory().unwrap();

        // Add some domains
        for i in 1..=5 {
            storage
                .add_domain(RootDomainRecord {
                    root_domain: format!("del{}.example.com", i),
                    pool: DomainPool::Entry,
                    prefix: Some(format!("d{}", i)),
                    note: None,
                    color: None,
                    reason: None,
                    pooled: false,
                })
                .unwrap();
        }

        // Batch delete with one non-existent
        let to_delete = vec![
            "del1.example.com".to_string(),
            "del2.example.com".to_string(),
            "nonexistent.example.com".to_string(),
        ];

        let results = storage.delete_domains_batch(to_delete);
        assert_eq!(results.len(), 3);
        assert!(results[0].is_ok());
        assert!(results[1].is_ok());
        assert!(results[2].is_err()); // Non-existent fails

        // Verify 2 were deleted, 3 remain
        let remaining = storage.list_domains_by_pool(DomainPool::Entry).unwrap();
        assert_eq!(remaining.len(), 3);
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
    fn test_foreign_key_cascade_delete_url() {
        use storage::Storage;

        let mut storage = Storage::in_memory().unwrap();

        // Create URL and category
        let url_id = storage
            .create_url(UrlRecord {
                id: None,
                name: "Test".to_string(),
                link: "https://example.com".to_string(),
                note: None,
                entry_domain: "entry.example.com".to_string(),
                transit_layers: 2,
                exit_mode: ExitMode::default(),
                transit_page_override: PageOverride::default(),
                exit_page_override: PageOverride::default(),
            })
            .unwrap();

        let cat_id = storage.create_category("Test".to_string(), None).unwrap();

        // Associate them
        storage.add_url_to_category(url_id, cat_id).unwrap();

        // Delete URL should cascade delete association
        storage.delete_url(url_id).unwrap();

        // Category should still exist but have no URLs
        let urls = storage.get_category_urls(cat_id).unwrap();
        assert_eq!(urls.len(), 0);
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
            pool: DomainPool::Entry,
            prefix: Some("wait".to_string()),
            note: None,
            color: None,
            reason: None,
            pooled: false,
        };
        storage.add_domain(domain).unwrap();

        let retrieved = storage.get_domain("pending.example.com").unwrap();
        assert_eq!(retrieved.pooled, false);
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
            pool: DomainPool::Entry,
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

    #[test]
    fn test_persistent_storage() {
        use std::fs;
        use storage::Storage;

        // Create a temporary directory
        let temp_dir = std::env::temp_dir().join("multihop_test");
        fs::create_dir_all(&temp_dir).unwrap();
        let db_path = temp_dir.join("test_persistent.db");

        // Write to file storage
        {
            let mut storage = Storage::open(&db_path).unwrap();
            storage
                .add_domain(RootDomainRecord {
                    root_domain: "persistent.example.com".to_string(),
                    pool: DomainPool::Entry,
                    prefix: Some("persist".to_string()),
                    note: Some("Test persistence".to_string()),
                    color: None,
                    reason: None,
                    pooled: true,
                })
                .unwrap();
        }

        // Reopen and read back
        {
            let storage = Storage::open(&db_path).unwrap();
            let domain = storage.get_domain("persistent.example.com").unwrap();
            assert_eq!(domain.root_domain, "persistent.example.com");
            assert_eq!(domain.pool, DomainPool::Entry);
            assert_eq!(domain.prefix, Some("persist".to_string()));
            assert_eq!(domain.note, Some("Test persistence".to_string()));
            assert_eq!(domain.pooled, true);
        }

        // Cleanup
        fs::remove_file(&db_path).ok();
        fs::remove_dir(&temp_dir).ok();
    }
}

#[cfg(test)]
mod admin_integration_tests {
    use super::*;
    use crate::admin::{AdminAuth, Credentials};
    use crate::storage::Storage;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use std::sync::Arc;
    use tokio::sync::Mutex;
    use tower::ServiceExt;

    async fn create_test_app() -> axum::Router {
        let storage = Storage::in_memory().unwrap();
        let creds = Credentials::from_password("admin".to_string(), "testpass").unwrap();
        let auth = AdminAuth::new(Some(creds));

        let state = admin::handlers::AppState {
            storage: Arc::new(Mutex::new(storage)),
            auth,
        };

        admin::create_admin_router(state)
    }

    #[tokio::test]
    async fn test_admin_not_authenticated_cannot_access_dashboard() {
        let app = create_test_app().await;

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/admin/dashboard")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_admin_not_authenticated_cannot_add_domain() {
        let app = create_test_app().await;

        let body = serde_json::json!({
            "root_domain": "test.com",
            "pool": "entry",
            "prefix": "t",
            "note": null
        });

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/admin/api/domains")
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&body).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_admin_login_page_accessible() {
        let app = create_test_app().await;

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/admin/login")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plugins::DomainColor;
    use storage::{DomainPool, ExitMode, PageOverride, RootDomainRecord, UrlRecord};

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
            pool: DomainPool::Entry,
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
            pool: DomainPool::Entry,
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
            pool: DomainPool::Entry,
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
        assert_eq!(retrieved.pool, DomainPool::Entry);
        assert_eq!(retrieved.prefix, Some("short".to_string()));
        assert_eq!(retrieved.pooled, false);

        // Add transit domain (no prefix)
        let transit_domain = RootDomainRecord {
            root_domain: "transit.example.com".to_string(),
            pool: DomainPool::Transit,
            prefix: None,
            note: None,
            color: Some(DomainColor::Normal),
            reason: Some("All good".to_string()),
            pooled: true,
        };
        storage.add_domain(transit_domain).unwrap();

        // List by pool
        let entry_domains = storage.list_domains_by_pool(DomainPool::Entry).unwrap();
        assert_eq!(entry_domains.len(), 1);
        let transit_domains = storage.list_domains_by_pool(DomainPool::Transit).unwrap();
        assert_eq!(transit_domains.len(), 1);

        // Cannot add same domain to different pool
        let duplicate = RootDomainRecord {
            root_domain: "entry.example.com".to_string(),
            pool: DomainPool::Transit,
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
    fn test_entry_prefix_immutable() {
        use storage::Storage;

        let mut storage = Storage::in_memory().unwrap();

        // Add entry domain with prefix
        let domain = RootDomainRecord {
            root_domain: "immutable.example.com".to_string(),
            pool: DomainPool::Entry,
            prefix: Some("original".to_string()),
            note: None,
            color: None,
            reason: None,
            pooled: false,
        };
        storage.add_domain(domain).unwrap();

        // Try to add again with different prefix - should fail
        let updated = RootDomainRecord {
            root_domain: "immutable.example.com".to_string(),
            pool: DomainPool::Entry,
            prefix: Some("changed".to_string()),
            note: Some("Updated note".to_string()),
            color: None,
            reason: None,
            pooled: true,
        };
        let result = storage.add_domain(updated);
        assert!(result.is_err());

        // Prefix should remain unchanged
        let retrieved = storage.get_domain("immutable.example.com").unwrap();
        assert_eq!(retrieved.prefix, Some("original".to_string()));
    }

    #[test]
    fn test_batch_add_domains() {
        use storage::Storage;

        let mut storage = Storage::in_memory().unwrap();

        let domains = vec![
            RootDomainRecord {
                root_domain: "batch1.example.com".to_string(),
                pool: DomainPool::Entry,
                prefix: Some("b1".to_string()),
                note: None,
                color: None,
                reason: None,
                pooled: false,
            },
            RootDomainRecord {
                root_domain: "batch2.example.com".to_string(),
                pool: DomainPool::Transit,
                prefix: None,
                note: None,
                color: None,
                reason: None,
                pooled: true,
            },
            RootDomainRecord {
                root_domain: "batch1.example.com".to_string(), // Duplicate
                pool: DomainPool::Entry,
                prefix: Some("different".to_string()),
                note: None,
                color: None,
                reason: None,
                pooled: false,
            },
        ];

        let results = storage.add_domains_batch(domains);
        assert_eq!(results.len(), 3);
        assert!(results[0].is_ok()); // First one succeeds
        assert!(results[1].is_ok()); // Second one succeeds
        assert!(results[2].is_err()); // Duplicate fails

        // Verify only two were added
        let entry_domains = storage.list_domains_by_pool(DomainPool::Entry).unwrap();
        assert_eq!(entry_domains.len(), 1);
        let transit_domains = storage.list_domains_by_pool(DomainPool::Transit).unwrap();
        assert_eq!(transit_domains.len(), 1);
    }

    #[test]
    fn test_batch_delete_domains() {
        use storage::Storage;

        let mut storage = Storage::in_memory().unwrap();

        // Add some domains
        for i in 1..=5 {
            storage
                .add_domain(RootDomainRecord {
                    root_domain: format!("del{}.example.com", i),
                    pool: DomainPool::Entry,
                    prefix: Some(format!("d{}", i)),
                    note: None,
                    color: None,
                    reason: None,
                    pooled: false,
                })
                .unwrap();
        }

        // Batch delete with one non-existent
        let to_delete = vec![
            "del1.example.com".to_string(),
            "del2.example.com".to_string(),
            "nonexistent.example.com".to_string(),
        ];

        let results = storage.delete_domains_batch(to_delete);
        assert_eq!(results.len(), 3);
        assert!(results[0].is_ok());
        assert!(results[1].is_ok());
        assert!(results[2].is_err()); // Non-existent fails

        // Verify 2 were deleted, 3 remain
        let remaining = storage.list_domains_by_pool(DomainPool::Entry).unwrap();
        assert_eq!(remaining.len(), 3);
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
    fn test_foreign_key_cascade_delete_url() {
        use storage::Storage;

        let mut storage = Storage::in_memory().unwrap();

        // Create URL and category
        let url_id = storage
            .create_url(UrlRecord {
                id: None,
                name: "Test".to_string(),
                link: "https://example.com".to_string(),
                note: None,
                entry_domain: "entry.example.com".to_string(),
                transit_layers: 2,
                exit_mode: ExitMode::default(),
                transit_page_override: PageOverride::default(),
                exit_page_override: PageOverride::default(),
            })
            .unwrap();

        let cat_id = storage.create_category("Test".to_string(), None).unwrap();

        // Associate them
        storage.add_url_to_category(url_id, cat_id).unwrap();

        // Delete URL should cascade delete association
        storage.delete_url(url_id).unwrap();

        // Category should still exist but have no URLs
        let urls = storage.get_category_urls(cat_id).unwrap();
        assert_eq!(urls.len(), 0);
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
            pool: DomainPool::Entry,
            prefix: Some("wait".to_string()),
            note: None,
            color: None,
            reason: None,
            pooled: false,
        };
        storage.add_domain(domain).unwrap();

        let retrieved = storage.get_domain("pending.example.com").unwrap();
        assert_eq!(retrieved.pooled, false);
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
            pool: DomainPool::Entry,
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

    #[test]
    fn test_persistent_storage() {
        use std::fs;
        use storage::Storage;

        // Create a temporary directory
        let temp_dir = std::env::temp_dir().join("multihop_test");
        fs::create_dir_all(&temp_dir).unwrap();
        let db_path = temp_dir.join("test_persistent.db");

        // Write to file storage
        {
            let mut storage = Storage::open(&db_path).unwrap();
            storage
                .add_domain(RootDomainRecord {
                    root_domain: "persistent.example.com".to_string(),
                    pool: DomainPool::Entry,
                    prefix: Some("persist".to_string()),
                    note: Some("Test persistence".to_string()),
                    color: None,
                    reason: None,
                    pooled: true,
                })
                .unwrap();
        }

        // Reopen and read back
        {
            let storage = Storage::open(&db_path).unwrap();
            let domain = storage.get_domain("persistent.example.com").unwrap();
            assert_eq!(domain.root_domain, "persistent.example.com");
            assert_eq!(domain.pool, DomainPool::Entry);
            assert_eq!(domain.prefix, Some("persist".to_string()));
            assert_eq!(domain.note, Some("Test persistence".to_string()));
            assert_eq!(domain.pooled, true);
        }

        // Cleanup
        fs::remove_file(&db_path).ok();
        fs::remove_dir(&temp_dir).ok();
    }
}
