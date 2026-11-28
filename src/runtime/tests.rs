use std::collections::HashMap;
use std::path::PathBuf;

use super::*;
use crate::plugins::cloudflare::testing::MockClient;
use crate::plugins::monitor::vendor::MockVendor;
use crate::plugins::monitor::{MonitorPlugin, ProvinceResult};
use crate::plugins::{CloudflareConfig, CloudflarePlugin, DomainColor, PluginHost};
use crate::storage::{RootDomainRecord, Storage};

fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |name| map.get(name).cloned()
}

fn record(name: &str, pool: DomainPool, pooled: bool) -> RootDomainRecord {
    RootDomainRecord {
        root_domain: name.to_string(),
        pool,
        prefix: (pool == DomainPool::Entry).then(|| "go".to_string()),
        note: None,
        color: None,
        reason: None,
        pooled,
    }
}

fn cert_dir(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("multihop-runtime-{}-{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn core_with(
    storage: Storage,
    vendor: MockVendor,
    cloudflare: &MockClient,
    certs: &std::path::Path,
) -> Core {
    let config = CloudflareConfig {
        api_token: "test-token".into(),
        account_id: "acc".into(),
        source_ip: "203.0.113.7".parse().unwrap(),
        cert_dir: certs.to_path_buf(),
    };
    Core::with_storage(
        storage,
        PluginHost::with_plugins(
            MonitorPlugin::with_vendor(Box::new(vendor)),
            CloudflarePlugin::with_client(Box::new(cloudflare.clone()), config),
        ),
    )
}

fn all_provinces(result: ProvinceResult) -> HashMap<String, ProvinceResult> {
    ["Beijing", "Shanghai", "Guangdong"]
        .into_iter()
        .map(|p| (p.to_string(), result.clone()))
        .collect()
}

// ---------------------------------------------------------------------------
// Plugin status (what the startup log says)
// ---------------------------------------------------------------------------

#[test]
fn monitor_is_off_without_the_api_key() {
    match monitor_status(lookup(&[])) {
        PluginStatus::Disabled(reason) => assert!(reason.contains("BOCE_API_KEY")),
        other => panic!("{:?}", other),
    }
    match monitor_status(lookup(&[("BOCE_API_KEY", "  ")])) {
        PluginStatus::Disabled(_) => {}
        other => panic!("{:?}", other),
    }
    assert_eq!(
        monitor_status(lookup(&[("BOCE_API_KEY", "k")])),
        PluginStatus::Enabled
    );
}

#[test]
fn cloudflare_is_off_and_names_every_missing_variable() {
    match cloudflare_status(lookup(&[("CLOUDFLARE_API_TOKEN", "t")])) {
        PluginStatus::Disabled(reason) => {
            assert!(reason.contains("CLOUDFLARE_ACCOUNT_ID"));
            assert!(reason.contains("MULTIHOP_SOURCE_IP"));
            assert!(reason.contains("MULTIHOP_CERT_DIR"));
            assert!(!reason.contains("CLOUDFLARE_API_TOKEN"));
        }
        other => panic!("{:?}", other),
    }
}

#[test]
fn cloudflare_rejects_a_bad_source_ip_and_accepts_a_full_set() {
    let bad = [
        ("CLOUDFLARE_API_TOKEN", "t"),
        ("CLOUDFLARE_ACCOUNT_ID", "a"),
        ("MULTIHOP_SOURCE_IP", "not-an-ip"),
        ("MULTIHOP_CERT_DIR", "/tmp/certs"),
    ];
    match cloudflare_status(lookup(&bad)) {
        PluginStatus::Disabled(reason) => assert!(reason.contains("配置无效")),
        other => panic!("{:?}", other),
    }
    let good = [
        ("CLOUDFLARE_API_TOKEN", "t"),
        ("CLOUDFLARE_ACCOUNT_ID", "a"),
        ("MULTIHOP_SOURCE_IP", "203.0.113.7"),
        ("MULTIHOP_CERT_DIR", "/tmp/certs"),
    ];
    assert_eq!(cloudflare_status(lookup(&good)), PluginStatus::Enabled);
}

// ---------------------------------------------------------------------------
// Monitoring round
// ---------------------------------------------------------------------------

#[test]
fn monitor_pass_reports_colours_for_pooled_domains_only() {
    let mut storage = Storage::in_memory().unwrap();
    storage
        .add_domain(record("entry.com", DomainPool::Entry, true))
        .unwrap();
    storage
        .add_domain(record("transit.com", DomainPool::Transit, true))
        .unwrap();
    storage
        .add_domain(record("exit.com", DomainPool::Exit, true))
        .unwrap();
    storage
        .add_domain(record("new.com", DomainPool::Transit, false))
        .unwrap();

    let mut vendor = MockVendor::new();
    vendor.set_result("entry.com", Ok(all_provinces(ProvinceResult::Available)));
    vendor.set_result(
        "transit.com",
        Ok(all_provinces(ProvinceResult::Unavailable {
            failed_ratio: 1.0,
        })),
    );
    // exit.com has no data: the probe fails and the colour stays as it was
    let core = Mutex::new(core_with(
        storage,
        vendor,
        &MockClient::new(),
        &cert_dir("monitor"),
    ));
    let dispatch_before = lock(&core).storage().get_switches().unwrap().dispatch;

    let summary = monitor_pass(&core);

    assert_eq!(
        summary,
        MonitorSummary {
            reported: 2,
            failed: 1
        }
    );
    let core = lock(&core);
    assert_eq!(
        core.get_domain_color("entry.com"),
        Some(DomainColor::Normal)
    );
    assert_eq!(core.get_domain_color("transit.com"), Some(DomainColor::Red));
    assert_eq!(core.get_domain_color("exit.com"), None);
    // not pooled, so never probed
    assert_eq!(core.get_domain_color("new.com"), None);
    // the monitor never moves the dispatch switch
    assert_eq!(
        core.storage().get_switches().unwrap().dispatch,
        dispatch_before
    );
}

// ---------------------------------------------------------------------------
// Cloudflare round
// ---------------------------------------------------------------------------

#[test]
fn cloudflare_pass_pools_domains_and_skips_the_pooled_ones() {
    let mut storage = Storage::in_memory().unwrap();
    storage
        .add_domain(record("new.com", DomainPool::Transit, false))
        .unwrap();
    storage
        .add_domain(record("old.com", DomainPool::Exit, true))
        .unwrap();
    let mock = MockClient::new();
    mock.add_zone("new.com", "active");
    let core = Mutex::new(core_with(
        storage,
        MockVendor::new(),
        &mock,
        &cert_dir("cf-pool"),
    ));

    let summary = cloudflare_pass(&core);

    assert_eq!(
        summary,
        CloudflareSummary {
            pooled: 1,
            waiting_for_ns: 0,
            failed: 0
        }
    );
    assert!(lock(&core).storage().get_domain("new.com").unwrap().pooled);
    // the pooled one was left alone
    assert_eq!(mock.count("get_zone old.com"), 0);
}

#[test]
fn cloudflare_pass_keeps_trying_until_the_ns_is_switched() {
    let mut storage = Storage::in_memory().unwrap();
    storage
        .add_domain(record("new.com", DomainPool::Transit, false))
        .unwrap();
    let mock = MockClient::new();
    mock.add_zone("new.com", "pending");
    let core = Mutex::new(core_with(
        storage,
        MockVendor::new(),
        &mock,
        &cert_dir("cf-ns"),
    ));

    let first = cloudflare_pass(&core);
    assert_eq!(first.waiting_for_ns, 1);
    assert!(!lock(&core).storage().get_domain("new.com").unwrap().pooled);

    // the operator switches the NS; the next round finishes the job
    mock.add_zone("new.com", "active");
    let second = cloudflare_pass(&core);
    assert_eq!(second.pooled, 1);
    assert!(lock(&core).storage().get_domain("new.com").unwrap().pooled);
}

#[test]
fn cloudflare_pass_does_not_bring_back_a_domain_whose_delete_failed() {
    let mut storage = Storage::in_memory().unwrap();
    storage
        .add_domain(record("gone.com", DomainPool::Transit, false))
        .unwrap();
    storage
        .save_cloudflare_metadata(crate::storage::CloudflareMetadata {
            root_domain: "gone.com".to_string(),
            zone_id: "zone-gone.com".to_string(),
            at_record_id: Some("r1".to_string()),
            wildcard_record_id: None,
            cert_configured: true,
            ns_switched: true,
            cert_path: None,
            cert_key_path: None,
            status: "delete_failed".to_string(),
            failed_step: None,
            last_error: Some("boom".to_string()),
            ns_records: vec![],
        })
        .unwrap();
    let mock = MockClient::new();
    mock.add_zone("gone.com", "active");
    let core = Mutex::new(core_with(
        storage,
        MockVendor::new(),
        &mock,
        &cert_dir("cf-delete"),
    ));

    assert_eq!(cloudflare_pass(&core), CloudflareSummary::default());
    assert!(!lock(&core).storage().get_domain("gone.com").unwrap().pooled);
    assert_eq!(mock.count("get_zone"), 0);
}

#[test]
fn cloudflare_pass_reports_a_failed_domain_without_stopping_the_others() {
    let mut storage = Storage::in_memory().unwrap();
    storage
        .add_domain(record("bad.com", DomainPool::Transit, false))
        .unwrap();
    storage
        .add_domain(record("good.com", DomainPool::Transit, false))
        .unwrap();
    let mock = MockClient::new();
    mock.add_zone("good.com", "active");
    mock.state().fail_get_zone.insert("bad.com".to_string());
    let core = Mutex::new(core_with(
        storage,
        MockVendor::new(),
        &mock,
        &cert_dir("cf-fail"),
    ));

    let summary = cloudflare_pass(&core);

    assert_eq!(summary.failed, 1);
    assert_eq!(summary.pooled, 1);
    assert!(!lock(&core).storage().get_domain("bad.com").unwrap().pooled);
    assert!(lock(&core).storage().get_domain("good.com").unwrap().pooled);
}

// ---------------------------------------------------------------------------
// Startup
// ---------------------------------------------------------------------------

/// The real plugins hold blocking HTTP clients. Building them straight on the async runtime
/// panics, which took the whole server down at startup.
#[tokio::test]
async fn core_with_real_plugins_builds_inside_the_runtime() {
    let core = init_core(Storage::in_memory().unwrap()).await;
    let guard = lock(&core);
    assert!(guard
        .storage()
        .list_domains_by_pool(DomainPool::Entry)
        .unwrap()
        .is_empty());
}
